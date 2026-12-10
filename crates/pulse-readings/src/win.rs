//! The real reader for Windows: no process handles, no sysinfo.
//!
//! Processor from `GetSystemTimes` deltas, memory from `GlobalMemoryStatusEx`,
//! uptime from `GetTickCount64`, and the apps from one
//! `NtQuerySystemInformation(SystemProcessInformation)` call per read.

use crate::cpu::{self, CoreTimes};
use crate::known::{Known, Probe};
use crate::{AppRow, CpuDetail, Snapshot, Source, Wanted, group, icon, perf, wsl};
use std::collections::HashMap;
use std::time::Instant;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    RelationProcessorCore,
};
use windows_sys::Win32::System::Threading::{GetActiveProcessorCount, GetSystemTimes};

// The offsets below are those of 64-bit Windows.
#[cfg(not(target_pointer_width = "64"))]
compile_error!(
    "pulse-readings reads SYSTEM_PROCESS_INFORMATION at 64-bit offsets: build for a 64-bit Windows target"
);

/// `ALL_PROCESSOR_GROUPS`: count the cores of every processor group.
const ALL_PROCESSOR_GROUPS: u16 = 0xFFFF;

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(
        class: u32,
        info: *mut core::ffi::c_void,
        length: u32,
        returned: *mut u32,
    ) -> i32;
}

// Offsets inside SYSTEM_PROCESS_INFORMATION on 64-bit Windows.
const OFF_NEXT: usize = 0;
const OFF_PRIVATE_WS: usize = 8;
const OFF_CREATE_TIME: usize = 32;
const OFF_USER_TIME: usize = 40;
const OFF_KERNEL_TIME: usize = 48;
const OFF_NAME_LEN: usize = 56;
const OFF_NAME_PTR: usize = 64;
const OFF_PID: usize = 80;
/// `PagefileUsage`: the process's private committed memory, in RAM or not.
const OFF_PAGEFILE: usize = 184;
const MIN_ENTRY: usize = 88;

/// Shortest span (100 ns units, per core) a processor figure is taken over: 250 ms.
const MIN_SPAN: u64 = 2_500_000;

/// A per-process baseline older than this is dropped: the figure would be an
/// average over a stretch when nobody was looking (the panel was hidden).
const BASELINE_MAX_AGE_NS: u128 = 10_000_000_000;
/// Shortest span (ns) a per-process figure is taken over.
const PROC_MIN_SPAN_NS: u128 = 250_000_000;

/// Kernel plus user time per (pid, create time).
type CpuTimes = HashMap<(u32, u64), u64>;

/// One process of the single `SystemProcessInformation` buffer.
struct Proc {
    name: String,
    private_ws: u64,
    /// Private memory that is not in the working set (paged out to disk or
    /// held compressed): the private commit less the private working set.
    out: u64,
    pid: u32,
    create_time: u64,
    /// Kernel plus user time, 100 ns units.
    ///
    /// Checked against the `\Process(*)\% Processor Time` counter over the
    /// same window (`compare_with_pdh_counter`, 2026-11-25, 16 cores): the
    /// figures agree to 0.01 points for `System` (pid 4) and every other
    /// image, tick by tick (for example 4.83 against 4.84, 0.39 against 0.39).
    /// `System` is bursty (0.4 to 4.8 percent from one second to the next), so
    /// a one-second sample of the counter and a tick of the panel taken at
    /// other moments differ a lot. Interrupt and DPC time is not in any
    /// process of this call: it is a separate pseudo-row ("System interrupts",
    /// Task Manager's Details tab, about 1.5 percent of this PC) and is left
    /// out here, as in the `Process` counter. The Idle process (pid 0) has an
    /// empty name and is skipped when grouping on purpose.
    cpu_time: u64,
}

fn system32(file: &str) -> Option<String> {
    let root = std::env::var("SystemRoot").ok()?;
    let p = std::path::Path::new(&root).join("System32").join(file);
    p.is_file().then(|| p.to_string_lossy().into_owned())
}

/// The real machine, for the cache of icon paths.
struct Machine;

impl Probe for Machine {
    fn process_path(&self, pid: u32) -> Option<String> {
        icon::process_path(pid)
    }
    fn stand_in(&self, exe: &str) -> Option<String> {
        system32(group::stand_in_file(exe)?)
    }
    fn system32(&self, exe: &str) -> Option<String> {
        system32(exe)
    }
    fn exists(&self, path: &str) -> bool {
        std::path::Path::new(path).is_file()
    }
    fn description(&self, path: &str) -> Option<String> {
        icon::file_description(path)
    }
}

pub struct Windows {
    last: Option<(u64, u64)>,
    pct: f32,
    cores: u32,
    /// u64 storage so the buffer is 8-byte aligned.
    buf: Vec<u64>,
    /// Per lowercase exe name: the path found and the friendly name from its version info.
    known: Known,
    extras: perf::Extras,
    /// Kernel plus user time per (pid, create time), and when it was taken.
    cpu_base: Option<(Instant, CpuTimes)>,
    /// The last per-process figures, repeated by a read that follows too soon.
    last_pct: HashMap<(u32, u64), f32>,
    wsl: wsl::Query,
    /// The readings in use (see [`Wanted`]).
    wanted: Wanted,
    /// The free page list counter, opened the first time the open panel asks
    /// (`None` before that, or when the counter cannot be opened).
    free_query: Option<Option<perf::Query>>,
    /// The Processor card's: each processor's times at the last read of the
    /// open panel and when, and the figures from them (repeated by a read
    /// that follows too soon). Dropped while the panel is hidden.
    core_base: Option<(Instant, Vec<CoreTimes>)>,
    last_cores: Vec<f32>,
    /// The speed counters, opened like `free_query`.
    speed_query: Option<Option<perf::Query>>,
    /// The model's name and the physical cores, read once, the first time
    /// the open panel asks.
    model: Option<(Option<String>, Option<u32>)>,
}

/// The image name of the Memory Compression store's process.
const MEM_COMPRESSION: &str = "Memory Compression";

/// The counter behind [`crate::MemDetail::free`]: the free and zeroed page
/// lists, what Task Manager's memory composition calls "Free".
const FREE_COUNTER: &str = r"\Memory\Free & Zero Page List Bytes";

