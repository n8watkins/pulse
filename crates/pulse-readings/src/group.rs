//! Grouping of processes into app rows. Pure code, so it is tested everywhere.

use crate::AppRow;
use std::collections::HashMap;

/// How many rows the readers return.
pub(crate) const TOP: usize = 6;

/// Friendly names for images people would not recognise. Keys are lowercase
/// image names without `.exe`.
const FRIENDLY: &[(&str, &str)] = &[
    ("svchost", "Windows services"),
    ("msmpeng", "Microsoft Defender"),
    ("dwm", "Desktop Window Manager"),
    ("explorer", "Windows Explorer"),
    ("vmmemwsl", "WSL (Linux)"),
    // Plain `vmmem` is the memory of Hyper-V, Windows Sandbox or Docker VMs.
    ("vmmem", "Virtual machine"),
];

/// Icon sources for rows that have no real file or whose own file has no
/// useful icon. Keys are lowercase image names without `.exe`; values are
/// files under `%SystemRoot%\System32` whose icon reads well at 24 px.
pub(crate) const STAND_INS: &[(&str, &str)] = &[
    // The penguin: only the WSL 2 VM.
    ("vmmemwsl", "wsl.exe"),
    // Other virtual machines: a neutral icon, not the penguin.
    ("vmmem", "taskmgr.exe"),
    // The Windows Security shield.
    ("msmpeng", "SecurityHealthSystray.exe"),
    // The services icon, for the shared service hosts.
    ("svchost", "services.exe"),
    // The memory rows: Task Manager's icon.
    ("memory compression", "taskmgr.exe"),
    ("system", "taskmgr.exe"),
    ("registry", "taskmgr.exe"),
    ("secure system", "taskmgr.exe"),
];

/// The stand-in file name for an image name, if it has one.
pub(crate) fn stand_in_file(image: &str) -> Option<&'static str> {
    let s = stem(image);
    STAND_INS
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(s))
        .map(|(_, f)| *f)
}

fn stem(image: &str) -> &str {
    let lower_ends_exe = image.len() > 4
        && image.is_char_boundary(image.len() - 4)
        && image[image.len() - 4..].eq_ignore_ascii_case(".exe");
    if lower_ends_exe {
        &image[..image.len() - 4]
    } else {
        image
    }
}

/// The name shown for an image such as `chrome.exe`.
pub(crate) fn friendly(image: &str) -> String {
    let s = stem(image);
    FRIENDLY
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(s))
        .map_or_else(|| s.to_string(), |(_, v)| (*v).to_string())
}

/// Whether the built-in map names this image (it then wins over the file's own description).
pub(crate) fn is_builtin(image: &str) -> bool {
    let s = stem(image);
    FRIENDLY.iter().any(|(k, _)| k.eq_ignore_ascii_case(s))
}

/// Pids kept per group, to try in turn when looking for one that can be opened.
const PIDS_KEPT: usize = 8;

/// The result of grouping: the same groups ranked two ways, and the WSL VM.
pub(crate) struct Groups {
    /// Top `TOP` by memory, largest first, with the first few pids of each.
    pub by_mem: Vec<(AppRow, Vec<u32>)>,
    /// Top `TOP` by processor share, largest first.
    pub by_cpu: Vec<(AppRow, Vec<u32>)>,
    /// Memory and processor share of `vmmemWSL` (or else `vmmem`), when it exists.
    pub vm: Option<(u64, f32)>,
}

