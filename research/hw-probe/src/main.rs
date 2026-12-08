//! Research probe for Pulse: read-only, no kernel driver, no elevation.
//!
//! 1. GPU temperature through AMD ADLX (amdadlx64.dll, loaded from System32).
//! 2. NVMe health and temperature through IOCTL_STORAGE_QUERY_PROPERTY on a
//!    physical drive handle opened with zero desired access.
//!
//! Prints plain text. Opens no window and changes nothing.

#[cfg(not(windows))]
fn main() {
    eprintln!("hw-probe only runs on Windows");
}

#[cfg(windows)]
fn main() {
    let which = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    println!("elevated: {}", win::is_elevated());
    if which == "all" || which == "adlx" {
        adlx::run();
    }
    if which == "all" || which == "nvme" {
        nvme::run();
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn is_elevated() -> bool {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
            let mut ret = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                &mut e as *mut _ as *mut _,
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret,
            );
            CloseHandle(token);
            ok != 0 && e.TokenIsElevated != 0
        }
    }
}

#[cfg(windows)]
mod adlx {
    //! ADLX is a C++ vtable API. Slot numbers come from the public headers
    //! (GPUOpen ADLX, SDK/Include, version 2.0.0.125). IADLXSystem has no
    //! Acquire/Release/QueryInterface prefix; every other interface starts
    //! with Acquire (0), Release (1), QueryInterface (2).
    use super::win::wide;
    use std::ffi::{CStr, c_char, c_void};
    use std::time::Instant;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Obj = *mut c_void;

    unsafe fn slot(o: Obj, i: usize) -> *const c_void {
        unsafe { *(*(o as *const *const *const c_void)).add(i) }
    }