/// The counters behind the Processor card's speed: how fast the processors
/// run as a share of their base speed (above 100 with boost), and the base
/// speed in MHz. Task Manager's "Speed" is the one times the other.
const SPEED_COUNTERS: [&str; 2] = [
    r"\Processor Information(_Total)\% Processor Performance",
    r"\Processor Information(_Total)\Processor Frequency",
];

const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: u32 = 8;
/// One SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION: idle, kernel, user, DPC
/// and interrupt times (i64 each), an interrupt count (u32) and padding.
const CORE_ENTRY: usize = 48;

/// Each logical processor's idle and whole time, as Windows lists them for
/// the calling thread's processor group. `None` when the call fails.
fn core_times() -> Option<Vec<CoreTimes>> {
    // At most 64 processors in a group; u64 storage keeps it aligned.
    let mut buf = vec![0u64; 64 * CORE_ENTRY / 8];
    let mut returned = 0u32;
    let len = u32::try_from(buf.len() * 8).ok()?;
    // SAFETY: a buffer of `len` bytes and a valid out pointer.
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
            buf.as_mut_ptr().cast(),
            len,
            &mut returned,
        )
    };
    if status < 0 {
        return None;
    }
    let n = (returned as usize / CORE_ENTRY).min(64);
    Some(
        (0..n)
            .map(|i| {
                let at = i * CORE_ENTRY / 8;
                // Kernel time includes idle time.
                CoreTimes {
                    idle: buf[at],
                    total: buf[at + 1].saturating_add(buf[at + 2]),
                }
            })
            .collect(),
    )
}

/// The model's name from the registry, where Windows keeps what the
/// processor reports about itself.
fn processor_name() -> Option<String> {
    let key: Vec<u16> = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let value: Vec<u16> = "ProcessorNameString"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut buf = [0u16; 128];
    let mut size = u32::try_from(size_of_val(&buf)).ok()?;
    // SAFETY: null-terminated names, a buffer of `size` bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            core::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if r != 0 {
        return None;
    }
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    cpu::tidy_name(&String::from_utf16_lossy(&buf[..n]))
}

/// Physical cores: one record per core from
/// `GetLogicalProcessorInformationEx(RelationProcessorCore)`.
fn physical_cores() -> Option<u32> {
    let mut len = 0u32;
    // SAFETY: asks for the size only.
    unsafe {
        GetLogicalProcessorInformationEx(RelationProcessorCore, core::ptr::null_mut(), &mut len);
    }
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: a buffer of at least `len` bytes.
    let ok = unsafe {
        GetLogicalProcessorInformationEx(RelationProcessorCore, buf.as_mut_ptr().cast(), &mut len)
    };
    if ok == 0 {
        return None;
    }
    // SAFETY: the bytes of the u64 buffer, `len` of them written.
    let bytes = unsafe { core::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), len as usize) };
    // Each record starts with its relationship and its size (u32 each).
    let (mut at, mut n) = (0usize, 0u32);
    while let Some(size) = u32_at(bytes, at + 4) {
        if size == 0 {
            break;
        }
        n += 1;
        at += size as usize;
    }
    (n > 0).then_some(n)
}

/// Processes and threads from `GetPerformanceInfo`, `None` when it fails.
fn counts() -> Option<(u32, u32)> {
    // SAFETY: a zeroed plain-data struct with its size given.
    unsafe {
        let mut p: PERFORMANCE_INFORMATION = core::mem::zeroed();
        let cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
        p.cb = cb;
        (K32GetPerformanceInfo(&mut p, cb) != 0).then_some((p.ProcessCount, p.ThreadCount))
    }
}

/// `SystemStoreInformation`, the store manager's own figures.
const SYSTEM_STORE_INFORMATION: u32 = 109;
/// `MemCompressionInfoRequest`: what the compression store holds.
const MEM_COMPRESSION_INFO_REQUEST: u32 = 22;

/// SYSTEM_STORE_INFORMATION on 64-bit Windows.
#[repr(C)]
struct StoreInformation {
    version: u32,
    class: u32,
    data: *mut core::ffi::c_void,
    length: u32,
}

/// SM_MEM_COMPRESSION_INFO_REQUEST (version 3). Read on a Windows 11 PC by
/// a standard user (2026-12-09): the sizes are bytes; `working_set` equals
/// the Memory Compression process's private working set to the byte, and
/// `compressed_size` is the whole store, most of which can be paged out
/// (3.7 GB, 351 MB of it in RAM, holding 13.7 GB of app memory).
#[repr(C)]
#[derive(Default)]
struct CompressionInfo {
    /// The version in the low 8 bits, the rest spare.
    version: u32,
    pid: u32,
    working_set: u32,
    data_compressed: usize,
    compressed_size: usize,
    unique_data_compressed: usize,
}

/// The memory compression store: the part of it in RAM and how much app
/// memory that part holds, in bytes. The second is the store's own ratio
/// (app memory in, compressed size out) applied to the part in RAM, the
/// estimate Task Manager's "In use (Compressed)" tip gives ("stores an
/// estimated 1.3 GB of data"). `None` when Windows does not answer.
fn compression_store() -> Option<(u64, u64)> {
    let mut info = CompressionInfo {
        version: 3,
        ..CompressionInfo::default()
    };
    let mut req = StoreInformation {
        version: 1,
        class: MEM_COMPRESSION_INFO_REQUEST,
        data: (&raw mut info).cast(),
        length: u32::try_from(size_of::<CompressionInfo>()).ok()?,
    };
    // SAFETY: the request and the structure it points to live through the call.
    let status = unsafe {
        NtQuerySystemInformation(
            SYSTEM_STORE_INFORMATION,
            (&raw mut req).cast(),
            u32::try_from(size_of::<StoreInformation>()).ok()?,
            core::ptr::null_mut(),
        )
    };
    if status < 0 || info.compressed_size == 0 || info.data_compressed < info.compressed_size {
        return None;
    }
    Some(crate::compressed_in_ram(
        u64::from(info.working_set),
        info.data_compressed as u64,
        info.compressed_size as u64,
    ))
}

