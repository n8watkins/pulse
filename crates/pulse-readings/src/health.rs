//! What disk sits under a drive, and an NVMe drive's health, through
//! `IOCTL_STORAGE_QUERY_PROPERTY` on handles opened with no access rights (so
//! no administrator rights are needed; proven on the owner's PC, see
//! docs/HARDWARE-READINGS.md).
//!
//! The byte parsing is pure and tested everywhere; the calls are in [`win`].

use crate::{DriveBus, NvmeHealth};

/// `StorageDeviceProperty`, `StorageDeviceSeekPenaltyProperty` and
/// `StorageDeviceProtocolSpecificProperty`.
pub(crate) const PROP_DEVICE: u32 = 0;
pub(crate) const PROP_SEEK_PENALTY: u32 = 7;
pub(crate) const PROP_PROTOCOL: u32 = 50;
/// `ProtocolTypeNvme`, `NVMeDataTypeLogPage`, the health log page.
const PROTOCOL_NVME: u32 = 3;
const NVME_LOG_PAGE: u32 = 2;
const HEALTH_LOG: u32 = 2;
/// `STORAGE_PROTOCOL_SPECIFIC_DATA` is 40 bytes; the log page is 512.
const SPECIFIC_LEN: usize = 40;
pub(crate) const LOG_LEN: usize = 512;
/// The query header (`PropertyId`, `QueryType`) is 8 bytes.
const HEADER: usize = 8;
/// The size of the query and of the answer for the health log.
pub(crate) const HEALTH_BUF: usize = HEADER + SPECIFIC_LEN + LOG_LEN;
/// Namespace ids to ask for the log, in order. The 990 PRO refuses
/// 0xFFFFFFFF ("all namespaces") with ERROR_IO_DEVICE and answers 0.
pub(crate) const NAMESPACES: [u32; 3] = [0, 0xFFFF_FFFF, 1];

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}

/// The 16-byte little-endian counter at `o`, as far as a u64 holds it.
fn counter_at(b: &[u8], o: usize) -> Option<u64> {
    let v = u128::from_le_bytes(b.get(o..o + 16)?.try_into().ok()?);
    Some(u64::try_from(v).unwrap_or(u64::MAX))
}

/// A `STORAGE_PROPERTY_QUERY` for a standard query of `property`.
pub(crate) fn property_query(property: u32) -> [u8; 12] {
    let mut q = [0u8; 12];
    q[0..4].copy_from_slice(&property.to_le_bytes());
    q
}

/// What a `STORAGE_DEVICE_DESCRIPTOR` (`n` valid bytes) says: the bus type
/// and the model ("vendor product", a vendor of "ATA" or "NVMe" left out).
pub(crate) fn parse_descriptor(b: &[u8]) -> Option<(DriveBus, Option<String>)> {
    let bus = DriveBus::from_raw(u32_at(b, 28)?);
    let text = |off_at: usize| -> String {
        let off = u32_at(b, off_at).unwrap_or(0) as usize;
        if off == 0 || off >= b.len() {
            return String::new();
        }
        let end = b[off..]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(b.len() - off);
        String::from_utf8_lossy(&b[off..off + end])
            .trim()
            .to_owned()
    };
    let vendor = text(12);
    let product = text(16);
    let vendor = if matches!(vendor.to_ascii_uppercase().as_str(), "ATA" | "NVME") {
        String::new()
    } else {
        vendor
    };
    let model = format!("{vendor} {product}")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some((bus, (!model.is_empty()).then_some(model)))
}

/// `DEVICE_SEEK_PENALTY_DESCRIPTOR`: whether the disk is solid state.
pub(crate) fn parse_seek_penalty(b: &[u8]) -> Option<bool> {
    let size = u32_at(b, 4)? as usize;
    (size >= 9 && b.len() >= 9).then(|| b[8] == 0)
}