/// Groups `(image name, private bytes, pid, machine share in percent)` by
/// image name (case-insensitive) and ranks the groups by memory and by
/// processor use.
pub(crate) fn group<I>(processes: I) -> Groups
where
    I: IntoIterator<Item = (String, u64, u32, f32)>,
{
    let mut groups: HashMap<String, (AppRow, Vec<u32>)> = HashMap::new();
    for (image, bytes, pid, cpu) in processes {
        if image.is_empty() {
            continue;
        }
        let (row, pids) = groups.entry(image.to_ascii_lowercase()).or_insert_with(|| {
            let row = AppRow {
                name: friendly(&image),
                exe: image.clone(),
                processes: 0,
                mem_bytes: 0,
                out_bytes: 0,
                cpu_pct: 0.0,
                path: None,
            };
            (row, Vec::new())
        });
        row.processes += 1;
        row.mem_bytes += bytes;
        row.cpu_pct += cpu;
        if pids.len() < PIDS_KEPT {
            pids.push(pid);
        }
    }
    let vm = ["vmmemwsl", "vmmem"]
        .iter()
        .find_map(|k| groups.get(*k))
        .map(|(row, _)| (row.mem_bytes, row.cpu_pct.clamp(0.0, 100.0)));
    let mut by_mem: Vec<(AppRow, Vec<u32>)> = groups.into_values().collect();
    by_mem.sort_by(|a, b| {
        b.0.mem_bytes
            .cmp(&a.0.mem_bytes)
            .then_with(|| a.0.exe.cmp(&b.0.exe))
    });
    let mut by_cpu = by_mem.clone();
    by_cpu.sort_by(|a, b| {
        b.0.cpu_pct
            .total_cmp(&a.0.cpu_pct)
            .then_with(|| b.0.mem_bytes.cmp(&a.0.mem_bytes))
            .then_with(|| a.0.exe.cmp(&b.0.exe))
    });
    by_mem.truncate(TOP);
    by_cpu.truncate(TOP);
    for (row, _) in by_mem.iter_mut().chain(by_cpu.iter_mut()) {
        row.cpu_pct = row.cpu_pct.clamp(0.0, 100.0);
    }
    Groups { by_mem, by_cpu, vm }
}

