//! Graphics (see `cards`), drive, network and battery readings, Windows only.

use crate::cards::Cards;
use crate::drives::Drives;
use crate::net::{Counters, Flags};
use crate::wlan::Wlan;
use crate::{Battery, Drive, DriveDetail, Gpu, GpuDetail, NetAdapter, NetDetail, NetKind, Wanted};
use core::ffi::c_void;
use core::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::core::GUID;

/// The battery changes slowly: read it at most this often (drives keep their
/// own pace, see `drives.rs`).
const SLOW: Duration = Duration::from_secs(30);
/// A rate over a shorter span than this is noise: keep the previous figure.
const MIN_SPAN: Duration = Duration::from_millis(250);

const IF_OPER_UP: i32 = 1;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A PDH query with the counters added to it.
pub(crate) struct Query {
    handle: *mut c_void,
    counters: Vec<*mut c_void>,
}

impl Query {
    pub(crate) fn new(paths: &[&str]) -> Option<Self> {
        let mut handle: *mut c_void = null_mut();
        // SAFETY: valid out pointers; the query is closed on drop.
        unsafe {
            if PdhOpenQueryW(core::ptr::null(), 0, &mut handle) != 0 {
                return None;
            }
            let mut q = Self {
                handle,
                counters: Vec::new(),
            };
            for p in paths {
                let w = wide(p);
                let mut c: *mut c_void = null_mut();
                if PdhAddEnglishCounterW(handle, w.as_ptr(), 0, &mut c) != 0 {
                    return None;
                }
                q.counters.push(c);
            }
            PdhCollectQueryData(handle);
            Some(q)
        }
    }

    pub(crate) fn collect(&self) -> bool {
        // SAFETY: the handle is a live query.
        unsafe { PdhCollectQueryData(self.handle) == 0 }
    }

    /// One counter's value.
    pub(crate) fn value(&self, i: usize) -> Option<f64> {
        // SAFETY: a live counter and a valid out pointer.
        unsafe {
            let mut v: PDH_FMT_COUNTERVALUE = core::mem::zeroed();
            let r =
                PdhGetFormattedCounterValue(self.counters[i], PDH_FMT_DOUBLE, null_mut(), &mut v);
            (r == 0 && matches!(v.CStatus, 0 | 1)).then_some(v.Anonymous.doubleValue)
        }
    }

