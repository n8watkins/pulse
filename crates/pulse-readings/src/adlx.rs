//! Graphics card temperatures through AMD's own library, ADLX
//! (`amdadlx64.dll`, part of the AMD driver), with no extra driver and no
//! administrator rights (proven on the owner's PC, see
//! docs/HARDWARE-READINGS.md).
//!
//! The library is loaded lazily, by a worker thread of its own, the first
//! time the open panel asks: the reader thread only sends a request and
//! takes the newest answer, waiting a few milliseconds at most, so a slow or
//! hung driver call can never stall it. A PC without the library (no AMD
//! card) gets "no temperature" and the library is never asked for again.
//! The worker unloads it and ends half a minute after the last request (the
//! panel was closed), so a hidden Pulse does not carry it.
//!
//! Matching ADLX's cards to the adapter list is pure and tested everywhere.

use crate::Gpu;

/// One card as ADLX reports it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AmdCard {
    pub name: String,
    /// From ADLX's GPU type: integrated (1) or discrete (2).
    pub integrated: Option<bool>,
    pub temp_c: Option<f32>,
    pub hotspot_c: Option<f32>,
}

/// A name as it compares: lower case, single spaces.
fn key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// For each of `gpus`, the ADLX card of the same name in the same place
/// among the cards of that name (so two identical cards pair in order).
/// A card ADLX does not list (any card that is not AMD) gets `None`.
pub(crate) fn match_cards<'a>(gpus: &[Gpu], amd: &'a [AmdCard]) -> Vec<Option<&'a AmdCard>> {
    gpus.iter()
        .enumerate()
        .map(|(i, g)| {
            let k = key(&g.name);
            if k.is_empty() {
                return None;
            }
            let nth = gpus[..i].iter().filter(|o| key(&o.name) == k).count();
            amd.iter().filter(|a| key(&a.name) == k).nth(nth)
        })
        .collect()
}

/// A temperature as the driver gives it, `None` when it is no reading
/// (not finite, or outside what a working card can be).
pub(crate) fn plausible(c: f64) -> Option<f32> {
    #[allow(clippy::cast_possible_truncation)]
    (c.is_finite() && (-30.0..=150.0).contains(&c) && c != 0.0).then_some(c as f32)
}

#[cfg(windows)]
pub(crate) use win::Temps;