impl Windows {
    pub fn new() -> Self {
        // SAFETY: no pointers.
        let cores = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1);
        let mut w = Self {
            last: None,
            pct: 0.0,
            cores,
            buf: vec![0; (1 << 20) / 8],
            known: Known::default(),
            extras: perf::Extras::new(),
            cpu_base: None,
            last_pct: HashMap::new(),
            wsl: wsl::Query::default(),
            wanted: Wanted::default(),
            free_query: None,
            core_base: None,
            last_cores: Vec::new(),
            speed_query: None,
            model: None,
        };
        w.cpu_pct();
        w
    }

    /// Whole-machine use since the previous call; 0 on the first call.
    fn cpu_pct(&mut self) -> f32 {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut idle, mut kernel, mut user) = (zero, zero, zero);
        // SAFETY: three valid out pointers.
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return 0.0;
        }
        let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        // Kernel time includes idle time.
        let (idle, total) = (t(idle), t(kernel) + t(user));
        let pct = match self.last {
            // Too short a window (a read right after another) is noise: keep
            // the earlier baseline and figure.
            Some((_, pt)) if (total.saturating_sub(pt)) / u64::from(self.cores) < MIN_SPAN => {
                return self.pct;
            }
            Some((pi, pt)) => {
                let dt = (total - pt) as f64;
                let di = idle.saturating_sub(pi) as f64;
                ((1.0 - di / dt) * 100.0).clamp(0.0, 100.0) as f32
            }
            None => 0.0,
        };
        self.last = Some((idle, total));
        self.pct = pct;
        pct
    }

    /// Each processor's use since the previous read of the open panel; empty
    /// on the first one, after a long gap, and when Windows lists fewer
    /// processors than there are (more than one processor group).
    fn per_core(&mut self, now: Instant) -> Vec<f32> {
        let Some(times) = core_times().filter(|t| t.len() == self.cores as usize) else {
            self.core_base = None;
            return Vec::new();
        };
        match &self.core_base {
            Some((at, _)) if now.duration_since(*at).as_nanos() < PROC_MIN_SPAN_NS => {
                return self.last_cores.clone();
            }
            Some((at, base)) if now.duration_since(*at).as_nanos() <= BASELINE_MAX_AGE_NS => {
                self.last_cores = cpu::core_use(base, &times);
            }
            _ => self.last_cores = Vec::new(),
        }
        self.core_base = Some((now, times));
        self.last_cores.clone()
    }

    /// The Processor card's figures (the open panel only).
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn cpu_detail(&mut self) -> CpuDetail {
        let per_core = self.per_core(Instant::now());
        let (name, physical) = self
            .model
            .get_or_insert_with(|| (processor_name(), physical_cores()))
            .clone();
        let q = self
            .speed_query
            .get_or_insert_with(|| perf::Query::new(&SPEED_COUNTERS));
        let (perf_pct, base) = q
            .as_ref()
            .filter(|q| q.collect())
            .map_or((None, None), |q| (q.value(0), q.value(1)));
        let base_mhz = base.filter(|b| b.is_finite() && *b >= 1.0);
        let speed_mhz = perf_pct
            .zip(base_mhz)
            .map(|(p, b)| p / 100.0 * b)
            .filter(|s| s.is_finite() && *s >= 1.0);
        CpuDetail {
            per_core,
            name,
            physical,
            speed_mhz: speed_mhz.map(|s| s.round() as u32),
            base_mhz: base_mhz.map(|b| b.round() as u32),
        }
    }

    /// Adds the path of one process and the file's own description as the name
    /// (the built-in names win), cached per exe name; see [`Known`].
    fn resolve(&mut self, mut row: AppRow, pids: &[u32]) -> AppRow {
        if let Some((path, desc)) = self.known.resolve(&Machine, &row.exe, pids, Instant::now()) {
            row.path = Some(path);
            if let Some(d) = desc
                && !group::is_builtin(&row.exe)
            {
                row.name = d;
            }
        }
        row
    }

    /// Each process's share of the whole machine in percent, in the order of
    /// `procs`, from the change in kernel plus user time since the last read.
    /// A process not seen before (or a recycled pid: the key includes the
    /// create time) has no baseline and reads 0.
    fn cpu_shares(&mut self, procs: &[Proc]) -> Vec<f32> {
        let now = Instant::now();
        let key = |p: &Proc| (p.pid, p.create_time);
        let Some((at, base)) = &self.cpu_base else {
            return self.start_baseline(now, procs);
        };
        let span_ns = now.duration_since(*at).as_nanos();
        if span_ns > BASELINE_MAX_AGE_NS {
            return self.start_baseline(now, procs);
        }
        if span_ns < PROC_MIN_SPAN_NS {
            // A read right after another: repeat the last figures and keep the
            // older baseline, so the span grows instead of the figure turning
            // to noise.
            return procs
                .iter()
                .map(|p| self.last_pct.get(&key(p)).copied().unwrap_or(0.0))
                .collect();
        }
        // Times are in 100 ns units, per core.
        let denom = span_ns as f64 / 100.0 * f64::from(self.cores);
        let pcts: HashMap<(u32, u64), f32> = procs
            .iter()
            .map(|p| {
                let pct = base.get(&key(p)).map_or(0.0, |prev| {
                    (p.cpu_time.saturating_sub(*prev) as f64 * 100.0 / denom).clamp(0.0, 100.0)
                        as f32
                });
                (key(p), pct)
            })
            .collect();
        let shares = procs.iter().map(|p| pcts[&key(p)]).collect();
        self.cpu_base = Some((now, procs.iter().map(|p| (key(p), p.cpu_time)).collect()));
        self.last_pct = pcts;
        shares
    }

    /// The first read, or one after a long pause: no figures yet, new baseline.
    fn start_baseline(&mut self, now: Instant, procs: &[Proc]) -> Vec<f32> {
        self.cpu_base = Some((
            now,
            procs
                .iter()
                .map(|p| ((p.pid, p.create_time), p.cpu_time))
                .collect(),
        ));
        self.last_pct.clear();
        vec![0.0; procs.len()]
    }

    /// One call for every process; returns (image name, private working set).
    fn processes(&mut self) -> Vec<Proc> {
        processes_into(&mut self.buf)
    }
}

