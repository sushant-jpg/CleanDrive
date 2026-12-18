use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::cli::{Config, TargetMode};
use crate::safety::{
    is_protected_entry_name, is_protected_root, is_symlink_or_reparse, normalize_for_comparison,
};

#[derive(Debug, Clone)]
pub struct CandidateFile {
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Debug, Default)]
pub struct ScanReport {
    pub roots_scanned: Vec<PathBuf>,
    pub roots_skipped: Vec<(PathBuf, String)>,
    pub candidates: Vec<CandidateFile>,
    pub total_bytes: u64,
    pub visited_dirs: usize,
    pub skipped_entries: usize,
    /// Non-root subdirectories ordered deepest-first for safe empty-directory pruning.
    pub subdirs_deepest_first: Vec<PathBuf>,
}

/// Returns the default OS temporary directories, deduplicated.
pub fn default_temp_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();

    let mut push_unique = |path: PathBuf| {
        let key = normalize_for_comparison(&path);
        if seen.insert(key) {
            roots.push(path);
        }
    };

    push_unique(std::env::temp_dir());

    #[cfg(windows)]
    {
        let win_temp = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Temp");
        push_unique(win_temp);
    }

    roots
}

pub fn scan(config: &Config, now: SystemTime) -> Result<ScanReport, String> {
    let (roots, filter_by_extension, strict_roots) = match &config.mode {
        TargetMode::SystemTemp => (
            default_temp_roots(),
            config.custom_extensions_supplied,
            false,
        ),
        TargetMode::CustomPaths(paths) => (paths.clone(), true, true),
    };

    let min_age = Duration::from_secs(config.min_age_hours.saturating_mul(3600));
    let mut report = ScanReport::default();

    for root in roots {
        if is_protected_root(&root) {
            return Err(format!(
                "refusing to scan protected system/user root: {}",
                root.display()
            ));
        }

        let meta = match fs::symlink_metadata(&root) {
            Ok(m) => m,
            Err(err) => {
                if strict_roots {
                    return Err(format!("cannot access '{}': {}", root.display(), err));
                }
                report
                    .roots_skipped
                    .push((root, format!("unaccessible ({})", err)));
                continue;
            }
        };

        if is_symlink_or_reparse(&meta) || !meta.is_dir() {
            let reason = if is_symlink_or_reparse(&meta) {
                "symlink/reparse point skipped for safety".to_string()
            } else {
                "not a directory".to_string()
            };
            if strict_roots {
                return Err(format!("invalid --path '{}': {}", root.display(), reason));
            }
            report.roots_skipped.push((root, reason));
            continue;
        }

        report.roots_scanned.push(root.clone());
        scan_root(
            &root,
            filter_by_extension,
            &config.extensions,
            min_age,
            now,
            &mut report,
        );
    }

    report
        .subdirs_deepest_first
        .sort_by_key(|a| std::cmp::Reverse(a.components().count()));

    Ok(report)
}

fn scan_root(
    root: &Path,
    filter_by_extension: bool,
    extensions: &[String],
    min_age: Duration,
    now: SystemTime,
    report: &mut ScanReport,
) {
    let mut stack = vec![root.to_path_buf()];

    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(_) => {
                report.skipped_entries += 1;
                continue;
            }
        };

        report.visited_dirs += 1;

        for entry_res in entries {
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    report.skipped_entries += 1;
                    continue;
                }
            };

            let name = entry.file_name();
            if is_protected_entry_name(&name) {
                report.skipped_entries += 1;
                continue;
            }

            let path = entry.path();
            let meta = match fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => {
                    report.skipped_entries += 1;
                    continue;
                }
            };

            if is_symlink_or_reparse(&meta) {
                report.skipped_entries += 1;
                continue;
            }

            if meta.is_dir() {
                report.subdirs_deepest_first.push(path.clone());
                stack.push(path);
                continue;
            }

            if !meta.is_file() {
                continue;
            }

            if filter_by_extension && !has_matching_extension(&path, extensions) {
                continue;
            }

            if !meets_min_age(&meta, min_age, now) {
                continue;
            }

            let size = meta.len();
            report.total_bytes = report.total_bytes.saturating_add(size);
            report.candidates.push(CandidateFile { path, size });
        }
    }
}

