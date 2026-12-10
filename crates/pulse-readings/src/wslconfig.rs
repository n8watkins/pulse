//! The limits of the WSL 2 virtual machine that a user sets in
//! `%UserProfile%\.wslconfig`: the `memory`, `processors` and `swap` keys of
//! its `[wsl2]` section.
//!
//! Reading the file needs no administrator rights and never starts WSL: it is
//! an ordinary file in the user's own profile. A key that is not set (or not
//! usable) is `None`, and the reader of [`WslLimits`] applies WSL's own
//! default for it, as Microsoft documents them ("Advanced settings
//! configuration in WSL", learn.microsoft.com/windows/wsl/wsl-config, updated
//! 2026-10-16): memory 50% of the memory on Windows, processors the number of
//! logical processors on Windows, swap 25% of the memory on Windows rounded up
//! to the nearest GB.
//!
//! The format is an INI file: `[section]` lines, `key=value` lines, comments
//! starting with `#` or `;`. Sizes are bytes unless a unit follows (`8GB`,
//! `512MB`); the units are binary (1 GB is 1,024 MB), as WSL reads them.

/// What `.wslconfig` says about the VM's limits. `None`: the key is not set,
/// or its value cannot be used (then WSL uses its default too).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WslLimits {
    /// `memory`, bytes.
    pub memory: Option<u64>,
    /// `processors`, at least 1.
    pub processors: Option<u32>,
    /// `swap`, bytes; `Some(0)` means no swap file.
    pub swap: Option<u64>,
}

/// The `.wslconfig` file as Pulse found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WslConfig {
    /// No file: every limit is WSL's default.
    Missing,
    /// The file is there but could not be read (then nothing is claimed
    /// about the limits).
    Unreadable,
    /// The file was read; the keys it sets.
    Found(WslLimits),
}

/// Parses the text of a `.wslconfig` file. Only the `[wsl2]` section counts;
/// section names and keys are matched in any case, the last of a repeated key
/// wins, and spaces around names and values are ignored.
#[must_use]
pub fn parse(text: &str) -> WslLimits {
    let mut out = WslLimits::default();
    let mut in_wsl2 = false;
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest.split(']').next().unwrap_or("").trim();
            in_wsl2 = name.eq_ignore_ascii_case("wsl2");
            continue;
        }
        if !in_wsl2 {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = strip_value(value);
        match key.trim().to_ascii_lowercase().as_str() {
            "memory" => out.memory = parse_size(value).filter(|&b| b > 0),
            "processors" => {
                out.processors = value.parse::<u32>().ok().filter(|&n| n > 0);
            }
            "swap" => out.swap = parse_size(value),
            _ => {}
        }
    }
    out
}

/// A value without a comment after it (` # ...`) and without quotes.
fn strip_value(value: &str) -> &str {
    let mut v = value.trim();
    for mark in [" #", "\t#", " ;", "\t;"] {
        if let Some(at) = v.find(mark) {
            v = v[..at].trim_end();
        }
    }
    v.trim_matches('"').trim()
}

/// A size as WSL reads it: a whole number of bytes, or a number with a unit
/// (`B`, `K`/`KB`, `M`/`MB`, `G`/`GB`, `T`/`TB`, any case, binary). `None`
/// for anything else.
#[must_use]
pub fn parse_size(text: &str) -> Option<u64> {
    let t = text.trim();
    let digits = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    if digits == 0 {
        return None;
    }
    let n: u64 = t[..digits].parse().ok()?;
    let shift = match t[digits..].trim().to_ascii_uppercase().as_str() {
        "" | "B" => 0,
        "K" | "KB" => 10,
        "M" | "MB" => 20,
        "G" | "GB" => 30,
        "T" | "TB" => 40,
        _ => return None,
    };
    n.checked_mul(1u64 << shift)
}

/// Reads `%UserProfile%\.wslconfig` (Windows only; elsewhere `Missing`).
#[must_use]
pub fn read() -> WslConfig {
    #[cfg(windows)]
    {
        let Some(home) = std::env::var_os("USERPROFILE") else {
            return WslConfig::Unreadable;
        };
        read_at(&std::path::Path::new(&home).join(".wslconfig"))
    }
    #[cfg(not(windows))]
    {
        WslConfig::Missing
    }
}

