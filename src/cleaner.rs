use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::PathBuf;

use crate::format::format_bytes;
use crate::scanner::ScanReport;

#[derive(Debug, Default)]
pub struct CleanReport {
    pub deleted_files: usize,
    pub reclaimed_bytes: u64,
    pub skipped_locked_or_denied: usize,
    pub failed_files: Vec<(PathBuf, String)>,
    pub removed_dirs: usize,
}

/// Prompts the user interactively before permanent deletion.
pub fn confirm_deletion(file_count: usize, total_bytes: u64) -> io::Result<bool> {
    print!(
        "About to permanently delete {} file(s) ({}). Continue? [y/N]: ",
        file_count,
        format_bytes(total_bytes)
    );
    io::stdout().flush()?;

    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    let answer = input.trim().to_ascii_lowercase();
    Ok(answer == "y" || answer == "yes")
}

/// Deletes scanned candidate files, gracefully skipping files locked by active applications.
pub fn execute_clean(report: &ScanReport, prune_empty_dirs: bool, verbose: bool) -> CleanReport {
    let mut result = CleanReport::default();

    for candidate in &report.candidates {
        match fs::remove_file(&candidate.path) {
            Ok(()) => {
                result.deleted_files += 1;
                result.reclaimed_bytes = result.reclaimed_bytes.saturating_add(candidate.size);
                if verbose {
                    println!(
                        "  [deleted] {} ({})",
                        candidate.path.display(),
                        format_bytes(candidate.size)
                    );
                }
            }
            Err(err) if is_locked_or_permission_error(&err) => {
                result.skipped_locked_or_denied += 1;
                if verbose {
                    println!(
                        "  [skipped: in-use/denied] {}",
                        candidate.path.display()
                    );
                }
            }
            Err(err) => {
                result
                    .failed_files
                    .push((candidate.path.clone(), err.to_string()));
            }
        }
    }

    if prune_empty_dirs {
        for dir in &report.subdirs_deepest_first {
            if fs::remove_dir(dir).is_ok() {
                result.removed_dirs += 1;
                if verbose {
                    println!("  [pruned empty dir] {}", dir.display());
                }
            }
        }
    }

    result
}

fn is_locked_or_permission_error(err: &io::Error) -> bool {
    if err.kind() == ErrorKind::PermissionDenied {
        return true;
    }

    #[cfg(windows)]
    {
        // ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33)
        if matches!(err.raw_os_error(), Some(32) | Some(33)) {
            return true;
        }
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Config, TargetMode};
    use crate::scanner::scan;
    use std::time::SystemTime;

    #[test]
    fn deletes_candidates_and_prunes_empty_dirs() {
        let unique = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("hello_progarm_clean_test_{}", unique));
        let sub = root.join("empty_after_clean");
        fs::create_dir_all(&sub).unwrap();

        let file_path = sub.join("stale.tmp");
        fs::write(&file_path, b"hello world").unwrap();

        let cfg = Config {
            mode: TargetMode::CustomPaths(vec![root.clone()]),
            extensions: vec!["tmp".into()],
            custom_extensions_supplied: true,
            min_age_hours: 0,
            delete: true,
            yes: true,
            prune_empty_dirs: true,
            verbose: false,
        };

        let scan_report = scan(&cfg, SystemTime::now()).unwrap();
        assert_eq!(scan_report.candidates.len(), 1);

        let clean_report = execute_clean(&scan_report, true, false);
        assert_eq!(clean_report.deleted_files, 1);
        assert_eq!(clean_report.reclaimed_bytes, 11);
        assert_eq!(clean_report.removed_dirs, 1);
        assert!(!file_path.exists());
        assert!(!sub.exists());
        assert!(root.exists());

        let _ = fs::remove_dir_all(&root);
    }
}
