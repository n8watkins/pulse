//! The figures of the Graphics, Drives and Network cards beyond what the
//! tiles show. Each card's figures are a struct of their own in the
//! [`Snapshot`](crate::Snapshot) ([`GpuDetail`], [`DriveDetail`],
//! [`NetDetail`]). A figure the system does not give is `None`, and the card
//! leaves it out instead of guessing. Everything here is read only while the
//! panel is open (`with_apps`), except where a field says otherwise.

use serde::Serialize;

/// Graphics figures beyond use and video memory, for one card of
/// `Snapshot::gpus`, tied to it by `luid`. Read only with `with_apps`: empty
/// while the panel is hidden.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct GpuDetail {
    /// The card's `Gpu::luid`.
    pub luid: u64,
    /// Temperature, degrees Celsius (whole degrees on AMD). `None` when the
    /// driver gives none: today every card that is not AMD (only AMD's own
    /// library is read, see docs/HARDWARE-READINGS.md), or AMD's library is
    /// missing or did not answer in time.
    pub temp_c: Option<f32>,
    /// The hottest point of the chip, degrees Celsius. `None` when not
    /// reported (the Ryzen's built-in Radeon has none).
    pub hotspot_c: Option<f32>,
    /// Whether the card is built into the processor (shares system memory)
    /// rather than a card of its own. `None` when unknown: only AMD's library
    /// says so.
    pub integrated: Option<bool>,
    /// Shared system memory the card uses now, bytes: what a built-in card
    /// uses as video memory ("0.4 GB shared"). `None` when not reported.
    pub shared_used: Option<u64>,
}

/// The detail of a card, by its `luid`.
#[must_use]
pub fn gpu_detail(list: &[GpuDetail], luid: u64) -> Option<&GpuDetail> {
    list.iter().find(|d| d.luid == luid)
}

/// The Drives card's figures beyond space and speed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DriveDetail {
    /// Whether the drives' read and write speeds were measured in this
    /// reading. False while they are not wanted (the Drive tile is hidden):
    /// then `Drive::read_bps` and `write_bps` are 0 because nobody measured
    /// them, not because the drive is idle. Set on every reading.
    pub speeds: bool,
    /// What each drive is and, for NVMe drives, its health, one per drive of
    /// `Snapshot::drives` tied by name. Read with the apps: empty while the
    /// panel is hidden.
    pub drives: Vec<DiskInfo>,
}

impl DriveDetail {
    /// The entry of a drive, by its name ("C:", any case).
    #[must_use]
    pub fn of(&self, name: &str) -> Option<&DiskInfo> {
        self.drives
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(name))
    }
}

/// The physical disk under one drive (volume).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DiskInfo {
    /// The drive's `Drive::name`, for example "C:".
    pub name: String,
    /// The disk's model as it names itself, for example "Samsung SSD 990 PRO
    /// 2TB". `None` when it gives none, or the drive spans several disks.
    pub model: Option<String>,
    /// How the disk is attached. `None` when it could not be read (a drive
    /// spread over several disks, such as a storage space).
    pub bus: Option<DriveBus>,
    /// Whether it is a solid-state drive (`false`: a spinning hard disk).
    /// `None` when the disk does not say.
    pub ssd: Option<bool>,
    /// The health an NVMe drive reports. Always `None` for any other bus
    /// (SATA, USB and the rest report nothing without administrator rights):
    /// the card shows no health line for them. `None` with `bus` NVMe means
    /// the drive did not answer: "Health not available".
    pub health: Option<NvmeHealth>,
}

/// How a disk is attached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DriveBus {
    Nvme,
    /// SATA or older ATA.
    Sata,
    /// USB, including a USB enclosure holding an NVMe or SATA drive.
    Usb,
    /// SD or MMC card readers.
    Card,
    /// RAID controllers and Storage Spaces (which may hide NVMe drives).
    Raid,
    /// Virtual disks (a mounted VHD, a virtual machine's disk).
    Virtual,
    /// SCSI, SAS, iSCSI, FireWire, Fibre Channel and anything unknown.
    Other,
}

impl DriveBus {
    /// From Windows' `STORAGE_BUS_TYPE`.
    #[must_use]
    pub(crate) fn from_raw(v: u32) -> Self {
        match v {
            17 => Self::Nvme,
            2 | 3 | 11 => Self::Sata,
            7 => Self::Usb,
            12 | 13 => Self::Card,
            8 | 16 => Self::Raid,
            14 | 15 => Self::Virtual,
            _ => Self::Other,
        }
    }
}