    // fn(this, out) -> ADLX_RESULT
    unsafe fn call_out(o: Obj, i: usize, out: *mut Obj) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, *mut Obj) -> i32 = std::mem::transmute(slot(o, i));
            f(o, out)
        }
    }
    unsafe fn call_out_u32(o: Obj, i: usize, out: *mut u32) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, *mut u32) -> i32 = std::mem::transmute(slot(o, i));
            f(o, out)
        }
    }
    unsafe fn call_out_i32(o: Obj, i: usize, out: *mut i32) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, *mut i32) -> i32 = std::mem::transmute(slot(o, i));
            f(o, out)
        }
    }
    unsafe fn call_out_f64(o: Obj, i: usize, out: *mut f64) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, *mut f64) -> i32 = std::mem::transmute(slot(o, i));
            f(o, out)
        }
    }
    unsafe fn call_at(o: Obj, i: usize, idx: u32, out: *mut Obj) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, u32, *mut Obj) -> i32 = std::mem::transmute(slot(o, i));
            f(o, idx, out)
        }
    }
    unsafe fn call_gpu_metrics(o: Obj, i: usize, gpu: Obj, out: *mut Obj) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj, Obj, *mut Obj) -> i32 = std::mem::transmute(slot(o, i));
            f(o, gpu, out)
        }
    }
    unsafe fn call_noargs(o: Obj, i: usize) -> i32 {
        unsafe {
            let f: extern "system" fn(Obj) -> i32 = std::mem::transmute(slot(o, i));
            f(o)
        }
    }
    unsafe fn release(o: Obj) {
        if !o.is_null() {
            unsafe {
                let f: extern "system" fn(Obj) -> i32 = std::mem::transmute(slot(o, 1));
                f(o);
            }
        }
    }
    unsafe fn cstr(p: *const c_char) -> String {
        if p.is_null() {
            "(null)".into()
        } else {
            unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
        }
    }

    // IADLXSystem slots
    const SYS_GET_GPUS: usize = 1;
    const SYS_GET_PERF_MON: usize = 9;
    // IADLXList slots (shared by IADLXGPUList)
    const LIST_SIZE: usize = 3;
    // The typed At(uint, IADLXGPU**) overload sits after the 8 IADLXList slots (slot 7, the
    // untyped At, answers ADLX_UNKNOWN_INTERFACE).
    const LIST_AT: usize = 11;
    // IADLXGPU slots
    const GPU_TYPE: usize = 5;
    const GPU_NAME: usize = 7;
    const GPU_TOTAL_VRAM: usize = 11;
    // IADLXPerformanceMonitoringServices slots
    const PM_START_TRACKING: usize = 11;
    const PM_STOP_TRACKING: usize = 12;
    const PM_GET_CURRENT_GPU_METRICS: usize = 18;
    // IADLXGPUMetrics slots
    const M_USAGE: usize = 4;
    const M_CLOCK: usize = 5;
    const M_TEMP: usize = 7;
    const M_HOTSPOT: usize = 8;
    const M_POWER: usize = 9;
    const M_FAN: usize = 11;
    const M_VRAM: usize = 12;

    pub fn run() {
        println!("\n=== ADLX (amdadlx64.dll) ===");
        unsafe {
            let t0 = Instant::now();
            let lib = LoadLibraryW(wide("amdadlx64.dll").as_ptr());
            if lib.is_null() {
                println!("LoadLibraryW(amdadlx64.dll) failed");
                return;
            }
            let get = |name: &[u8]| GetProcAddress(lib, name.as_ptr());
            let full_ver = get(b"ADLXQueryFullVersion\0");
            let ver = get(b"ADLXQueryVersion\0");
            let init2 = get(b"ADLXInitialize2\0");
            let init = get(b"ADLXInitialize\0");
            let term = get(b"ADLXTerminate\0");
            println!(
                "exports: QueryFullVersion={} QueryVersion={} Initialize2={} Initialize={} Terminate={}",
                full_ver.is_some(),
                ver.is_some(),
                init2.is_some(),
                init.is_some(),
                term.is_some()
            );
            let mut full = 0u64;
            if let Some(f) = full_ver {
                let f: extern "system" fn(*mut u64) -> i32 = std::mem::transmute(f);
                let r = f(&mut full);
                println!(
                    "ADLXQueryFullVersion -> {r}, driver ADLX {}.{}.{}.{} (0x{full:x})",
                    full >> 48,
                    (full >> 32) & 0xffff,
                    (full >> 16) & 0xffff,
                    full & 0xffff
                );
            }
            if let Some(f) = ver {
                let f: extern "system" fn(*mut *const c_char) -> i32 = std::mem::transmute(f);
                let mut p: *const c_char = std::ptr::null();
                let r = f(&mut p);
                println!("ADLXQueryVersion -> {r}, \"{}\"", cstr(p));
            }

            // Header version 2.0.0.125, then the version the driver reports.
            let header_ver: u64 = (2u64 << 48) | 125;
            let mut sys: Obj = std::ptr::null_mut();
            let mut used = 0u64;
            let mut res = -1;
            for v in [header_ver, full] {
                if v == 0 {
                    continue;
                }
                let r = if let Some(f) = init2 {
                    let f: extern "system" fn(u64, *mut Obj, *mut Obj) -> i32 =
                        std::mem::transmute(f);
                    let mut mapping: Obj = std::ptr::null_mut();
                    f(v, &mut sys, &mut mapping)
                } else if let Some(f) = init {
                    let f: extern "system" fn(u64, *mut Obj) -> i32 = std::mem::transmute(f);
                    f(v, &mut sys)
                } else {
                    -100
                };
                println!("ADLXInitialize2(version 0x{v:x}) -> {r}");
                res = r;
                if r == 0 && !sys.is_null() {
                    used = v;
                    break;
                }
            }
            if res != 0 || sys.is_null() {
                println!("ADLX initialize FAILED");
                return;
            }
            println!(
                "init ok with 0x{used:x}; load + init took {:.1} ms",
                t0.elapsed().as_secs_f64() * 1000.0
            );

            let mut gpus: Obj = std::ptr::null_mut();
            let r = call_out(sys, SYS_GET_GPUS, &mut gpus);
            println!("IADLXSystem::GetGPUs -> {r}");
            if r != 0 {
                return;
            }
            let mut size = 0u32;
            let sz: extern "system" fn(Obj) -> u32 = std::mem::transmute(slot(gpus, LIST_SIZE));
            size = sz(gpus).max(size);
            println!("GPU count: {size}");

            let mut pm: Obj = std::ptr::null_mut();
            let r = call_out(sys, SYS_GET_PERF_MON, &mut pm);
            println!("IADLXSystem::GetPerformanceMonitoringServices -> {r}");
            if r != 0 {
                return;
            }

            let mut gpu_objs = Vec::new();
            for i in 0..size {
                let mut g: Obj = std::ptr::null_mut();
                let r = call_at(gpus, LIST_AT, i, &mut g);
                if r != 0 {
                    println!("GPU {i}: At -> {r}");
                    continue;
                }
                let mut name: *const c_char = std::ptr::null();
                let f: extern "system" fn(Obj, *mut *const c_char) -> i32 =
                    std::mem::transmute(slot(g, GPU_NAME));
                let rn = f(g, &mut name);
                let mut ty = 0i32;
                let rt = call_out_i32(g, GPU_TYPE, &mut ty);
                let mut vram = 0u32;
                let rv = call_out_u32(g, GPU_TOTAL_VRAM, &mut vram);
                println!(
                    "GPU {i}: name=\"{}\" (rc {rn}) type={} (rc {rt}) vramMB={vram} (rc {rv})",
                    cstr(name),
                    match ty {
                        1 => "integrated",
                        2 => "discrete",
                        _ => "undefined",
                    }
                );
                gpu_objs.push((i, g));
            }

            // Without tracking, then with tracking.
            for tracking in [false, true] {
                if tracking {
                    let r = call_noargs(pm, PM_START_TRACKING);
                    println!("StartPerformanceMetricsTracking -> {r}");
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                }
                println!("-- reads, tracking={tracking}");
                for &(i, g) in &gpu_objs {
                    let t = Instant::now();
                    let mut m: Obj = std::ptr::null_mut();
                    let r = call_gpu_metrics(pm, PM_GET_CURRENT_GPU_METRICS, g, &mut m);
                    if r != 0 || m.is_null() {
                        println!(
                            "GPU {i}: GetCurrentGPUMetrics -> {r}  ({:.2} ms)",
                            t.elapsed().as_secs_f64() * 1000.0
                        );
                        continue;
                    }
                    let (mut temp, mut hot, mut pow, mut use_) = (0f64, 0f64, 0f64, 0f64);
                    let (mut clock, mut fan, mut vr) = (0i32, 0i32, 0i32);
                    let rt = call_out_f64(m, M_TEMP, &mut temp);
                    let ms = t.elapsed().as_secs_f64() * 1000.0;
                    let rh = call_out_f64(m, M_HOTSPOT, &mut hot);
                    let rp = call_out_f64(m, M_POWER, &mut pow);
                    let ru = call_out_f64(m, M_USAGE, &mut use_);
                    let rc = call_out_i32(m, M_CLOCK, &mut clock);
                    let rf = call_out_i32(m, M_FAN, &mut fan);
                    let rv = call_out_i32(m, M_VRAM, &mut vr);
                    println!(
                        "GPU {i}: temp={temp:.1} C (rc {rt}) hotspot={hot:.1} C (rc {rh}) power={pow:.1} W (rc {rp}) usage={use_:.1} % (rc {ru}) clock={clock} MHz (rc {rc}) fan={fan} rpm (rc {rf}) vram={vr} MB (rc {rv})  [metrics+temp {ms:.2} ms]"
                    );
                    release(m);
                }
            }

            // Timing: 50 temperature reads per GPU, reusing the services object.
            for &(i, g) in &gpu_objs {
                let mut times = Vec::new();
                for _ in 0..50 {
                    let t = Instant::now();
                    let mut m: Obj = std::ptr::null_mut();
                    let r = call_gpu_metrics(pm, PM_GET_CURRENT_GPU_METRICS, g, &mut m);
                    if r == 0 && !m.is_null() {
                        let mut temp = 0f64;
                        call_out_f64(m, M_TEMP, &mut temp);
                        release(m);
                    }
                    times.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                println!(
                    "GPU {i}: 50 reads, min {:.2} ms, median {:.2} ms, max {:.2} ms",
                    times[0], times[25], times[49]
                );
            }

            call_noargs(pm, PM_STOP_TRACKING);
            for (_, g) in gpu_objs {
                release(g);
            }
            release(pm);
            release(gpus);
            if let Some(t) = term {
                let t: extern "system" fn() -> i32 = std::mem::transmute(t);
                println!("ADLXTerminate -> {}", t());
            }
        }
    }
}