/// One `SystemProcessInformation` call into `buf` (grown when too small).
fn processes_into(buf: &mut Vec<u64>) -> Vec<Proc> {
    let mut returned = 0u32;
    for _ in 0..4 {
        let bytes = buf.len() * 8;
        // SAFETY: the buffer is `bytes` long and `returned` is a valid out pointer.
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION,
                buf.as_mut_ptr().cast(),
                u32::try_from(bytes).unwrap_or(u32::MAX),
                &mut returned,
            )
        };
        if status >= 0 {
            let bytes_ptr = buf.as_ptr().cast::<u8>();
            // SAFETY: the Vec<u64> owns `bytes` initialised bytes.
            let slice = unsafe { core::slice::from_raw_parts(bytes_ptr, bytes) };
            return parse(slice, bytes_ptr as usize);
        }
        if status != STATUS_INFO_LENGTH_MISMATCH {
            return Vec::new();
        }
        let want = (returned as usize + (256 << 10)).div_ceil(8);
        buf.resize(want.max(buf.len() * 2), 0);
    }
    Vec::new()
}

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// Walks the linked entries in `buf`; `base` is the address `buf` starts at,
/// which the name pointers are relative to.
fn parse(buf: &[u8], base: usize) -> Vec<Proc> {
    let mut out = Vec::new();
    let mut at = 0usize;
    while at + MIN_ENTRY <= buf.len() {
        let next = u32_at(buf, at + OFF_NEXT).unwrap_or(0) as usize;
        let private = u64_at(buf, at + OFF_PRIVATE_WS).unwrap_or(0);
        let len = buf
            .get(at + OFF_NAME_LEN..at + OFF_NAME_LEN + 2)
            .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
        let ptr = u64_at(buf, at + OFF_NAME_PTR).unwrap_or(0) as usize;
        let name = ptr
            .checked_sub(base)
            .and_then(|o| buf.get(o..o.checked_add(len)?))
            .map(|b| {
                let units: Vec<u16> = b
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                String::from_utf16_lossy(&units)
            })
            .unwrap_or_default();
        let pid = u64_at(buf, at + OFF_PID).unwrap_or(0) as u32;
        let create_time = u64_at(buf, at + OFF_CREATE_TIME).unwrap_or(0);
        let cpu_time = u64_at(buf, at + OFF_USER_TIME)
            .unwrap_or(0)
            .saturating_add(u64_at(buf, at + OFF_KERNEL_TIME).unwrap_or(0));
        let commit = u64_at(buf, at + OFF_PAGEFILE).unwrap_or(0);
        out.push(Proc {
            name,
            private_ws: private,
            out: commit.saturating_sub(private),
            pid,
            create_time,
            cpu_time,
        });
        if next == 0 {
            break;
        }
        at += next;
    }
    out
}

impl Source for Windows {
    fn want(&mut self, wanted: Wanted) {
        self.wanted = wanted;
    }