fn has_matching_extension(path: &Path, extensions: &[String]) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    extensions.iter().any(|target| ext.eq_ignore_ascii_case(target))
}

fn meets_min_age(meta: &fs::Metadata, min_age: Duration, now: SystemTime) -> bool {
    if min_age.is_zero() {
        return true;
    }

    let Ok(modified) = meta.modified() else {
        return false;
    };

    match now.duration_since(modified) {
        Ok(age) => age >= min_age,
        Err(_) => false, // Modified timestamp in the future: conservatively keep
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct TempSandbox {
        dir: PathBuf,
    }

    impl TempSandbox {
        fn new(name: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("hello_progarm_test_{}_{}", name, unique));
            fs::create_dir_all(&dir).unwrap();
            Self { dir }
        }
    }

    impl Drop for TempSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn custom_path_matches_only_unwanted_extensions_and_skips_git() {
        let sandbox = TempSandbox::new("ext_filter");
        let keep_rs = sandbox.dir.join("main.rs");
        let junk_tmp = sandbox.dir.join("cache.TMP");
        let nested = sandbox.dir.join("sub");
        let junk_log = nested.join("app.log");
        let git_dir = sandbox.dir.join(".git");
        let git_log = git_dir.join("head.log");

        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(&git_dir).unwrap();
        fs::File::create(&keep_rs).unwrap().write_all(b"fn main() {}").unwrap();
        fs::File::create(&junk_tmp).unwrap().write_all(b"12345").unwrap();
        fs::File::create(&junk_log).unwrap().write_all(b"abcdef").unwrap();
        fs::File::create(&git_log).unwrap().write_all(b"protected").unwrap();

        let cfg = Config {
            mode: TargetMode::CustomPaths(vec![sandbox.dir.clone()]),
            extensions: vec!["tmp".into(), "log".into()],
            custom_extensions_supplied: true,
            min_age_hours: 0,
            delete: false,
            yes: false,
            prune_empty_dirs: false,
            verbose: false,
        };

        let report = scan(&cfg, SystemTime::now()).unwrap();
        assert_eq!(report.candidates.len(), 2);
        assert_eq!(report.total_bytes, 11);
        assert!(report.candidates.iter().any(|c| c.path == junk_tmp));
        assert!(report.candidates.iter().any(|c| c.path == junk_log));
        assert!(!report.candidates.iter().any(|c| c.path == keep_rs));
        assert!(!report.candidates.iter().any(|c| c.path == git_log));
    }

    #[test]
    fn min_age_filters_recent_files() {
        let sandbox = TempSandbox::new("min_age");
        let fresh_tmp = sandbox.dir.join("fresh.tmp");
        fs::File::create(&fresh_tmp).unwrap().write_all(b"fresh").unwrap();

        let cfg = Config {
            mode: TargetMode::CustomPaths(vec![sandbox.dir.clone()]),
            extensions: vec!["tmp".into()],
            custom_extensions_supplied: true,
            min_age_hours: 24,
            delete: false,
            yes: false,
            prune_empty_dirs: false,
            verbose: false,
        };

        let now = SystemTime::now();
        let report_now = scan(&cfg, now).unwrap();
        assert_eq!(report_now.candidates.len(), 0);

        let future = now + Duration::from_secs(25 * 3600);
        let report_later = scan(&cfg, future).unwrap();
        assert_eq!(report_later.candidates.len(), 1);
    }

    #[test]
    fn rejects_protected_root() {
        let cfg = Config {
            mode: TargetMode::CustomPaths(vec![PathBuf::from(r"C:\Windows")]),
            extensions: vec!["tmp".into()],
            custom_extensions_supplied: false,
            min_age_hours: 0,
            delete: false,
            yes: false,
            prune_empty_dirs: false,
            verbose: false,
        };

        let err = scan(&cfg, SystemTime::now()).unwrap_err();
        assert!(err.contains("protected"));
    }
}