    /// Every instance of a wildcard counter: (name, value, valid).
    pub(crate) fn instances(&self, i: usize) -> Option<Vec<(String, f64, bool)>> {
        // SAFETY: the buffer is sized by the first call; items and the names
        // they point to stay inside it.
        unsafe {
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(
                self.counters[i],
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                null_mut(),
            );
            if r != PDH_MORE_DATA {
                return None;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let r = PdhGetFormattedCounterArrayW(
                self.counters[i],
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                buf.as_mut_ptr().cast(),
            );
            if r != 0 {
                return None;
            }
            let items = core::slice::from_raw_parts(
                buf.as_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                count as usize,
            );
            let base = buf.as_ptr() as usize;
            let end = base + buf.len() * 8;
            Some(
                items
                    .iter()
                    .map(|it| {
                        let mut name = String::new();
                        let at = it.szName as usize;
                        if at >= base && at < end {
                            let max = (end - at) / 2;
                            let units = core::slice::from_raw_parts(it.szName, max);
                            let n = units.iter().position(|&u| u == 0).unwrap_or(max);
                            name = String::from_utf16_lossy(&units[..n]);
                        }
                        (
                            name,
                            it.FmtValue.Anonymous.doubleValue,
                            matches!(it.FmtValue.CStatus, 0 | 1),
                        )
                    })
                    .collect(),
            )
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the handle is a live query, closed once.
        unsafe { PdhCloseQuery(self.handle) };
    }
}

// The handles are only used from the thread that owns the reader.
// SAFETY: PDH handles are not tied to a thread.
unsafe impl Send for Query {}

/// What one read adds to a snapshot.
#[derive(Default)]
pub(crate) struct Extra {
    pub gpus: Vec<Gpu>,
    pub gpu_detail: Vec<GpuDetail>,
    pub drives: Vec<Drive>,
    pub drive_detail: DriveDetail,
    pub net_down_bps: u64,
    pub net_up_bps: u64,
    pub net_detail: NetDetail,
    pub battery: Option<Battery>,
}

pub(crate) struct Extras {
    gpu: Cards,
    drives: Drives,
    net: Option<(Instant, Counters)>,
    net_last: (u64, u64),
    /// The last adapter list, repeated by a read that follows too soon.
    adapters_last: Vec<NetAdapter>,
    wlan: Wlan,
    battery: Option<(Instant, Option<Battery>)>,
}

impl Extras {
    pub fn new() -> Self {
        Self {
            gpu: Cards::new(),
            drives: Drives::new(),
            net: None,
            net_last: (0, 0),
            adapters_last: Vec::new(),
            wlan: Wlan::default(),
            battery: None,
        }
    }

    /// One read; `with_apps` adds what only the open panel shows.
    pub fn read(&mut self, want: Wanted, with_apps: bool) -> Extra {
        let (gpus, gpu_detail) = if want.graphics {
            let gpus = self.gpu.read();
            let detail = if with_apps {
                self.gpu.detail(&gpus)
            } else {
                Vec::new()
            };
            (gpus, detail)
        } else {
            (Vec::new(), Vec::new())
        };
        let drives = self.drives.read(want.drive_speed);
        let drive_detail = DriveDetail {
            speeds: want.drive_speed,
            drives: if with_apps {
                self.drives.detail()
            } else {
                Vec::new()
            },
        };
        let (net_down_bps, net_up_bps, adapters) = self.network(with_apps);
        Extra {
            gpus,
            gpu_detail,
            drives,
            drive_detail,
            net_down_bps,
            net_up_bps,
            net_detail: NetDetail { adapters },
            battery: self.battery(),
        }
    }

    /// Bytes per second since the previous read, over real adapters only;
    /// with `adapters` the adapters one by one (with their Wi-Fi signal).
    fn network(&mut self, adapters: bool) -> (u64, u64, Vec<NetAdapter>) {
        let now = Instant::now();
        let Some(rows) = interfaces(adapters) else {
            let keep = if adapters {
                self.adapters_last.clone()
            } else {
                Vec::new()
            };
            return (self.net_last.0, self.net_last.1, keep);
        };
        let cur: Counters = rows
            .iter()
            .filter(|r| r.up)
            .map(|r| (r.luid, r.octets))
            .collect();
        let secs = match &self.net {
            Some((t, _)) if now.duration_since(*t) < MIN_SPAN => {
                // Too soon: repeat the figures, keep the older baseline.
                let keep = if adapters {
                    self.adapters_last.clone()
                } else {
                    Vec::new()
                };
                return (self.net_last.0, self.net_last.1, keep);
            }
            Some((t, prev)) => {
                let (down, up) = crate::net::delta(prev, &cur);
                let secs = now.duration_since(*t).as_secs_f64();
                self.net_last = ((down as f64 / secs) as u64, (up as f64 / secs) as u64);
                secs
            }
            None => {
                self.net_last = (0, 0);
                0.0
            }
        };
        let list = if adapters {
            let prev = self.net.as_ref().map(|(_, p)| p);
            let list: Vec<NetAdapter> = rows
                .into_iter()
                .map(|r| {
                    let (down_bps, up_bps) = match (prev, r.up) {
                        (Some(p), true) => crate::net::rate(p, r.luid, r.octets, secs),
                        _ => (0, 0),
                    };
                    let signal_dbm = (r.up && r.kind == NetKind::WiFi)
                        .then(|| self.wlan.signal(&r.guid))
                        .flatten();
                    NetAdapter {
                        name: r.name,
                        model: r.model,
                        kind: r.kind,
                        connected: r.up,
                        down_bps,
                        up_bps,
                        signal_dbm,
                    }
                })
                .collect();
            self.adapters_last.clone_from(&list);
            list
        } else {
            self.adapters_last.clear();
            Vec::new()
        };
        self.net = Some((now, cur));
        (self.net_last.0, self.net_last.1, list)
    }

    fn battery(&mut self) -> Option<Battery> {
        if let Some((t, b)) = &self.battery
            && t.elapsed() < SLOW
        {
            return b.clone();
        }
        // SAFETY: a zeroed plain-data struct and a valid out pointer.
        let b = unsafe {
            let mut s: SYSTEM_POWER_STATUS = core::mem::zeroed();
            // BatteryFlag 128 is "no system battery", a percent of 255 "unknown".
            (GetSystemPowerStatus(&mut s) != 0
                && s.BatteryFlag & 128 == 0
                && s.BatteryLifePercent <= 100)
                .then_some(Battery {
                    pct: s.BatteryLifePercent,
                    plugged: s.ACLineStatus == 1,
                    // Seconds left on battery, u32::MAX ("unknown") while
                    // plugged in or before Windows has an estimate.
                    mins_left: (s.ACLineStatus != 1 && s.BatteryLifeTime != u32::MAX)
                        .then_some(s.BatteryLifeTime / 60),
                })
        };
        self.battery = Some((Instant::now(), b.clone()));
        b
    }
}

/// One real adapter of the interface table.
struct Iface {
    luid: u64,
    guid: GUID,
    kind: NetKind,
    /// Up (connected).
    up: bool,
    /// Lifetime bytes (received, sent).
    octets: (u64, u64),
    /// The alias and the description; empty unless `names` was asked.
    name: String,
    model: String,
}

/// The text of a fixed-size, null-terminated UTF-16 field.
fn text(units: &[u16]) -> String {
    let n = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..n]).trim().to_owned()
}

/// Every real adapter (Ethernet or Wi-Fi, hardware, with a connector, not a
/// filter interface and not Bluetooth; see [`crate::net::adapter_kind`]), up
/// or not, in the table's order. With `names`, the alias and description.
fn interfaces(names: bool) -> Option<Vec<Iface>> {
    // SAFETY: the table is read inside its NumEntries and freed once.
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return None;
        }
        let rows = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        let mut out = Vec::new();
        for i in 0..(*table).NumEntries as usize {
            let r = &*rows.add(i);
            let flags = r.InterfaceAndOperStatusFlags._bitfield;
            let Some(kind) = crate::net::adapter_kind(Flags {
                if_type: r.Type,
                medium: r.PhysicalMediumType as u32,
                hardware: flags & 1 != 0,
                filter: flags & 2 != 0,
                connector: flags & 4 != 0,
            }) else {
                continue;
            };
            out.push(Iface {
                luid: r.InterfaceLuid.Value,
                guid: r.InterfaceGuid,
                kind,
                up: r.OperStatus == IF_OPER_UP,
                octets: (r.InOctets, r.OutOctets),
                name: if names { text(&r.Alias) } else { String::new() },
                model: if names {
                    text(&r.Description)
                } else {
                    String::new()
                },
            });
        }
        FreeMibTable(table.cast());
        Some(out)
    }
}