#[cfg(windows)]
mod win {
    use super::{AmdCard, plausible};
    use core::ffi::{CStr, c_char, c_void};
    use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TryRecvError};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };

    /// The worker unloads ADLX and ends after this long without a request.
    const IDLE: Duration = Duration::from_secs(30);
    /// How long a read waits for the worker's answer: longer for a new
    /// worker (loading and starting ADLX took 20 to 40 ms on the owner's PC,
    /// the first reading 23 ms more).
    const WAIT: Duration = Duration::from_millis(20);
    const WAIT_FIRST: Duration = Duration::from_millis(150);
    /// An answer older than this is no longer shown.
    const STALE: Duration = Duration::from_secs(5);
    /// A request unanswered for this long means the worker is stuck in the
    /// driver: reads stop waiting for it.
    const STUCK: Duration = Duration::from_secs(2);

    /// The header version the slots below come from (ADLX 2.0.0.125); the
    /// driver on the owner's PC (ADLX 1.5) accepts it.
    const ADLX_VERSION: u64 = (2u64 << 48) | 125;

    // Vtable slots, from the ADLX headers. IADLXSystem has no
    // Acquire/Release/QueryInterface prefix; every other interface starts
    // with Acquire (0), Release (1), QueryInterface (2).
    const SYS_GET_GPUS: usize = 1;
    const SYS_GET_PERF: usize = 9;
    const LIST_SIZE: usize = 3;
    /// The typed `IADLXGPUList::At(uint, IADLXGPU**)`; slot 7, the untyped
    /// `IADLXList::At`, answers ADLX_UNKNOWN_INTERFACE.
    const LIST_AT: usize = 11;
    const GPU_TYPE: usize = 5;
    const GPU_NAME: usize = 7;
    const PERF_CURRENT_GPU_METRICS: usize = 18;
    const METRIC_TEMP: usize = 7;
    const METRIC_HOTSPOT: usize = 8;
    const RELEASE: usize = 1;

    type Obj = *mut c_void;

    /// The slot of an ADLX object's vtable.
    ///
    /// # Safety
    /// `o` is a live ADLX object whose vtable has more than `i` entries.
    unsafe fn slot(o: Obj, i: usize) -> *const c_void {
        // SAFETY: the first field of the object is the vtable pointer.
        unsafe { *(*o.cast::<*const *const c_void>()).add(i) }
    }

    /// Calls a `fn(this, T*) -> ADLX_RESULT` slot.
    ///
    /// # Safety
    /// The slot has that signature for this object.
    unsafe fn out<T>(o: Obj, i: usize, v: *mut T) -> i32 {
        // SAFETY: as the caller promises.
        unsafe {
            let f: unsafe extern "system" fn(Obj, *mut T) -> i32 = core::mem::transmute(slot(o, i));
            f(o, v)
        }
    }

    /// # Safety
    /// `o` is null or a live ADLX object (not the system object).
    unsafe fn release(o: Obj) {
        if !o.is_null() {
            // SAFETY: Release is slot 1 of every refcounted ADLX interface.
            unsafe {
                let f: unsafe extern "system" fn(Obj) -> i32 =
                    core::mem::transmute(slot(o, RELEASE));
                f(o);
            }
        }
    }

    /// One started ADLX: the library, the cards and the metrics service.
    struct Session {
        lib: HMODULE,
        terminate: Option<unsafe extern "system" fn() -> i32>,
        list: Obj,
        perf: Obj,
        /// Each card's object with its name and type.
        cards: Vec<(Obj, String, Option<bool>)>,
    }

    impl Session {
        fn open() -> Option<Self> {
            let name: Vec<u16> = "amdadlx64.dll".encode_utf16().chain(Some(0)).collect();
            // SAFETY: the library is loaded from System32 only; it is freed
            // when the session drops, after every object from it.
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
            let mut s = Self {
                lib,
                terminate: None,
                list: core::ptr::null_mut(),
                perf: core::ptr::null_mut(),
                cards: Vec::new(),
            };
            // SAFETY: the exports and slots have the signatures of the ADLX
            // headers; each object is released once, in `drop`.
            unsafe {
                let get = |n: &CStr| GetProcAddress(lib, n.as_ptr().cast());
                let init = get(c"ADLXInitialize2")?;
                let init: unsafe extern "system" fn(u64, *mut Obj, *mut Obj) -> i32 =
                    core::mem::transmute(init);
                let (mut sys, mut mapping): (Obj, Obj) =
                    (core::ptr::null_mut(), core::ptr::null_mut());
                if init(ADLX_VERSION, &mut sys, &mut mapping) != 0 || sys.is_null() {
                    return None;
                }
                // Started: terminated when the session drops.
                s.terminate = get(c"ADLXTerminate").map(|f| core::mem::transmute(f));
                if out(sys, SYS_GET_GPUS, &mut s.list) != 0 || s.list.is_null() {
                    return None;
                }
                if out(sys, SYS_GET_PERF, &mut s.perf) != 0 || s.perf.is_null() {
                    return None;
                }
                let size: unsafe extern "system" fn(Obj) -> u32 =
                    core::mem::transmute(slot(s.list, LIST_SIZE));
                let at: unsafe extern "system" fn(Obj, u32, *mut Obj) -> i32 =
                    core::mem::transmute(slot(s.list, LIST_AT));
                for i in 0..size(s.list).min(16) {
                    let mut g: Obj = core::ptr::null_mut();
                    if at(s.list, i, &mut g) != 0 || g.is_null() {
                        continue;
                    }
                    let mut p: *const c_char = core::ptr::null();
                    let name = if out(g, GPU_NAME, &mut p) == 0 && !p.is_null() {
                        CStr::from_ptr(p).to_string_lossy().trim().to_owned()
                    } else {
                        String::new()
                    };
                    let mut ty = 0i32;
                    let integrated = (out(g, GPU_TYPE, &mut ty) == 0)
                        .then_some(match ty {
                            1 => Some(true),
                            2 => Some(false),
                            _ => None,
                        })
                        .flatten();
                    s.cards.push((g, name, integrated));
                }
            }
            Some(s)
        }

        /// Every card's temperatures now, and whether any reading answered.
        fn read(&self) -> (Vec<AmdCard>, bool) {
            let mut any = false;
            let cards = self
                .cards
                .iter()
                .map(|(g, name, integrated)| {
                    let mut card = AmdCard {
                        name: name.clone(),
                        integrated: *integrated,
                        ..AmdCard::default()
                    };
                    // SAFETY: slots per the ADLX headers; the metrics object
                    // is released once.
                    unsafe {
                        let f: unsafe extern "system" fn(Obj, Obj, *mut Obj) -> i32 =
                            core::mem::transmute(slot(self.perf, PERF_CURRENT_GPU_METRICS));
                        let mut m: Obj = core::ptr::null_mut();
                        if f(self.perf, *g, &mut m) == 0 && !m.is_null() {
                            any = true;
                            let mut v = 0f64;
                            if out(m, METRIC_TEMP, &mut v) == 0 {
                                card.temp_c = plausible(v);
                            }
                            let mut v = 0f64;
                            if out(m, METRIC_HOTSPOT, &mut v) == 0 {
                                card.hotspot_c = plausible(v);
                            }
                            release(m);
                        }
                    }
                    card
                })
                .collect();
            (cards, any)
        }
    }

    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: every object came from this session and is released
            // once; ADLX is terminated after the last of them and the
            // library freed after that, as AMD's own helper does.
            unsafe {
                for (g, _, _) in self.cards.drain(..) {
                    release(g);
                }
                release(self.perf);
                release(self.list);
                if let Some(t) = self.terminate {
                    t();
                }
                FreeLibrary(self.lib);
            }
        }
    }

    enum Reply {
        Cards(Vec<AmdCard>),
        /// ADLX is not on this PC, or does not work: never ask again.
        Absent,
    }

    struct Worker {
        ask: SyncSender<()>,
        reply: Receiver<Reply>,
        /// When the unanswered request was sent.
        asked: Option<Instant>,
        /// Whether it has answered yet.
        answered: bool,
    }

    fn spawn() -> Option<Worker> {
        let (ask_tx, ask_rx) = mpsc::sync_channel::<()>(1);
        let (reply_tx, reply_rx) = mpsc::channel::<Reply>();
        std::thread::Builder::new()
            .name("pulse-adlx".into())
            .stack_size(256 << 10)
            .spawn(move || run(&ask_rx, &reply_tx))
            .ok()?;
        Some(Worker {
            ask: ask_tx,
            reply: reply_rx,
            asked: None,
            answered: false,
        })
    }

    /// The worker: starts ADLX, answers requests, and ends (unloading ADLX)
    /// after [`IDLE`] without one or when every reading fails (a driver
    /// reset), so the next request starts afresh.
    fn run(ask: &Receiver<()>, reply: &mpsc::Sender<Reply>) {
        let Some(session) = Session::open() else {
            let _ = reply.send(Reply::Absent);
            return;
        };
        let mut fresh = true;
        loop {
            match ask.recv_timeout(IDLE) {
                Ok(()) => {
                    let (cards, any) = session.read();
                    if !any && fresh {
                        // Started, but no card answers: no use asking again.
                        let _ = reply.send(Reply::Absent);
                        return;
                    }
                    if reply.send(Reply::Cards(cards)).is_err() || !any {
                        return;
                    }
                    fresh = false;
                }
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// The reader side: what the Graphics card shows.
    #[derive(Default)]
    pub(crate) struct Temps {
        worker: Option<Worker>,
        absent: bool,
        last: Option<(Instant, Vec<AmdCard>)>,
    }

    impl Temps {
        /// The newest temperatures, asking the worker for fresh ones (and
        /// starting it when needed). Empty when ADLX is absent or has not
        /// answered for [`STALE`].
        pub(crate) fn read(&mut self) -> Vec<AmdCard> {
            if self.absent {
                return Vec::new();
            }
            if self.worker.is_none() {
                self.worker = spawn();
            }
            let mut ended = false;
            if let Some(w) = &mut self.worker {
                if w.asked.is_none() && w.ask.try_send(()).is_ok() {
                    w.asked = Some(Instant::now());
                }
                let stuck = w.asked.is_some_and(|t| t.elapsed() > STUCK);
                let wait = if stuck {
                    Duration::ZERO
                } else if w.answered {
                    WAIT
                } else {
                    WAIT_FIRST
                };
                let mut got = w.reply.recv_timeout(wait).map_err(|e| match e {
                    RecvTimeoutError::Timeout => TryRecvError::Empty,
                    RecvTimeoutError::Disconnected => TryRecvError::Disconnected,
                });
                loop {
                    match got {
                        Ok(Reply::Cards(c)) => {
                            self.last = Some((Instant::now(), c));
                            w.asked = None;
                            w.answered = true;
                        }
                        Ok(Reply::Absent) => {
                            self.absent = true;
                            ended = true;
                            break;
                        }
                        // Ended (idle or a failed reading): the next read
                        // starts a new one.
                        Err(TryRecvError::Disconnected) => {
                            ended = true;
                            break;
                        }
                        Err(TryRecvError::Empty) => break,
                    }
                    got = w.reply.try_recv();
                }
            }
            if ended {
                self.worker = None;
            }
            if self.absent {
                self.last = None;
                return Vec::new();
            }
            match &self.last {
                Some((t, c)) if t.elapsed() < STALE => c.clone(),
                _ => Vec::new(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(name: &str) -> Gpu {
        Gpu {
            name: name.into(),
            ..Gpu::default()
        }
    }

    fn amd(name: &str, t: f32) -> AmdCard {
        AmdCard {
            name: name.into(),
            temp_c: Some(t),
            ..AmdCard::default()
        }
    }

    #[test]
    fn cards_pair_by_name_and_order_and_others_have_nothing() {
        // The owner's PC: DXGI and ADLX name both cards the same way.
        let gpus = [
            gpu("AMD Radeon RX 7800 XT"),
            gpu("AMD Radeon(TM) Graphics"),
            gpu("NVIDIA GeForce RTX 4090"),
        ];
        let list = [
            amd("AMD Radeon(TM) Graphics", 42.0),
            amd("AMD  Radeon RX 7800 XT ", 44.0),
        ];
        let m = match_cards(&gpus, &list);
        assert_eq!(m[0].and_then(|a| a.temp_c), Some(44.0));
        assert_eq!(m[1].and_then(|a| a.temp_c), Some(42.0));
        assert_eq!(m[2], None, "not an AMD card");
        // Two identical cards pair in order; a third one has no partner.
        let twins = [gpu("Twin"), gpu("Other"), gpu("twin"), gpu("Twin")];
        let list = [amd("Twin", 1.0), amd("Twin", 2.0)];
        let m = match_cards(&twins, &list);
        let t: Vec<_> = m.iter().map(|a| a.and_then(|a| a.temp_c)).collect();
        assert_eq!(t, [Some(1.0), None, Some(2.0), None]);
        // A card without a name never pairs, even with a nameless ADLX card.
        assert_eq!(match_cards(&[gpu("")], &[amd("", 3.0)]), [None]);
        assert!(match_cards(&[], &list).is_empty());
    }

    #[test]
    fn only_plausible_temperatures_are_readings() {
        assert_eq!(plausible(44.0), Some(44.0));
        assert_eq!(plausible(-5.0), Some(-5.0));
        for bad in [0.0, f64::NAN, f64::INFINITY, 151.0, -40.0, 65_535.0] {
            assert_eq!(plausible(bad), None, "{bad}");
        }
    }
}
