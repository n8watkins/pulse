//! The Processor card's figures that need some arithmetic: each logical
//! processor's use between two readings, and the model's name as Windows
//! gives it, tidied. Pure, so the tests run on any machine; the Windows calls
//! that feed it are in `win.rs`.

/// One logical processor's times since boot, 100 ns units: idle, and the
/// whole (kernel plus user, where kernel time includes the idle time), as
/// `NtQuerySystemInformation(SystemProcessorPerformanceInformation)` gives them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CoreTimes {
    pub idle: u64,
    pub total: u64,
}

/// Each logical processor's use between two readings, 0 to 100, in the same
/// order. Empty when the two readings do not line up (a different count), so
/// the card leaves the bars out rather than pairing the wrong processors.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub(crate) fn core_use(before: &[CoreTimes], after: &[CoreTimes]) -> Vec<f32> {
    if before.len() != after.len() {
        return Vec::new();
    }
    before
        .iter()
        .zip(after)
        .map(|(b, a)| {
            let dt = a.total.saturating_sub(b.total);
            if dt == 0 {
                return 0.0;
            }
            let di = a.idle.saturating_sub(b.idle).min(dt);
            ((1.0 - di as f64 / dt as f64) * 100.0).clamp(0.0, 100.0) as f32
        })
        .collect()
}

/// The model's name as Windows keeps it ("AMD Ryzen 7 5800X 8-Core
/// Processor           ", "Intel(R) Core(TM) i7-10700K CPU @ 3.80GHz"),
/// without the trademark signs and the padding. `None` when nothing is left.
pub(crate) fn tidy_name(raw: &str) -> Option<String> {
    let mut s = raw.to_owned();
    for mark in ["(R)", "(r)", "(TM)", "(tm)", "(C)", "\u{ae}", "\u{2122}"] {
        s = s.replace(mark, " ");
    }
    let out = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn t(idle: u64, total: u64) -> CoreTimes {
        CoreTimes { idle, total }
    }

    #[test]
    fn use_per_processor_between_two_readings() {
        let before = [t(100, 200), t(50, 100), t(0, 0), t(10, 10)];
        // Half busy, fully busy, all idle, no time passed.
        let after = [t(150, 300), t(50, 200), t(100, 100), t(10, 10)];
        assert_eq!(core_use(&before, &after), vec![50.0, 100.0, 0.0, 0.0]);
    }

    #[test]
    fn readings_that_do_not_line_up_give_nothing() {
        assert!(core_use(&[t(0, 0)], &[t(0, 0), t(1, 1)]).is_empty());
        assert!(core_use(&[], &[]).is_empty());
    }

    #[test]
    fn a_counter_that_went_backwards_is_not_a_negative_figure() {
        // Idle grew more than the whole (a bad reading): counted as idle.
        assert_eq!(core_use(&[t(0, 0)], &[t(500, 100)]), vec![0.0]);
        // The whole went backwards: no time passed.
        assert_eq!(core_use(&[t(0, 100)], &[t(0, 50)]), vec![0.0]);
    }

    #[test]
    fn names_lose_trademark_signs_and_padding() {
        assert_eq!(
            tidy_name("Intel(R) Core(TM) i7-10700K CPU @ 3.80GHz").as_deref(),
            Some("Intel Core i7-10700K CPU @ 3.80GHz")
        );
        assert_eq!(
            tidy_name("AMD Ryzen 7 5800X 8-Core Processor             ").as_deref(),
            Some("AMD Ryzen 7 5800X 8-Core Processor")
        );
        assert_eq!(tidy_name("   "), None);
        assert_eq!(tidy_name("(R)(TM)"), None);
    }
}