/// An NVMe drive's own health report (the SMART / health log page), read
/// without administrator rights.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct NvmeHealth {
    /// The maker's estimate of the life used, percent. It may pass 100 (the
    /// drive is past its rated endurance and keeps working); it stops at 255.
    pub life_used_pct: u8,
    /// The drive's own (composite) temperature, degrees Celsius. `None` when
    /// it reports 0 kelvin (no sensor).
    pub temp_c: Option<i16>,
    /// Spare blocks left, percent, and the level under which the drive warns.
    pub spare_pct: u8,
    pub spare_threshold_pct: u8,
    /// The critical warning bits as the drive gives them (0 when all is
    /// well); see [`NvmeHealth::warnings`].
    pub critical_warning: u8,
    /// Data integrity errors the drive could not recover, over its life.
    pub media_errors: u64,
}

/// One thing an NVMe drive warns about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum NvmeWarning {
    /// Spare blocks are under the drive's threshold.
    SpareLow,
    /// The drive is too hot or too cold.
    Temperature,
    /// Reliability is degraded (too many errors).
    Degraded,
    /// The drive has made itself read-only.
    ReadOnly,
    /// The backup of its volatile memory failed.
    BackupFailed,
    /// Media errors over the drive's life (the count).
    MediaErrors(u64),
}

impl NvmeHealth {
    /// What the drive warns about, most serious first; empty when it is
    /// "Good".
    #[must_use]
    pub fn warnings(&self) -> Vec<NvmeWarning> {
        let w = self.critical_warning;
        let mut out = Vec::new();
        if w & 0x08 != 0 || w & 0x20 != 0 {
            out.push(NvmeWarning::ReadOnly);
        }
        if w & 0x04 != 0 {
            out.push(NvmeWarning::Degraded);
        }
        if w & 0x01 != 0 {
            out.push(NvmeWarning::SpareLow);
        }
        if w & 0x10 != 0 {
            out.push(NvmeWarning::BackupFailed);
        }
        if self.media_errors > 0 {
            out.push(NvmeWarning::MediaErrors(self.media_errors));
        }
        if w & 0x02 != 0 {
            out.push(NvmeWarning::Temperature);
        }
        out
    }

    /// Whether the drive reports nothing wrong.
    #[must_use]
    pub fn good(&self) -> bool {
        self.warnings().is_empty()
    }
}

/// The Network card's figures beyond the totals.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NetDetail {
    /// Every physical Ethernet and Wi-Fi adapter, connected or not, in the
    /// order Windows lists them (virtual adapters, filters and Bluetooth left
    /// out). Read with the apps: empty while the panel is hidden.
    pub adapters: Vec<NetAdapter>,
}

impl NetDetail {
    /// The connection in use, for the Network tile's icon: the connected
    /// adapter moving the most bytes, Ethernet on a tie, then the first.
    #[must_use]
    pub fn in_use(&self) -> Option<&NetAdapter> {
        let key = |a: &NetAdapter| {
            (
                a.down_bps.saturating_add(a.up_bps),
                a.kind == NetKind::Ethernet,
            )
        };
        self.adapters
            .iter()
            .filter(|a| a.connected)
            .reduce(|best, a| if key(a) > key(best) { a } else { best })
    }
}

/// One network adapter.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct NetAdapter {
    /// The connection's name in Windows, for example "Ethernet" or "Wi-Fi".
    pub name: String,
    /// The adapter's model, for example "Realtek PCIe 2.5GbE Family
    /// Controller". Empty when Windows gives none.
    pub model: String,
    pub kind: NetKind,
    /// Whether it is connected (up, with a cable or a network).
    pub connected: bool,
    /// Bytes per second since the previous reading (0 on the first reading
    /// and while not connected).
    pub down_bps: u64,
    pub up_bps: u64,
    /// Wi-Fi only: the received signal strength, dBm (about -30 is
    /// excellent, -90 barely usable). `None` for Ethernet, while not
    /// connected, or when Windows' Wi-Fi service does not answer.
    pub signal_dbm: Option<i32>,
}

/// The kind of a network adapter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum NetKind {
    #[default]
    Ethernet,
    WiFi,
}