    fn read(&mut self, with_apps: bool) -> Snapshot {
        let cpu_pct = self.cpu_pct();
        // SAFETY: zeroed plain-data structs with their size fields set.
        let (mem_used, mem_total, mut mem) = unsafe {
            let mut m: MEMORYSTATUSEX = core::mem::zeroed();
            m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) == 0 {
                (0, 0, crate::MemDetail::default())
            } else {
                // The "page file" fields are the commit limit and what is
                // left of it, so the commit charge is their difference.
                let limit = m.ullTotalPageFile;
                (
                    m.ullTotalPhys.saturating_sub(m.ullAvailPhys),
                    m.ullTotalPhys,
                    crate::MemDetail {
                        available: m.ullAvailPhys,
                        committed: (limit > 0).then(|| limit.saturating_sub(m.ullAvailPageFile)),
                        commit_limit: (limit > 0).then_some(limit),
                        ..crate::MemDetail::default()
                    },
                )
            }
        };
        if with_apps {
            // Only the open panel shows these: a hidden Pulse never opens the
            // counter or asks for the counts.
            let q = self
                .free_query
                .get_or_insert_with(|| perf::Query::new(&[FREE_COUNTER]));
            mem.free = q
                .as_ref()
                .filter(|q| q.collect())
                .and_then(|q| q.value(0))
                .filter(|v| v.is_finite() && *v >= 0.0)
                .map(|v| v as u64);
            if let Some((p, t)) = counts() {
                (mem.processes, mem.threads) = (Some(p), Some(t));
            }
        } else {
            // A hidden Pulse keeps no per-processor baseline and no speed
            // query (opened again the next time the panel opens).
            self.core_base = None;
            self.last_cores = Vec::new();
            self.speed_query = None;
        }
        let cpu = if with_apps {
            self.cpu_detail()
        } else {
            CpuDetail::default()
        };
        let cores = self.cores;
        // SAFETY: no arguments.
        let uptime_s = unsafe { GetTickCount64() } / 1000;
        let (apps, apps_by_cpu, wsl) = if with_apps {
            self.known.begin_read();
            let procs = self.processes();
            mem.compressed = procs
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(MEM_COMPRESSION))
                .map(|p| p.private_ws);
            // What the store holds: the store manager's own figure.
            mem.compressed_holds = compression_store().map(|(_, holds)| holds);
            // Each app's private memory out of its working set, per image.
            let mut outs: HashMap<String, u64> = HashMap::new();
            for p in &procs {
                *outs.entry(p.name.to_ascii_lowercase()).or_default() += p.out;
            }
            let out_of = |exe: &str| outs.get(&exe.to_ascii_lowercase()).copied().unwrap_or(0);
            let shares = self.cpu_shares(&procs);
            let groups = group::group(
                procs
                    .into_iter()
                    .zip(shares)
                    .map(|(p, share)| (p.name, p.private_ws, p.pid, share)),
            );
            let by_mem = groups
                .by_mem
                .into_iter()
                .map(|(mut row, pids)| {
                    row.out_bytes = out_of(&row.exe);
                    self.resolve(row, &pids)
                })
                .collect();
            let by_cpu = groups
                .by_cpu
                .into_iter()
                .map(|(mut row, pids)| {
                    row.out_bytes = out_of(&row.exe);
                    self.resolve(row, &pids)
                })
                .collect();
            let wsl = groups.vm.map(|(mem_bytes, cpu_pct)| {
                let found = self.wsl.poll(true);
                crate::Wsl {
                    mem_bytes,
                    cpu_pct,
                    procs: found.procs,
                    sessions: found.sessions,
                    dev_servers: found.dev_servers,
                    swap_used: found.swap_used,
                }
            });
            if wsl.is_none() {
                self.wsl.poll(false);
            }
            (by_mem, by_cpu, wsl)
        } else {
            (Vec::new(), Vec::new(), None)
        };
        let x = self.extras.read(self.wanted, with_apps);
        let mut snap = Snapshot {
            cpu_pct,
            cores,
            uptime_s,
            mem_used,
            mem_total,
            apps,
            apps_by_cpu,
            wsl,
            gpu_pct: crate::busiest_gpu(&x.gpus).and_then(|g| g.busy_pct),
            gpus: x.gpus,
            net_down_bps: x.net_down_bps,
            net_up_bps: x.net_up_bps,
            battery: x.battery,
            mem,
            cpu,
            gpu_detail: x.gpu_detail,
            drive_detail: x.drive_detail,
            net_detail: x.net_detail,
            ..Snapshot::default()
        };
        snap.set_drives(x.drives);
        snap
    }

    fn app_totals(&mut self) -> Vec<crate::AppTotal> {
        // A buffer of its own, freed when the scan is done: this runs while
        // the panel is hidden, and the shared 1 MB buffer would otherwise
        // stay in the trimmed working set (measured: +1.1 MB hidden).
        let mut buf = vec![0u64; self.buf.len()];
        let procs = processes_into(&mut buf);
        drop(buf);
        group::totals(
            procs.into_iter().map(|p| (p.name, p.private_ws)),
            crate::APP_TOTALS,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tests that need this particular PC (WSL running with a "Claude Code"
    /// process, the shell icon cache, `explorer.exe` with its English
    /// description) run only with `PULSE_LIVE_TESTS=1`; a clean CI runner
    /// has none of that.
    fn live(test: &str) -> bool {
        let on = std::env::var_os("PULSE_LIVE_TESTS").is_some_and(|v| v != "0" && !v.is_empty());
        if !on {
            println!("skipped {test}: set PULSE_LIVE_TESTS=1 to run it on a real PC");
        }
        on
    }

    /// Whether this process runs elevated (an administrator's full token).
    fn elevated() -> bool {
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Security::{
            GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
        };
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        // SAFETY: a token handle of our own process and a plain-data out struct.
        unsafe {
            let mut token: HANDLE = core::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let mut e: TOKEN_ELEVATION = core::mem::zeroed();
            let mut len = 0u32;
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                (&raw mut e).cast(),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            );
            windows_sys::Win32::Foundation::CloseHandle(token);
            ok != 0 && e.TokenIsElevated != 0
        }
    }

    /// This PC (`PULSE_LIVE_TESTS=1`): the compression store's figures are
    /// read, and its part in RAM matches the Memory Compression process's
    /// private working set (so the sizes are bytes, as taken). Prints whether
    /// the test ran elevated: the figure is used because a standard user
    /// gets it (run unelevated on the owner's PC, 2026-12-09).
    #[test]
    fn compression_store_reads_without_admin() {
        if !live("compression_store_reads_without_admin") {
            return;
        }
        let store = compression_store();
        let mut w = Windows::new();
        let s = w.read(true);
        let apps_out: u64 = s.apps.iter().map(|a| a.out_bytes).sum();
        println!(
            "elevated: {}, store (stored, holds): {store:?}, Memory Compression process: {:?}, top apps not in RAM: {apps_out}",
            elevated(),
            s.mem.compressed
        );
        let (stored, holds) = store.expect("the store's figures");
        assert!(holds >= stored, "{stored} {holds}");
        let process = s.mem.compressed.expect("the store's process");
        // Read a moment apart: within a quarter of each other.
        let (a, b) = (stored as f64, process as f64);
        assert!(
            (a - b).abs() <= a.max(b) / 4.0,
            "{stored} against {process}"
        );
    }

    /// Any Windows (CI too): the Memory card's figures are read without
    /// administrator rights, hidden reads skip the panel-only ones, and the
    /// parts fit inside the totals.
    #[test]
    fn memory_detail_reads_without_admin() {
        let mut w = Windows::new();
        let hidden = w.read(false);
        assert!(hidden.mem.available > 0 && hidden.mem.available <= hidden.mem_total);
        assert_eq!((hidden.mem.free, hidden.mem.processes), (None, None));
        let s = w.read(true);
        let m = s.mem;
        let free = m.free.expect("the free page list counter");
        assert!(free <= m.available, "{m:?}");
        assert!(m.standby().is_some());
        let (c, l) = (m.committed.expect("commit"), m.commit_limit.expect("limit"));
        assert!(c > 0 && c <= l, "{m:?}");
        assert!(l >= s.mem_total, "{m:?}");
        assert!(m.processes.is_some_and(|p| p > 10), "{m:?}");
        assert!(
            m.threads.is_some_and(|t| t > m.processes.unwrap_or(0)),
            "{m:?}"
        );
        let t = w.app_totals();
        assert!(!t.is_empty() && t.len() <= crate::APP_TOTALS);
        assert!(t.windows(2).all(|p| p[0].mem_bytes >= p[1].mem_bytes));
    }

    /// The Processor card's figures: none while hidden, each processor from
    /// the second open read, the model and the cores once. The speed counter
    /// is missing on some virtual machines, so it is printed, not required.
    #[test]
    fn processor_detail_reads_without_admin() {
        let mut w = Windows::new();
        assert_eq!(w.read(false).cpu, CpuDetail::default());
        let first = w.read(true);
        assert!(first.cpu.per_core.is_empty(), "{:?}", first.cpu);
        std::thread::sleep(std::time::Duration::from_millis(400));
        let s = w.read(true);
        let c = &s.cpu;
        if s.cores <= 64 {
            assert_eq!(c.per_core.len(), s.cores as usize, "{c:?}");
        }
        assert!(c.per_core.iter().all(|p| (0.0..=100.0).contains(p)));
        assert!(c.name.as_ref().is_some_and(|n| !n.is_empty()), "{c:?}");
        assert!(c.physical.is_some_and(|p| p >= 1 && p <= s.cores), "{c:?}");
        println!(
            "processor: {:?}, {:?} cores, {} logical, speed {:?} of base {:?} MHz",
            c.name, c.physical, s.cores, c.speed_mhz, c.base_mhz
        );
        assert!(w.speed_query.is_some());
        // Hidden again: the baseline and the speed query go.
        assert_eq!(w.read(false).cpu, CpuDetail::default());
        assert!(w.core_base.is_none() && w.last_cores.is_empty());
        assert!(w.speed_query.is_none());
    }

    /// Any Windows (CI too, which has no AMD card): the Graphics, Drives and
    /// Network cards' figures are read without administrator rights, hidden
    /// reads leave them out, and a card without AMD's library has no
    /// temperature rather than a wrong one.
    #[test]
    fn card_details_read_without_admin() {
        let mut w = Windows::new();
        let hidden = w.read(false);
        assert!(hidden.gpu_detail.is_empty());
        assert!(hidden.drive_detail.drives.is_empty());
        assert!(hidden.drive_detail.speeds, "speeds are wanted by default");
        assert!(hidden.net_detail.adapters.is_empty());
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = w.read(true);
        // One detail per card, in the same order.
        assert_eq!(s.gpu_detail.len(), s.gpus.len());
        for (d, g) in s.gpu_detail.iter().zip(&s.gpus) {
            assert_eq!(d.luid, g.luid);
            assert!(
                d.temp_c.is_none_or(|t| (-30.0..=150.0).contains(&t)),
                "{d:?}"
            );
            assert!(
                d.hotspot_c.is_none_or(|t| (-30.0..=150.0).contains(&t)),
                "{d:?}"
            );
        }
        // One disk entry per drive; an NVMe health is plausible when given,
        // and only NVMe drives have one.
        assert_eq!(s.drive_detail.drives.len(), s.drives.len());
        for (d, v) in s.drive_detail.drives.iter().zip(&s.drives) {
            assert_eq!(d.name, v.name);
            if let Some(h) = d.health {
                assert_eq!(d.bus, Some(crate::DriveBus::Nvme), "{d:?}");
                assert!(h.temp_c.is_none_or(|t| (-20..=120).contains(&t)), "{d:?}");
                assert!(h.spare_pct <= 100, "{d:?}");
            }
        }
        let c = s.drive_detail.of("C:").expect("C: has an entry");
        assert!(c.bus.is_some(), "the system drive's disk is found: {c:?}");
        // Adapters: only Ethernet and Wi-Fi, a disconnected one moves nothing,
        // and Ethernet has no signal.
        for a in &s.net_detail.adapters {
            assert!(a.connected || (a.down_bps, a.up_bps) == (0, 0), "{a:?}");
            if a.kind == crate::NetKind::Ethernet {
                assert_eq!(a.signal_dbm, None, "{a:?}");
            }
        }
        // Closing the panel drops them again.
        assert!(w.read(false).net_detail.adapters.is_empty());
    }

    /// The owner's PC: AMD temperatures for both cards, the 990 PRO's health
    /// and the adapters, with the cost of each read. Prints what it reads.
    #[test]
    fn live_card_details() {
        if !live("live_card_details") {
            return;
        }
        let mut x = perf::Extras::new();
        let w = Wanted::default();
        let t = Instant::now();
        let first = x.read(w, true);
        println!("first open read: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let mut times = Vec::new();
        let mut last = first;
        for _ in 0..20 {
            let t = Instant::now();
            last = x.read(w, true);
            times.push(t.elapsed().as_secs_f64() * 1e3);
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        times.sort_by(f64::total_cmp);
        println!(
            "open reads: median {:.2} ms, max {:.2} ms",
            times[10], times[19]
        );
        let mut hidden = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            x.read(w, false);
            hidden.push(t.elapsed().as_secs_f64() * 1e3);
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        hidden.sort_by(f64::total_cmp);
        println!(
            "hidden reads: median {:.2} ms, max {:.2} ms",
            hidden[10], hidden[19]
        );
        for (g, d) in last.gpus.iter().zip(&last.gpu_detail) {
            println!("gpu {:<28} {d:?}", g.name);
        }
        for d in &last.drive_detail.drives {
            println!("drive {d:?}");
        }
        for a in &last.net_detail.adapters {
            println!("adapter {a:?}");
        }
        assert!(
            last.gpu_detail.iter().any(|d| d.temp_c.is_some()),
            "an AMD card has a temperature"
        );
        assert!(
            last.drive_detail.drives.iter().any(|d| d.health.is_some()),
            "the NVMe drive has its health"
        );
        assert!(!last.net_detail.adapters.is_empty());
    }

    /// (working set, private bytes) of this process, MB.
    fn own_memory() -> (f64, f64) {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        // SAFETY: a zeroed plain-data struct with its size given.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS_EX = core::mem::zeroed();
            let cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            c.cb = cb;
            K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), cb);
            let mb = |b: usize| b as f64 / 1_048_576.0;
            (mb(c.WorkingSetSize), mb(c.PrivateUsage))
        }
    }

    /// The cost of each new read on this PC, and what loading AMD's library
    /// adds to the process and gives back when the worker ends.
    #[test]
    fn live_detail_costs() {
        if !live("live_detail_costs") {
            return;
        }
        let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            (v[v.len() / 2], v[v.len() - 1])
        };
        let gpus = crate::perf::Extras::new()
            .read(Wanted::default(), false)
            .gpus;
        let before = own_memory();
        let mut temps = crate::adlx::Temps::default();
        let t = Instant::now();
        let first = temps.read();
        println!(
            "adlx first read (load, start, read): {:.1} ms, {} cards",
            ms(t),
            first.len()
        );
        let loaded = own_memory();
        let mut v = Vec::new();
        for _ in 0..50 {
            let t = Instant::now();
            temps.read();
            v.push(ms(t));
        }
        let (m, x) = median(v);
        println!("adlx read: median {m:.3} ms, max {x:.3} ms");
        drop(temps);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let after = own_memory();
        println!(
            "memory (working set, private MB): before {before:.1?}, loaded {loaded:.1?}, unloaded {after:.1?}"
        );
        let mut v = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            crate::health::win::identify("C:");
            v.push(ms(t));
        }
        let (m, x) = median(v);
        println!("identify C: median {m:.3} ms, max {x:.3} ms");
        let (disk, ..) = crate::health::win::identify("C:").expect("C: disk");
        let mut nsid = 0;
        let mut v = Vec::new();
        for _ in 0..50 {
            let t = Instant::now();
            crate::health::win::health(disk, &mut nsid);
            v.push(ms(t));
        }
        let (m, x) = median(v);
        println!("nvme health (open, read, close): median {m:.3} ms, max {x:.3} ms");
        let mut cards = crate::cards::Cards::new();
        let mut v = Vec::new();
        for _ in 0..20 {
            let t = Instant::now();
            cards.detail(&gpus);
            v.push(ms(t));
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let (m, x) = median(v);
        println!(
            "graphics detail (shared memory counter and temperatures): median {m:.3} ms, max {x:.3} ms"
        );
        let mut x = crate::perf::Extras::new();
        let w = Wanted {
            graphics: false,
            drive_speed: false,
        };
        let (mut open, mut hid) = (Vec::new(), Vec::new());
        for i in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let t = Instant::now();
            x.read(w, i % 2 == 0);
            if i % 2 == 0 { &mut open } else { &mut hid }.push(ms(t));
        }
        let (mo, xo) = median(open);
        let (mh, xh) = median(hid);
        println!(
            "drives and network only: open {mo:.3} ms (max {xo:.3}), hidden {mh:.3} ms (max {xh:.3})"
        );
    }

    #[test]
    fn icons_and_names_come_from_the_exe() {
        if !live("icons_and_names_come_from_the_exe") {
            return;
        }
        let path = r"C:\Windows\explorer.exe";
        let img = crate::icon_rgba(path, 32).expect("explorer has an icon");
        assert_eq!((img.width, img.height), (32, 32));
        assert_eq!(img.rgba.len(), 32 * 32 * 4);
        assert!(img.rgba.chunks_exact(4).any(|p| p[3] > 0));
        assert_eq!(
            icon::file_description(path).as_deref(),
            Some("Windows Explorer")
        );
    }

    #[test]
    fn every_stand_in_has_an_icon() {
        if !live("every_stand_in_has_an_icon") {
            return;
        }
        let mut checked = 0;
        for (key, file) in group::STAND_INS {
            let Some(path) = system32(file) else { continue };
            let img =
                crate::icon_rgba(&path, 32).unwrap_or_else(|| panic!("{key}: no icon from {path}"));
            assert_eq!(img.rgba.len(), 32 * 32 * 4, "{key}");
            assert!(img.rgba.chunks_exact(4).any(|p| p[3] > 0), "{key}: blank");
            checked += 1;
        }
        assert!(checked > 0);
    }

    #[test]
    fn reads_plausible_figures() {
        let mut w = Windows::new();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = w.read(true);
        assert!(s.cores >= 1);
        assert!(s.mem_total > 0 && s.mem_used <= s.mem_total);
        assert!((0.0..=100.0).contains(&s.cpu_pct));
        assert!(!s.apps.is_empty() && s.apps.len() <= group::TOP);
        assert!(s.apps.windows(2).all(|p| p[0].mem_bytes >= p[1].mem_bytes));
        assert!(w.read(false).apps.is_empty());
        // Drive, graphics and network are read on every call.
        std::thread::sleep(std::time::Duration::from_millis(400));
        let s = w.read(false);
        assert!(s.disk_total > 0 && s.disk_free <= s.disk_total);
        // Every PC has its system drive among the fixed drives.
        assert!(!s.drives.is_empty());
        assert!(s.drives.iter().all(|d| d.total > 0 && d.free <= d.total));
        assert!(s.drives.iter().any(|d| d.name == "C:"));
        assert!(s.gpu_pct.is_none_or(|g| (0.0..=100.0).contains(&g)));
        assert_eq!(
            s.gpu_pct,
            crate::busiest_gpu(&s.gpus).and_then(|g| g.busy_pct)
        );
        for g in &s.gpus {
            assert!(g.busy_pct.is_none_or(|v| (0.0..=100.0).contains(&v)));
            assert!(!g.name.contains("Basic Render"), "{}", g.name);
        }
        assert!(s.battery.is_none_or(|b| b.pct <= 100));
    }

    #[test]
    fn live_cpu_ranking_and_wsl() {
        if !live("live_cpu_ranking_and_wsl") {
            return;
        }
        let mut w = Windows::new();
        let first = w.read(true);
        assert!(
            first.apps_by_cpu.iter().all(|a| a.cpu_pct == 0.0),
            "first read has no baseline"
        );
        std::thread::sleep(std::time::Duration::from_secs(1));
        let s = w.read(true);
        assert!(!s.apps_by_cpu.is_empty() && s.apps_by_cpu.len() <= group::TOP);
        assert!(
            s.apps_by_cpu
                .windows(2)
                .all(|p| p[0].cpu_pct >= p[1].cpu_pct)
        );
        let sum: f32 = s.apps_by_cpu.iter().map(|a| a.cpu_pct).sum();
        assert!((0.0..=105.0).contains(&sum), "sum {sum}");
        println!("top by cpu (machine {:.1}%):", s.cpu_pct);
        for a in &s.apps_by_cpu {
            println!("  {:<28} {:>5.1}%  x{}", a.exe, a.cpu_pct, a.processes);
        }
        // WSL is running on this PC; the query is asynchronous.
        let start = std::time::Instant::now();
        let mut snap = s;
        while start.elapsed() < std::time::Duration::from_secs(10) {
            if snap
                .wsl
                .as_ref()
                .is_some_and(|w| !w.procs.is_empty() && !w.sessions.is_empty())
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            snap = w.read(true);
        }
        let wsl = snap.wsl.expect("vmmemWSL exists while WSL runs");
        println!("wsl: {} MiB, {:.1}%", wsl.mem_bytes >> 20, wsl.cpu_pct);
        for p in &wsl.procs {
            println!(
                "  {:<30} agent={} x{} {} MiB ports={:?}",
                p.label,
                p.agent,
                p.count,
                p.mem_bytes >> 20,
                p.ports
            );
        }
        println!("dev servers: {:?}", wsl.dev_servers);
        // `ss` is part of the distro here, so the count is known; ports are
        // ascending and only on rows that are dev servers.
        assert!(wsl.dev_servers.is_some(), "no dev server count");
        assert!(
            wsl.procs
                .iter()
                .all(|p| p.ports.windows(2).all(|w| w[0] < w[1]))
        );
        println!("sessions: {}", wsl.agent_count());
        for x in &wsl.sessions {
            println!(
                "  {:<14} folder={:?} busy={} run={:?}s x {} MiB {:.2}%",
                x.label,
                x.folder,
                x.busy,
                x.run_secs,
                x.mem_bytes >> 20,
                x.cpu_pct
            );
        }
        assert!(wsl.mem_bytes > 0 && wsl.procs.len() <= 12);
        assert!(wsl.procs.iter().all(|p| !p.agent));
        assert!(
            wsl.sessions.iter().any(|x| x.label == "Claude Code"),
            "no Claude Code session in {:?}",
            wsl.sessions
        );
        assert!(
            wsl.sessions
                .iter()
                .all(|x| x.folder.as_deref().is_none_or(|f| !f.contains('/'))),
            "a folder is a path: {:?}",
            wsl.sessions
        );
        assert!(w.read(false).wsl.is_none());
    }

    /// The reader against the PDH counter over the same window (a few seconds,
    /// `PULSE_COMPARE_SECS`, default 10): both are started together, both are
    /// read together. Prints per image name the reader's share and the
    /// counter's `% Processor Time` divided by the core count, for `System`,
    /// the busiest apps, `Idle` and `_Total`.
    #[test]
    fn compare_with_pdh_counter() {
        if !live("compare_with_pdh_counter") {
            return;
        }
        let secs: u64 = std::env::var("PULSE_COMPARE_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10);
        let mut w = Windows::new();
        let cores = f64::from(w.cores);
        let q = perf::Query::new(&[r"\Process(*)\% Processor Time"]).expect("PDH query");
        let first = w.processes();
        w.cpu_shares(&first);
        q.collect();
        // The reader is polled once a second like the app does (a baseline
        // older than ten seconds is dropped on purpose); its figures are
        // averaged over the window with the length of each tick as weight.
        // One-second pairs for System, and the interrupt and DPC time the
        // counters keep apart from every process (Task Manager's Details tab
        // shows it as "System interrupts").
        let tick = perf::Query::new(&[
            r"\Process(System)\% Processor Time",
            r"\Processor Information(_Total)\% Interrupt Time",
            r"\Processor Information(_Total)\% DPC Time",
        ])
        .expect("PDH tick query");
        let (mut irq, mut dpc, mut n) = (0.0, 0.0, 0.0);
        println!("tick: System reader / System pdh / interrupt / dpc (percent of the machine)");
        let started = Instant::now();
        let mut ours: HashMap<String, f64> = HashMap::new();
        let mut last = started;
        while started.elapsed() < std::time::Duration::from_secs(secs) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let procs = w.processes();
            let shares = w.cpu_shares(&procs);
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f64();
            last = now;
            for (p, s) in procs.iter().zip(&shares) {
                let name = if p.pid == 0 { "idle" } else { &p.name };
                let name = name.trim_end_matches(".exe").to_ascii_lowercase();
                *ours.entry(name).or_default() += f64::from(*s) * dt;
            }
            tick.collect();
            let sys_reader = procs
                .iter()
                .zip(&shares)
                .find(|(p, _)| p.pid == 4)
                .map_or(0.0, |(_, s)| *s);
            let v = |i| tick.value(i).unwrap_or(0.0);
            println!(
                "  {:>6.2} {:>6.2} {:>6.2} {:>6.2}",
                sys_reader,
                v(0) / cores,
                v(1),
                v(2)
            );
            irq += v(1);
            dpc += v(2);
            n += 1.0;
        }
        println!("interrupts {:.2}%, dpc {:.2}% (mean)", irq / n, dpc / n);
        q.collect();
        let total = started.elapsed().as_secs_f64();
        for v in ours.values_mut() {
            *v /= total;
        }
        let pdh = q.instances(0).expect("PDH instances");
        let mut theirs: HashMap<String, f64> = HashMap::new();
        for (name, v, ok) in &pdh {
            if !ok {
                continue;
            }
            // "chrome#12" is the 13th chrome: fold it into "chrome".
            let base = name.split('#').next().unwrap_or(name).to_ascii_lowercase();
            *theirs.entry(base).or_default() += v / cores;
        }
        let mut names: Vec<&String> = theirs.keys().collect();
        names.sort_by(|a, b| theirs[*b].total_cmp(&theirs[*a]));
        println!("window {secs} s, {cores} cores; percent of the whole machine");
        println!("{:<28} {:>8} {:>8}", "image", "reader", "pdh");
        let mut shown = 0;
        for n in names {
            if matches!(n.as_str(), "_total" | "idle" | "system") || shown < 3 {
                if !matches!(n.as_str(), "_total" | "idle" | "system") {
                    shown += 1;
                }
                println!(
                    "{:<28} {:>8.2} {:>8.2}",
                    n,
                    ours.get(n).copied().unwrap_or(0.0),
                    theirs[n]
                );
            }
        }
        println!(
            "{:<28} {:>8.2} {:>8}",
            "(reader sum incl. idle)",
            ours.values().sum::<f64>(),
            ""
        );
        // PDH caps one instance at 100 (one core) unless asked not to, so only
        // instances below that are comparable.
        let mut compared = 0;
        for (name, theirs) in &theirs {
            let comparable = *theirs < 100.0 / cores - 0.5 && !matches!(name.as_str(), "_total");
            if !comparable || *theirs < 0.3 {
                continue;
            }
            let mine = ours.get(name).copied().unwrap_or(0.0);
            assert!(
                (mine - theirs).abs() <= 0.3 + 0.1 * theirs,
                "{name}: reader {mine:.2} against counter {theirs:.2}"
            );
            compared += 1;
        }
        assert!(compared > 0, "nothing to compare");
    }

    /// This PC has a discrete card with video memory and the processor's
    /// integrated graphics; the software adapter is left out.
    #[test]
    fn live_graphics_cards() {
        if !live("live_graphics_cards") {
            return;
        }
        let mut w = Windows::new();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let s = w.read(false);
        for g in &s.gpus {
            println!(
                "{:#018x} {:<32} busy {:?} lead {:?} used {:?} MiB of {:?} MiB",
                g.luid,
                g.name,
                g.busy_pct,
                g.lead,
                g.mem_used.map(|b| b >> 20),
                g.mem_total.map(|b| b >> 20)
            );
        }
        assert!(!s.gpus.is_empty(), "no card");
        assert!(s.gpus.iter().all(|g| !g.name.is_empty()));
        assert!(s.gpus.iter().all(|g| !g.name.contains("Microsoft Basic")));
        let big = s.gpus.iter().max_by_key(|g| g.mem_total).expect("a card");
        assert!(big.mem_total.unwrap_or(0) >= 4 << 30, "{big:?}");
        assert!(
            big.mem_used
                .is_some_and(|u| u > 0 && u <= big.mem_total.unwrap())
        );
        assert!(big.busy_pct.is_some());
    }
}
