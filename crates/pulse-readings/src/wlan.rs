//! Wi-Fi signal strength from Windows' Native Wi-Fi API.
//!
//! Only the received signal strength is asked for
//! (`wlan_intf_opcode_rssi`). The current-connection query, which also gives
//! a signal figure, names the network and its access point, and since
//! Windows 11 24H2 an app without location consent that calls it makes
//! Windows show a location prompt: Pulse never calls it.
//!
//! `wlanapi.dll` is loaded the first time a connected Wi-Fi adapter is shown
//! (never by a hidden Pulse, never on a PC on Ethernet alone), with
//! `LoadLibraryExW` from System32, so the app does not import it.

use core::ffi::c_void;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::core::GUID;

/// `wlan_intf_opcode_rssi`: the signal in dBm, a `LONG`.
const OPCODE_RSSI: u32 = 0x1000_0102;
/// After a failure to open, try again at most this often.
const RETRY: Duration = Duration::from_secs(60);

type Open = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut *mut c_void) -> u32;
type Close = unsafe extern "system" fn(*mut c_void, *const c_void) -> u32;
type Query = unsafe extern "system" fn(
    *mut c_void,
    *const GUID,
    u32,
    *const c_void,
    *mut u32,
    *mut *mut c_void,
    *mut u32,
) -> u32;
type Free = unsafe extern "system" fn(*const c_void);

struct Api {
    lib: HMODULE,
    handle: *mut c_void,
    close: Close,
    query: Query,
    free: Free,
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: the handle and the library were opened by `Api::open`,
        // each closed once, the library last.
        unsafe {
            (self.close)(self.handle, core::ptr::null());
            FreeLibrary(self.lib);
        }
    }
}

impl Api {
    fn open() -> Option<Self> {
        let name: Vec<u16> = "wlanapi.dll".encode_utf16().chain(Some(0)).collect();
        // SAFETY: a system DLL from System32; freed on every path below.
        let lib = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                core::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if lib.is_null() {
            return None;
        }
        // SAFETY: the exports have these signatures (wlanapi.h).
        let api = unsafe {
            let get = |n: &core::ffi::CStr| GetProcAddress(lib, n.as_ptr().cast());
            match (
                get(c"WlanOpenHandle"),
                get(c"WlanCloseHandle"),
                get(c"WlanQueryInterface"),
                get(c"WlanFreeMemory"),
            ) {
                (Some(o), Some(c), Some(q), Some(f)) => {
                    let open: Open = core::mem::transmute(o);
                    let close: Close = core::mem::transmute(c);
                    let query: Query = core::mem::transmute(q);
                    let free: Free = core::mem::transmute(f);
                    let mut version = 0u32;
                    let mut handle: *mut c_void = core::ptr::null_mut();
                    // Client version 2: Windows Vista and later.
                    if open(2, core::ptr::null(), &mut version, &mut handle) == 0
                        && !handle.is_null()
                    {
                        Some(Self {
                            lib,
                            handle,
                            close,
                            query,
                            free,
                        })
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        if api.is_none() {
            // SAFETY: loaded above, nothing from it is alive.
            unsafe { FreeLibrary(lib) };
        }
        api
    }

    fn rssi(&self, guid: &GUID) -> Option<i32> {
        let mut size = 0u32;
        let mut data: *mut c_void = core::ptr::null_mut();
        // SAFETY: valid out pointers; the returned buffer is freed once with
        // WlanFreeMemory after reading its `size` bytes.
        unsafe {
            let r = (self.query)(
                self.handle,
                guid,
                OPCODE_RSSI,
                core::ptr::null(),
                &mut size,
                &mut data,
                core::ptr::null_mut(),
            );
            if r != 0 || data.is_null() {
                return None;
            }
            let v = (size >= 4).then(|| data.cast::<i32>().read_unaligned());
            (self.free)(data);
            v.filter(|d| (-127..=0).contains(d))
        }
    }
}

/// The Wi-Fi signal reader: opened on the first ask, kept open after.
#[derive(Default)]
pub(crate) struct Wlan {
    api: Option<Api>,
    failed_at: Option<Instant>,
}

// SAFETY: used only from the thread that owns the reader; the WLAN client
// handle is not tied to a thread.
unsafe impl Send for Wlan {}

impl Wlan {
    /// The signal of the Wi-Fi interface `guid`, dBm, or `None`.
    pub(crate) fn signal(&mut self, guid: &GUID) -> Option<i32> {
        if self.api.is_none() {
            if self.failed_at.is_some_and(|t| t.elapsed() < RETRY) {
                return None;
            }
            self.api = Api::open();
            if self.api.is_none() {
                self.failed_at = Some(Instant::now());
            }
        }
        self.api.as_ref()?.rssi(guid)
    }
}