impl NetAdapter {
    /// The signal as Windows' 0 to 100 "signal quality": -100 dBm or less is
    /// 0, -50 dBm or more is 100, linear between. `None` without a signal.
    #[must_use]
    pub fn signal_pct(&self) -> Option<u8> {
        self.signal_dbm.map(|d| {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let q = (2 * (d.clamp(-100, -50) + 100)) as u8;
            q
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bus_types_map_to_what_the_card_says() {
        assert_eq!(DriveBus::from_raw(17), DriveBus::Nvme);
        assert_eq!(DriveBus::from_raw(11), DriveBus::Sata);
        assert_eq!(DriveBus::from_raw(3), DriveBus::Sata);
        assert_eq!(DriveBus::from_raw(7), DriveBus::Usb);
        assert_eq!(DriveBus::from_raw(8), DriveBus::Raid);
        assert_eq!(DriveBus::from_raw(16), DriveBus::Raid);
        assert_eq!(DriveBus::from_raw(15), DriveBus::Virtual);
        assert_eq!(DriveBus::from_raw(12), DriveBus::Card);
        assert_eq!(DriveBus::from_raw(0), DriveBus::Other);
        assert_eq!(DriveBus::from_raw(10), DriveBus::Other);
        assert_eq!(DriveBus::from_raw(999), DriveBus::Other);
    }

    #[test]
    fn a_healthy_drive_has_no_warnings_and_each_bit_names_one() {
        let ok = NvmeHealth {
            life_used_pct: 18,
            temp_c: Some(36),
            spare_pct: 100,
            spare_threshold_pct: 10,
            ..NvmeHealth::default()
        };
        assert!(ok.good());
        let bad = NvmeHealth {
            critical_warning: 0x01 | 0x02 | 0x04 | 0x08 | 0x10,
            media_errors: 8,
            ..ok
        };
        assert_eq!(
            bad.warnings(),
            [
                NvmeWarning::ReadOnly,
                NvmeWarning::Degraded,
                NvmeWarning::SpareLow,
                NvmeWarning::BackupFailed,
                NvmeWarning::MediaErrors(8),
                NvmeWarning::Temperature,
            ]
        );
        // Media errors alone are a warning ("8 media errors").
        let errs = NvmeHealth {
            media_errors: 8,
            ..ok
        };
        assert_eq!(errs.warnings(), [NvmeWarning::MediaErrors(8)]);
        // The persistent memory read-only bit counts as read-only too.
        let pmr = NvmeHealth {
            critical_warning: 0x20,
            ..ok
        };
        assert_eq!(pmr.warnings(), [NvmeWarning::ReadOnly]);
    }

    fn adapter(name: &str, kind: NetKind, connected: bool, down: u64, up: u64) -> NetAdapter {
        NetAdapter {
            name: name.into(),
            kind,
            connected,
            down_bps: down,
            up_bps: up,
            ..NetAdapter::default()
        }
    }

    #[test]
    fn the_connection_in_use_is_the_busiest_connected_one_ethernet_on_a_tie() {
        let mut n = NetDetail::default();
        assert!(n.in_use().is_none());
        n.adapters = vec![
            adapter("Wi-Fi", NetKind::WiFi, true, 0, 0),
            adapter("Ethernet", NetKind::Ethernet, true, 0, 0),
        ];
        assert_eq!(n.in_use().unwrap().name, "Ethernet");
        n.adapters[0].down_bps = 10;
        assert_eq!(n.in_use().unwrap().name, "Wi-Fi");
        // A disconnected adapter is never in use, however it got its figures.
        n.adapters[0].connected = false;
        assert_eq!(n.in_use().unwrap().name, "Ethernet");
        n.adapters[1].connected = false;
        assert!(n.in_use().is_none());
        // Two equal Ethernet adapters: the first listed.
        n.adapters = vec![
            adapter("Ethernet", NetKind::Ethernet, true, 5, 0),
            adapter("Ethernet 2", NetKind::Ethernet, true, 0, 5),
        ];
        assert_eq!(n.in_use().unwrap().name, "Ethernet");
    }

    #[test]
    fn signal_quality_follows_windows_scale() {
        let mut a = adapter("Wi-Fi", NetKind::WiFi, true, 0, 0);
        assert_eq!(a.signal_pct(), None);
        for (dbm, pct) in [
            (-30, 100),
            (-50, 100),
            (-64, 72),
            (-75, 50),
            (-100, 0),
            (-120, 0),
        ] {
            a.signal_dbm = Some(dbm);
            assert_eq!(a.signal_pct(), Some(pct), "{dbm} dBm");
        }
    }

    #[test]
    fn details_are_found_by_key() {
        let g = [
            GpuDetail {
                luid: 1,
                temp_c: Some(40.0),
                ..GpuDetail::default()
            },
            GpuDetail {
                luid: 2,
                ..GpuDetail::default()
            },
        ];
        assert_eq!(gpu_detail(&g, 1).unwrap().temp_c, Some(40.0));
        assert!(gpu_detail(&g, 3).is_none());
        let d = DriveDetail {
            speeds: true,
            drives: vec![DiskInfo {
                name: "C:".into(),
                ..DiskInfo::default()
            }],
        };
        assert!(d.of("c:").is_some());
        assert!(d.of("D:").is_none());
    }
}