/// Adds up `(image name, private bytes)` per image name (case-insensitive),
/// largest first, at most `limit`: the cheap scan behind
/// [`crate::Source::app_totals`]. Ties keep a stable order by name.
pub(crate) fn totals<I>(processes: I, limit: usize) -> Vec<crate::AppTotal>
where
    I: IntoIterator<Item = (String, u64)>,
{
    let mut sums: HashMap<String, crate::AppTotal> = HashMap::new();
    for (image, bytes) in processes {
        if image.is_empty() {
            continue;
        }
        sums.entry(image.to_ascii_lowercase())
            .or_insert_with(|| crate::AppTotal {
                name: friendly(&image),
                exe: image,
                mem_bytes: 0,
            })
            .mem_bytes += bytes;
    }
    let mut v: Vec<crate::AppTotal> = sums.into_values().collect();
    v.sort_by(|a, b| {
        b.mem_bytes
            .cmp(&a.mem_bytes)
            .then_with(|| a.exe.cmp(&b.exe))
    });
    v.truncate(limit);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_add_up_per_image_largest_first() {
        let t = totals(
            [
                ("chrome.exe".to_owned(), 100),
                ("Code.exe".to_owned(), 300),
                ("CHROME.EXE".to_owned(), 250),
                (String::new(), 999),
                ("vmmemWSL".to_owned(), 50),
            ],
            2,
        );
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].exe.as_str(), t[0].mem_bytes), ("chrome.exe", 350));
        assert_eq!(t[0].name, "chrome");
        assert_eq!((t[1].exe.as_str(), t[1].mem_bytes), ("Code.exe", 300));
        let all = totals([("vmmemWSL".to_owned(), 50)], 32);
        assert_eq!(all[0].name, "WSL (Linux)");
    }

    #[test]
    fn friendly_names() {
        assert_eq!(friendly("svchost.exe"), "Windows services");
        assert_eq!(friendly("MsMpEng.exe"), "Microsoft Defender");
        assert_eq!(friendly("vmmemWSL"), "WSL (Linux)");
        assert_eq!(friendly("vmmem"), "Virtual machine");
        assert_eq!(friendly("chrome.exe"), "chrome");
        assert_eq!(friendly("Registry"), "Registry");
        assert!(is_builtin("SVCHOST.EXE") && !is_builtin("chrome.exe"));
    }

    #[test]
    fn only_vmmemwsl_gets_the_penguin() {
        assert_eq!(stand_in_file("vmmemWSL"), Some("wsl.exe"));
        assert_eq!(stand_in_file("vmmem"), Some("taskmgr.exe"));
        assert_eq!(stand_in_file("Vmmem.exe"), Some("taskmgr.exe"));
        assert_eq!(stand_in_file("chrome.exe"), None);
    }

    #[test]
    fn groups_sums_and_sorts() {
        let g = group([
            ("chrome.exe".to_string(), 100, 1, 1.0),
            ("svchost.exe".to_string(), 30, 2, 0.5),
            ("Chrome.exe".to_string(), 50, 3, 2.0),
            ("svchost.exe".to_string(), 40, 4, 0.25),
            (String::new(), 9999, 5, 50.0),
        ]);
        let pids: Vec<Vec<u32>> = g.by_mem.iter().map(|r| r.1.clone()).collect();
        assert_eq!(pids, [vec![1, 3], vec![2, 4]]);
        let rows: Vec<AppRow> = g.by_mem.into_iter().map(|r| r.0).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].exe, "chrome.exe");
        assert_eq!((rows[0].processes, rows[0].mem_bytes), (2, 150));
        assert!((rows[0].cpu_pct - 3.0).abs() < 1e-6);
        assert_eq!(rows[1].name, "Windows services");
        assert_eq!((rows[1].processes, rows[1].mem_bytes), (2, 70));
        assert!((rows[1].cpu_pct - 0.75).abs() < 1e-6);
        assert!(g.vm.is_none());
    }

    #[test]
    fn cpu_ranking_differs_from_memory_ranking() {
        let g = group([
            ("big.exe".to_string(), 1000, 1, 0.1),
            ("busy.exe".to_string(), 10, 2, 40.0),
            ("mid.exe".to_string(), 500, 3, 5.0),
        ]);
        let mem: Vec<_> = g.by_mem.iter().map(|r| r.0.exe.as_str()).collect();
        let cpu: Vec<_> = g.by_cpu.iter().map(|r| r.0.exe.as_str()).collect();
        assert_eq!(mem, ["big.exe", "mid.exe", "busy.exe"]);
        assert_eq!(cpu, ["busy.exe", "mid.exe", "big.exe"]);
    }

    #[test]
    fn a_group_total_is_capped_at_100() {
        let g = group([
            ("a.exe".to_string(), 1, 1, 70.0),
            ("a.exe".to_string(), 1, 2, 70.0),
        ]);
        assert!((g.by_cpu[0].0.cpu_pct - 100.0).abs() < 1e-6);
    }

    #[test]
    fn the_wsl_vm_is_found_outside_the_top() {
        let g = group(
            (0..10u64)
                .map(|i| (format!("a{i}.exe"), 1000 + i, 0, 0.0))
                .chain([
                    ("vmmem".to_string(), 7, 8, 2.0),
                    ("vmmemWSL".to_string(), 5, 9, 1.5),
                ]),
        );
        assert_eq!(g.by_mem.len(), TOP);
        assert_eq!(g.vm, Some((5, 1.5)));
        let g = group([("vmmem".to_string(), 7, 8, 2.0)]);
        assert_eq!(g.vm, Some((7, 2.0)));
    }

    #[test]
    fn keeps_only_the_top_rows() {
        let g = group((0..20u64).map(|i| (format!("a{i}.exe"), i, 0, 0.0)));
        assert_eq!(g.by_mem.len(), TOP);
        assert_eq!(g.by_mem[0].0.mem_bytes, 19);
    }
}