#[cfg(windows)]
mod nvme {
    use super::win::wide;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::IOCTL_STORAGE_QUERY_PROPERTY;

    const STORAGE_DEVICE_PROPERTY: u32 = 0;
    const STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY: u32 = 50;
    const PROPERTY_STANDARD_QUERY: u32 = 0;
    const PROTOCOL_TYPE_NVME: u32 = 3;
    const NVME_DATA_TYPE_LOG_PAGE: u32 = 2;
    const NVME_LOG_PAGE_HEALTH_INFO: u32 = 2;
    const BUS_TYPE_NVME: u32 = 17;
    const PROTO_DATA_LEN: usize = 40;
    const LOG_LEN: usize = 512;

    fn u16le(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u128le(b: &[u8], o: usize) -> u128 {
        u128::from_le_bytes(b[o..o + 16].try_into().unwrap())
    }

    unsafe fn open(path: &str) -> Result<isize, u32> {
        unsafe {
            let h = CreateFileW(
                wide(path).as_ptr(),
                0, // zero desired access: no read, no write, so no admin needed
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if h == INVALID_HANDLE_VALUE {
                Err(GetLastError())
            } else {
                Ok(h as isize)
            }
        }
    }

    unsafe fn ioctl(h: isize, input: &[u8], out: &mut [u8]) -> Result<u32, u32> {
        unsafe {
            let mut ret = 0u32;
            let ok = DeviceIoControl(
                h as _,
                IOCTL_STORAGE_QUERY_PROPERTY,
                input.as_ptr() as _,
                input.len() as u32,
                out.as_mut_ptr() as _,
                out.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            );
            if ok == 0 { Err(GetLastError()) } else { Ok(ret) }
        }
    }

    /// Returns (bus type, "vendor product").
    unsafe fn describe(h: isize) -> Result<(u32, String), u32> {
        let mut q = [0u8; 12];
        q[0..4].copy_from_slice(&STORAGE_DEVICE_PROPERTY.to_le_bytes());
        q[4..8].copy_from_slice(&PROPERTY_STANDARD_QUERY.to_le_bytes());
        let mut out = vec![0u8; 1024];
        let n = unsafe { ioctl(h, &q, &mut out) }? as usize;
        let bus = u32::from_le_bytes(out[28..32].try_into().unwrap());
        let s = |off: usize| -> String {
            if off == 0 || off >= n {
                return String::new();
            }
            let end = out[off..n].iter().position(|&c| c == 0).unwrap_or(n - off);
            String::from_utf8_lossy(&out[off..off + end]).trim().to_string()
        };
        let vendor = u32::from_le_bytes(out[12..16].try_into().unwrap()) as usize;
        let product = u32::from_le_bytes(out[16..20].try_into().unwrap()) as usize;
        Ok((bus, format!("{} {}", s(vendor), s(product)).trim().to_string()))
    }

    /// Reads the NVMe SMART / health log page (0x02). Returns the 512 bytes.
    unsafe fn health_log(h: isize, nsid: u32) -> Result<Vec<u8>, u32> {
        let mut input = vec![0u8; 8 + PROTO_DATA_LEN + LOG_LEN];
        input[0..4].copy_from_slice(&STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY.to_le_bytes());
        input[4..8].copy_from_slice(&PROPERTY_STANDARD_QUERY.to_le_bytes());
        let fields = [
            PROTOCOL_TYPE_NVME,
            NVME_DATA_TYPE_LOG_PAGE,
            NVME_LOG_PAGE_HEALTH_INFO,
            nsid, // ProtocolDataRequestSubValue (namespace id)
            PROTO_DATA_LEN as u32, // ProtocolDataOffset
            LOG_LEN as u32, // ProtocolDataLength
            0,
            0,
            0,
            0,
        ];
        for (i, f) in fields.iter().enumerate() {
            input[8 + i * 4..12 + i * 4].copy_from_slice(&f.to_le_bytes());
        }
        let mut out = vec![0u8; 8 + PROTO_DATA_LEN + LOG_LEN];
        let n = unsafe { ioctl(h, &input, &mut out) }? as usize;
        // STORAGE_PROTOCOL_DATA_DESCRIPTOR: Version, Size, then the specific data.
        let off = 8 + u32::from_le_bytes(out[8 + 16..8 + 20].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(out[8 + 20..8 + 24].try_into().unwrap()) as usize;
        if off + len > n || len < 192 {
            return Err(0xFFFF_0000 | len as u32);
        }
        Ok(out[off..off + len].to_vec())
    }

    pub fn run() {
        println!("\n=== NVMe health (IOCTL_STORAGE_QUERY_PROPERTY, zero desired access) ===");
        for n in 0..16 {
            let path = format!("\\\\.\\PhysicalDrive{n}");
            unsafe {
                let h = match open(&path) {
                    Ok(h) => h,
                    Err(e) => {
                        if e != 2 {
                            println!("{path}: CreateFileW(access 0) failed, error {e}");
                        }
                        continue;
                    }
                };
                let (bus, name) = match describe(h) {
                    Ok(x) => x,
                    Err(e) => {
                        println!("{path}: StorageDeviceProperty failed, error {e}");
                        CloseHandle(h as _);
                        continue;
                    }
                };
                println!("{path}: \"{name}\" busType={bus}{}", if bus == BUS_TYPE_NVME { " (NVMe)" } else { "" });
                if bus != BUS_TYPE_NVME {
                    CloseHandle(h as _);
                    continue;
                }
                let mut data = None;
                let mut good_nsid = 0u32;
                for nsid in [0xFFFF_FFFFu32, 0, 1] {
                    let t = Instant::now();
                    match health_log(h, nsid) {
                        Ok(d) => {
                            println!(
                                "  health log ok with nsid 0x{nsid:x} in {:.3} ms",
                                t.elapsed().as_secs_f64() * 1000.0
                            );
                            data = Some(d);
                            good_nsid = nsid;
                            break;
                        }
                        Err(e) => println!("  health log nsid 0x{nsid:x} failed, error 0x{e:x}"),
                    }
                }
                if let Some(d) = data {
                    let temp_k = u16le(&d, 1);
                    println!("  critical warning: 0x{:02x}", d[0]);
                    println!("  composite temperature: {} K = {} C", temp_k, temp_k as i32 - 273);
                    let sensors: Vec<String> = (0..8)
                        .map(|i| u16le(&d, 200 + i * 2))
                        .filter(|&k| k != 0)
                        .map(|k| format!("{} C", k as i32 - 273))
                        .collect();
                    println!("  temperature sensors 1-8: {}", sensors.join(", "));
                    println!("  available spare: {} % (threshold {} %)", d[3], d[4]);
                    println!("  percentage used: {} %", d[5]);
                    let du_w = u128le(&d, 48);
                    let du_r = u128le(&d, 32);
                    println!(
                        "  data written: {:.2} TB, read: {:.2} TB (512000-byte units)",
                        du_w as f64 * 512_000.0 / 1e12,
                        du_r as f64 * 512_000.0 / 1e12
                    );
                    println!("  power cycles: {}, power-on hours: {}", u128le(&d, 112), u128le(&d, 128));
                    println!("  unsafe shutdowns: {}, media errors: {}", u128le(&d, 144), u128le(&d, 160));
                    println!(
                        "  time over warning temp: {} min, over critical: {} min",
                        u32::from_le_bytes(d[192..196].try_into().unwrap()),
                        u32::from_le_bytes(d[196..200].try_into().unwrap())
                    );
                    // Timing: 50 reads including the open/close cycle and reads on an open handle.
                    let mut on_handle = Vec::new();
                    for _ in 0..50 {
                        let t = Instant::now();
                        let _ = health_log(h, good_nsid);
                        on_handle.push(t.elapsed().as_secs_f64() * 1000.0);
                    }
                    on_handle.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    let mut full = Vec::new();
                    for _ in 0..50 {
                        let t = Instant::now();
                        if let Ok(h2) = open(&path) {
                            let _ = health_log(h2, good_nsid);
                            CloseHandle(h2 as _);
                        }
                        full.push(t.elapsed().as_secs_f64() * 1000.0);
                    }
                    full.sort_by(|a, b| a.partial_cmp(b).unwrap());
                    println!(
                        "  timing, 50 reads on an open handle: min {:.3} ms, median {:.3} ms, max {:.3} ms",
                        on_handle[0], on_handle[25], on_handle[49]
                    );
                    println!(
                        "  timing, 50 open+read+close cycles: min {:.3} ms, median {:.3} ms, max {:.3} ms",
                        full[0], full[25], full[49]
                    );
                }
                CloseHandle(h as _);
            }
        }
    }
}