/// `STORAGE_DEVICE_NUMBER`: the disk number (`\\.\PhysicalDriveN`).
pub(crate) fn parse_device_number(b: &[u8]) -> Option<u32> {
    u32_at(b, 4)
}

/// The query for the health log page of namespace `nsid`.
pub(crate) fn health_query(nsid: u32) -> Vec<u8> {
    let mut q = vec![0u8; HEALTH_BUF];
    q[0..4].copy_from_slice(&PROP_PROTOCOL.to_le_bytes());
    let fields = [
        PROTOCOL_NVME,
        NVME_LOG_PAGE,
        HEALTH_LOG,
        nsid,
        SPECIFIC_LEN as u32,
        LOG_LEN as u32,
    ];
    for (i, f) in fields.iter().enumerate() {
        let at = HEADER + i * 4;
        q[at..at + 4].copy_from_slice(&f.to_le_bytes());
    }
    q
}

/// The log page inside the answer (`n` valid bytes): a
/// `STORAGE_PROTOCOL_DATA_DESCRIPTOR` (version, size) then the specific
/// data, whose offset (from the specific data) and length say where the page
/// is. `None` when they point outside the answer or the page is too short.
pub(crate) fn log_page(b: &[u8], n: usize) -> Option<&[u8]> {
    let b = b.get(..n)?;
    let off = HEADER + u32_at(b, HEADER + 16)? as usize;
    let len = u32_at(b, HEADER + 20)? as usize;
    // The fields read below end at byte 176.
    (len >= 176).then_some(())?;
    b.get(off..off.checked_add(len)?)
}

/// The figures of an NVMe health log page.
pub(crate) fn parse_health(p: &[u8]) -> Option<NvmeHealth> {
    let kelvin = u16_at(p, 1)?;
    let temp_c = (kelvin > 0).then(|| {
        #[allow(clippy::cast_possible_wrap)]
        let c = (i32::from(kelvin) - 273) as i16;
        c
    });
    Some(NvmeHealth {
        critical_warning: *p.first()?,
        temp_c,
        spare_pct: *p.get(3)?,
        spare_threshold_pct: *p.get(4)?,
        life_used_pct: *p.get(5)?,
        media_errors: counter_at(p, 160)?,
    })
}