/// Reads a `.wslconfig` at `path` (a test hook points it elsewhere).
#[must_use]
pub fn read_at(path: &std::path::Path) -> WslConfig {
    match std::fs::read(path) {
        Ok(bytes) => WslConfig::Found(parse(&decode(&bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => WslConfig::Missing,
        Err(_) => WslConfig::Unreadable,
    }
}

/// The file's text: UTF-8, or UTF-16 with a byte-order mark (Notepad can save
/// either).
fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        [0xFE, 0xFF, rest @ ..] => {
            let units: Vec<u16> = rest
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// WSL's default memory limit: 50% of the memory on Windows.
#[must_use]
pub fn default_memory(total: u64) -> u64 {
    total / 2
}

/// WSL's default swap: 25% of the memory on Windows, rounded up to the
/// nearest GB.
#[must_use]
pub fn default_swap(total: u64) -> u64 {
    const GB: u64 = 1 << 30;
    (total / 4).div_ceil(GB) * GB
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;
    const MB: u64 = 1 << 20;

    #[test]
    fn sizes_with_units() {
        assert_eq!(parse_size("16GB"), Some(16 * GB));
        assert_eq!(parse_size("16gb"), Some(16 * GB));
        assert_eq!(parse_size("16G"), Some(16 * GB));
        assert_eq!(parse_size("512MB"), Some(512 * MB));
        assert_eq!(parse_size("512 MB"), Some(512 * MB));
        assert_eq!(parse_size("2TB"), Some(2048 * GB));
        assert_eq!(parse_size("64kb"), Some(64 * 1024));
        assert_eq!(parse_size("1024"), Some(1024));
        assert_eq!(parse_size("1024B"), Some(1024));
        assert_eq!(parse_size("0"), Some(0));
    }

    #[test]
    fn bad_sizes_are_none() {
        for bad in [
            "",
            "GB",
            "8.5GB",
            "-1GB",
            "8 gigs",
            "8PB",
            "lots",
            "99999999999999999999",
        ] {
            assert_eq!(parse_size(bad), None, "{bad:?}");
        }
        assert_eq!(parse_size("18446744073709551615TB"), None);
    }

    #[test]
    fn reads_the_three_keys_of_wsl2() {
        let text = "[wsl2]\nmemory=16GB\nprocessors=14\nswap=4GB\nlocalhostForwarding=true\n";
        assert_eq!(
            parse(text),
            WslLimits {
                memory: Some(16 * GB),
                processors: Some(14),
                swap: Some(4 * GB),
            }
        );
    }

    #[test]
    fn comments_spaces_and_odd_casing() {
        let text = "\u{feff}# my limits\r\n; another comment\r\n[ WSL2 ]\r\n  Memory = 8GB   # half\r\nPROCESSORS=4\r\nSwap = \"0\"\r\n";
        assert_eq!(
            parse(text),
            WslLimits {
                memory: Some(8 * GB),
                processors: Some(4),
                swap: Some(0),
            }
        );
    }

    #[test]
    fn only_the_wsl2_section_counts() {
        let text = "memory=1GB\n[experimental]\nmemory=2GB\nsparseVhd=true\n[wsl2]\nprocessors=2\n[general]\nswap=1GB\n";
        assert_eq!(
            parse(text),
            WslLimits {
                memory: None,
                processors: Some(2),
                swap: None,
            }
        );
    }

    #[test]
    fn missing_keys_and_an_empty_file_set_nothing() {
        assert_eq!(parse(""), WslLimits::default());
        assert_eq!(parse("[wsl2]\nkernel=C:\\\\k\n"), WslLimits::default());
        assert_eq!(
            parse("[wsl2]\nswap=2GB\n"),
            WslLimits {
                swap: Some(2 * GB),
                ..WslLimits::default()
            }
        );
    }

    #[test]
    fn bad_values_count_as_not_set_and_the_last_one_wins() {
        let text = "[wsl2]\nmemory=lots\nprocessors=0\nswap=-4GB\n";
        assert_eq!(parse(text), WslLimits::default());
        assert_eq!(parse("[wsl2]\nprocessors=two\n").processors, None);
        assert_eq!(parse("[wsl2]\nmemory=0\n").memory, None);
        let twice = "[wsl2]\nmemory=4GB\nmemory=6GB\nmemory\n";
        assert_eq!(parse(twice).memory, Some(6 * GB));
    }

    #[test]
    fn a_missing_file_and_utf16_text() {
        let dir = std::env::temp_dir().join(format!("pulse-wslconfig-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".wslconfig");
        assert_eq!(read_at(&path), WslConfig::Missing);
        let mut bytes = vec![0xFF, 0xFE];
        for u in "[wsl2]\r\nmemory=3GB\r\n".encode_utf16() {
            bytes.extend(u.to_le_bytes());
        }
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(
            read_at(&path),
            WslConfig::Found(WslLimits {
                memory: Some(3 * GB),
                ..WslLimits::default()
            })
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_documented_defaults() {
        // 50% of the memory, swap 25% rounded up to the nearest GB.
        assert_eq!(default_memory(32 * GB), 16 * GB);
        assert_eq!(default_swap(32 * GB), 8 * GB);
        // 31 GB usable: 7.75 GB is 8 GB of swap.
        assert_eq!(default_swap(31 * GB), 8 * GB);
        assert_eq!(default_swap(30 * GB + 500 * MB), 8 * GB);
        assert_eq!(default_swap(16 * GB), 4 * GB);
    }
}
