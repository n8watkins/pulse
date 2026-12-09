//! Network byte deltas from per-interface counters, and which interfaces are
//! real adapters. Pure code, so it is tested everywhere.

use crate::NetKind;
use std::collections::HashMap;

/// Lifetime (received, sent) octets per interface, keyed by `InterfaceLuid`.
pub(crate) type Counters = HashMap<u64, (u64, u64)>;

/// `IF_TYPE_ETHERNET_CSMACD` and `IF_TYPE_IEEE80211`.
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIFI: u32 = 71;
/// `NdisPhysicalMediumBluetooth`: a Bluetooth network connection says it is
/// Ethernet, but it is not one of the adapters a person means.
const MEDIUM_BLUETOOTH: u32 = 10;

/// What one row of the interface table says about the interface.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Flags {
    pub if_type: u32,
    pub medium: u32,
    /// `HardwareInterface`, `FilterInterface`, `ConnectorPresent`.
    pub hardware: bool,
    pub filter: bool,
    pub connector: bool,
}

/// The kind of a physical adapter, `None` for anything else: virtual
/// adapters (Hyper-V, VPNs, WSL), filter interfaces (which count the same
/// traffic again), loopback and Bluetooth.
pub(crate) fn adapter_kind(f: Flags) -> Option<NetKind> {
    if !f.hardware || !f.connector || f.filter || f.medium == MEDIUM_BLUETOOTH {
        return None;
    }
    match f.if_type {
        IF_TYPE_ETHERNET => Some(NetKind::Ethernet),
        IF_TYPE_WIFI => Some(NetKind::WiFi),
        _ => None,
    }
}

/// One adapter's bytes per second since `prev`, over `secs`: 0 when it has
/// no baseline or its counter went backwards.
pub(crate) fn rate(prev: &Counters, luid: u64, now: (u64, u64), secs: f64) -> (u64, u64) {
    let Some(&(i, o)) = prev.get(&luid) else {
        return (0, 0);
    };
    if secs <= 0.0 {
        return (0, 0);
    }
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    let per = |d: u64| (d as f64 / secs) as u64;
    (per(now.0.saturating_sub(i)), per(now.1.saturating_sub(o)))
}

/// Bytes (received, sent) moved since `prev`.
///
/// Only interfaces present in both reads count: one that just came up has no
/// baseline (its lifetime counter is not traffic of this interval) and one
/// that went away took its counter with it. A counter that went backwards
/// (reset, driver reload) counts as 0 for that interface.
pub(crate) fn delta(prev: &Counters, cur: &Counters) -> (u64, u64) {
    let (mut down, mut up) = (0u64, 0u64);
    for (luid, &(in_now, out_now)) in cur {
        if let Some(&(in_then, out_then)) = prev.get(luid) {
            down = down.saturating_add(in_now.saturating_sub(in_then));
            up = up.saturating_add(out_now.saturating_sub(out_then));
        }
    }
    (down, up)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(items: &[(u64, u64, u64)]) -> Counters {
        items.iter().map(|&(l, i, o)| (l, (i, o))).collect()
    }

    #[test]
    fn steady_interfaces_sum_their_own_deltas() {
        let prev = c(&[(1, 100, 10), (2, 1000, 50)]);
        let cur = c(&[(1, 150, 15), (2, 1300, 60)]);
        assert_eq!(delta(&prev, &cur), (350, 15));
    }

    #[test]
    fn an_adapter_coming_up_adds_nothing_this_tick() {
        let prev = c(&[(1, 100, 10)]);
        let cur = c(&[(1, 150, 15), (2, 25_000_000_000, 9_000_000_000)]);
        assert_eq!(delta(&prev, &cur), (50, 5));
    }

    #[test]
    fn an_adapter_going_down_does_not_cancel_real_traffic() {
        let prev = c(&[(1, 100, 10), (2, 5_000_000, 5_000_000)]);
        let cur = c(&[(1, 600, 110)]);
        assert_eq!(delta(&prev, &cur), (500, 100));
    }

    #[test]
    fn a_counter_that_went_backwards_counts_as_zero() {
        let prev = c(&[(1, 1000, 1000), (2, 10, 10)]);
        let cur = c(&[(1, 5, 5), (2, 20, 30)]);
        assert_eq!(delta(&prev, &cur), (10, 20));
    }

    #[test]
    fn only_physical_ethernet_and_wifi_are_adapters() {
        let real = Flags {
            if_type: 6,
            medium: 14, // 802.3
            hardware: true,
            filter: false,
            connector: true,
        };
        assert_eq!(adapter_kind(real), Some(NetKind::Ethernet));
        let wifi = Flags {
            if_type: 71,
            medium: 9, // native 802.11
            ..real
        };
        assert_eq!(adapter_kind(wifi), Some(NetKind::WiFi));
        // Hyper-V's vEthernet and Wi-Fi Direct: not hardware.
        assert_eq!(
            adapter_kind(Flags {
                hardware: false,
                ..real
            }),
            None
        );
        assert_eq!(
            adapter_kind(Flags {
                hardware: false,
                ..wifi
            }),
            None
        );
        // A filter (QoS, WFP) on top of the real adapter would count twice.
        assert_eq!(
            adapter_kind(Flags {
                filter: true,
                ..real
            }),
            None
        );
        assert_eq!(
            adapter_kind(Flags {
                connector: false,
                ..real
            }),
            None
        );
        // A Bluetooth network connection calls itself Ethernet.
        assert_eq!(adapter_kind(Flags { medium: 10, ..real }), None);
        // Loopback (24), tunnels (131), mobile broadband (243).
        for t in [24, 131, 243] {
            assert_eq!(adapter_kind(Flags { if_type: t, ..real }), None, "{t}");
        }
    }

    #[test]
    fn an_adapter_rate_needs_a_baseline_and_never_goes_negative() {
        let prev = c(&[(1, 1_000, 100), (2, 50, 50)]);
        assert_eq!(rate(&prev, 1, (3_000, 600), 2.0), (1_000, 250));
        assert_eq!(rate(&prev, 2, (10, 60), 1.0), (0, 10));
        assert_eq!(rate(&prev, 9, (10, 10), 1.0), (0, 0));
        assert_eq!(rate(&prev, 1, (3_000, 600), 0.0), (0, 0));
    }

    #[test]
    fn nothing_before_means_nothing_now() {
        assert_eq!(delta(&Counters::new(), &c(&[(1, 9, 9)])), (0, 0));
    }
}