#[cfg(windows)]
pub(crate) mod win {
    //! The calls. Every handle is opened with no access rights (zero desired
    //! access), which needs no administrator rights and never reads or
    //! writes the disk's data.
    use super::*;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    };

    struct Handle(HANDLE);

    impl Handle {
        fn open(path: &str) -> Option<Self> {
            let w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            // SAFETY: a valid null-terminated path; closed on drop.
            let h = unsafe {
                CreateFileW(
                    w.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    core::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    core::ptr::null_mut(),
                )
            };
            (h != INVALID_HANDLE_VALUE && !h.is_null()).then_some(Self(h))
        }

        /// One control call; the number of bytes returned.
        fn ioctl(&self, code: u32, input: &[u8], out: &mut [u8]) -> Option<usize> {
            let mut got = 0u32;
            // SAFETY: both buffers are valid for the lengths given.
            let ok = unsafe {
                DeviceIoControl(
                    self.0,
                    code,
                    input.as_ptr().cast(),
                    u32::try_from(input.len()).ok()?,
                    out.as_mut_ptr().cast(),
                    u32::try_from(out.len()).ok()?,
                    &mut got,
                    core::ptr::null_mut(),
                )
            };
            (ok != 0).then_some(got as usize)
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: a handle opened above, closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// What one drive's disk is: its number, bus, model and whether it is
    /// solid state. `None` when the drive's disk cannot be found (a volume
    /// over several disks answers no single number).
    pub(crate) fn identify(drive: &str) -> Option<(u32, DriveBus, Option<String>, Option<bool>)> {
        let vol = Handle::open(&format!(r"\\.\{drive}"))?;
        let mut num = [0u8; 12];
        let n = vol.ioctl(IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut num)?;
        let disk = parse_device_number(&num[..n])?;
        drop(vol);
        let h = Handle::open(&format!(r"\\.\PhysicalDrive{disk}"))?;
        let mut out = vec![0u8; 1024];
        let n = h.ioctl(
            IOCTL_STORAGE_QUERY_PROPERTY,
            &property_query(PROP_DEVICE),
            &mut out,
        )?;
        let (bus, model) = parse_descriptor(&out[..n])?;
        let mut seek = [0u8; 12];
        let ssd = h
            .ioctl(
                IOCTL_STORAGE_QUERY_PROPERTY,
                &property_query(PROP_SEEK_PENALTY),
                &mut seek,
            )
            .and_then(|n| parse_seek_penalty(&seek[..n]));
        Some((disk, bus, model, ssd))
    }

    /// The health log of NVMe disk `disk`; `nsid` is the namespace id that
    /// answered before (tried first), updated to the one that answers.
    pub(crate) fn health(disk: u32, nsid: &mut u32) -> Option<NvmeHealth> {
        let h = Handle::open(&format!(r"\\.\PhysicalDrive{disk}"))?;
        let mut out = vec![0u8; HEALTH_BUF];
        let first = *nsid;
        for id in std::iter::once(first).chain(NAMESPACES.into_iter().filter(|&i| i != first)) {
            if let Some(n) = h.ioctl(IOCTL_STORAGE_QUERY_PROPERTY, &health_query(id), &mut out)
                && let Some(p) = log_page(&out, n).and_then(parse_health)
            {
                *nsid = id;
                return Some(p);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A descriptor like the one the 990 PRO gives: bus at 28, vendor and
    /// product offsets at 12 and 16.
    fn descriptor(bus: u32, vendor: &str, product: &str) -> Vec<u8> {
        let mut b = vec![0u8; 40];
        b[28..32].copy_from_slice(&bus.to_le_bytes());
        let mut put = |at: usize, s: &str| {
            if s.is_empty() {
                return;
            }
            let off = b.len() as u32;
            b[at..at + 4].copy_from_slice(&off.to_le_bytes());
            b.extend_from_slice(s.as_bytes());
            b.push(0);
        };
        put(12, vendor);
        put(16, product);
        b
    }

    #[test]
    fn the_descriptor_gives_the_bus_and_a_tidy_model() {
        let d = descriptor(17, "", "Samsung SSD 990 PRO 2TB  ");
        assert_eq!(
            parse_descriptor(&d),
            Some((DriveBus::Nvme, Some("Samsung SSD 990 PRO 2TB".into())))
        );
        let d = descriptor(11, "ATA     ", "Samsung SSD 870 EVO 1TB");
        assert_eq!(
            parse_descriptor(&d).unwrap().1.as_deref(),
            Some("Samsung SSD 870 EVO 1TB")
        );
        let d = descriptor(7, "WD", "My Passport 260D");
        assert_eq!(
            parse_descriptor(&d),
            Some((DriveBus::Usb, Some("WD My Passport 260D".into())))
        );
        assert_eq!(parse_descriptor(&descriptor(3, "", "")).unwrap().1, None);
        // Offsets that point past the answer are no text; too short is nothing.
        let mut d = descriptor(17, "", "");
        d[16..20].copy_from_slice(&9999u32.to_le_bytes());
        assert_eq!(parse_descriptor(&d).unwrap().1, None);
        assert_eq!(parse_descriptor(&[0u8; 20]), None);
    }

    #[test]
    fn seek_penalty_says_ssd_or_hard_disk() {
        let mut b = [0u8; 12];
        b[4..8].copy_from_slice(&12u32.to_le_bytes());
        assert_eq!(parse_seek_penalty(&b), Some(true));
        b[8] = 1;
        assert_eq!(parse_seek_penalty(&b), Some(false));
        assert_eq!(parse_seek_penalty(&b[..8]), None);
        assert_eq!(parse_seek_penalty(&[0u8; 12]), None, "size 0");
    }

    #[test]
    fn the_device_number_is_the_second_field() {
        let mut b = [0u8; 12];
        b[0..4].copy_from_slice(&7u32.to_le_bytes());
        b[4..8].copy_from_slice(&2u32.to_le_bytes());
        assert_eq!(parse_device_number(&b), Some(2));
        assert_eq!(parse_device_number(&b[..6]), None);
    }

    #[test]
    fn the_health_query_has_the_probe_layout() {
        let q = health_query(0);
        assert_eq!(q.len(), 560);
        let at = |o: usize| u32::from_le_bytes(q[o..o + 4].try_into().unwrap());
        assert_eq!((at(0), at(4)), (50, 0));
        assert_eq!((at(8), at(12), at(16), at(20)), (3, 2, 2, 0));
        assert_eq!((at(24), at(28)), (40, 512));
        assert_eq!(
            u32::from_le_bytes(health_query(1)[20..24].try_into().unwrap()),
            1
        );
    }

    /// An answer as the 990 PRO gave it on 2026-12-08: 36 C (309 K), 100%
    /// spare over a 10% threshold, 18% used, no warning, no media error.
    fn answer(warning: u8, kelvin: u16, used: u8, errors: u64) -> Vec<u8> {
        let mut b = vec![0u8; HEALTH_BUF];
        b[0..4].copy_from_slice(&56u32.to_le_bytes());
        b[4..8].copy_from_slice(&56u32.to_le_bytes());
        b[HEADER + 16..HEADER + 20].copy_from_slice(&40u32.to_le_bytes());
        b[HEADER + 20..HEADER + 24].copy_from_slice(&512u32.to_le_bytes());
        let p = HEADER + 40;
        b[p] = warning;
        b[p + 1..p + 3].copy_from_slice(&kelvin.to_le_bytes());
        b[p + 3] = 100;
        b[p + 4] = 10;
        b[p + 5] = used;
        b[p + 160..p + 168].copy_from_slice(&errors.to_le_bytes());
        b
    }

    #[test]
    fn the_health_log_parses_like_the_probe_read_it() {
        let b = answer(0, 309, 18, 0);
        let h = parse_health(log_page(&b, b.len()).unwrap()).unwrap();
        assert_eq!(
            h,
            NvmeHealth {
                life_used_pct: 18,
                temp_c: Some(36),
                spare_pct: 100,
                spare_threshold_pct: 10,
                critical_warning: 0,
                media_errors: 0,
            }
        );
        assert!(h.good());
        let b = answer(0x04, 0, 120, 8);
        let h = parse_health(log_page(&b, b.len()).unwrap()).unwrap();
        assert_eq!(h.temp_c, None, "0 K is no sensor");
        assert_eq!((h.life_used_pct, h.media_errors), (120, 8));
        assert!(!h.good());
    }

    #[test]
    fn a_short_or_lying_answer_is_no_health() {
        let b = answer(0, 309, 18, 0);
        // Fewer bytes returned than the page needs.
        assert!(log_page(&b, 100).is_none());
        // A length too short for the fields.
        let mut short = b.clone();
        short[HEADER + 20..HEADER + 24].copy_from_slice(&100u32.to_le_bytes());
        assert!(log_page(&short, short.len()).is_none());
        // An offset past the end.
        let mut far = b.clone();
        far[HEADER + 16..HEADER + 20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(log_page(&far, far.len()).is_none());
        assert!(log_page(&[], 0).is_none());
        assert!(parse_health(&[0u8; 100]).is_none());
        // A huge counter is capped, not wrapped.
        let mut big = b;
        let p = HEADER + 40 + 160;
        big[p..p + 16].copy_from_slice(&u128::MAX.to_le_bytes());
        let h = parse_health(log_page(&big, big.len()).unwrap()).unwrap();
        assert_eq!(h.media_errors, u64::MAX);
    }
}
