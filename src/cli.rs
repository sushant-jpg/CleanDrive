use std::path::PathBuf;

pub const DEFAULT_EXTENSIONS: &[&str] = &["tmp", "log", "bak", "old", "dmp"];
pub const DEFAULT_TEMP_MIN_AGE_HOURS: u64 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetMode {
    /// Scan OS user and system temp directories (`%TEMP%`, `C:\Windows\Temp`).
    SystemTemp,
    /// Scan one or more user-specified directories for unwanted extensions.
    CustomPaths(Vec<PathBuf>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub mode: TargetMode,
    pub extensions: Vec<String>,
    pub custom_extensions_supplied: bool,
    pub min_age_hours: u64,
    pub delete: bool,
    pub yes: bool,
    pub prune_empty_dirs: bool,
    pub verbose: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseOutcome {
    Run(Config),
    Help,
    Version,
}

pub fn help_text() -> &'static str {
    "\
laptop-cleaner — Safe Rust utility to preview and remove unwanted laptop files

USAGE:
    cargo run -- [OPTIONS]

DEFAULT BEHAVIOR:
    Runs in SAFE DRY-RUN mode (nothing is deleted) against system temp folders
    (%TEMP% and C:\\Windows\\Temp) for files older than 24 hours.

OPTIONS:
        --delete                 Actually delete matched files (prompts for confirmation)
    -y, --yes                    Skip interactive confirmation when --delete is set
        --path <DIR>             Scan a custom directory for unwanted extensions (repeatable)
        --ext <EXT>              Target file extension, e.g. --ext tmp (repeatable)
                                 Defaults: tmp, log, bak, old, dmp
        --min-age-hours <HOURS>  Minimum file age in hours (default: 24 for temp, 0 for --path)
        --prune-empty-dirs       Remove empty subdirectories left inside scanned roots
    -v, --verbose                Print every matched file path
    -h, --help                   Show this help message
    -V, --version                Show version information

EXAMPLES:
    cargo run --
    cargo run -- --min-age-hours 0 --verbose
    cargo run -- --path C:\\Users\\sushant\\Downloads --ext tmp --ext log
    cargo run -- --delete
    cargo run -- --delete --yes --prune-empty-dirs
"
}

pub fn parse_args<I, S>(args: I) -> Result<ParseOutcome, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut extensions: Vec<String> = Vec::new();
    let mut min_age_hours: Option<u64> = None;
    let mut delete = false;
    let mut yes = false;
    let mut prune_empty_dirs = false;
    let mut verbose = false;

    let mut iter = args.into_iter().map(Into::into);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(ParseOutcome::Help),
            "-V" | "--version" => return Ok(ParseOutcome::Version),
            "--delete" => delete = true,
            "-y" | "--yes" => yes = true,
            "--prune-empty-dirs" => prune_empty_dirs = true,
            "-v" | "--verbose" => verbose = true,
            "--path" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--path requires a directory argument".to_string())?;
                paths.push(PathBuf::from(value));
            }
            "--ext" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--ext requires an extension argument".to_string())?;
                let normalized = value.trim().trim_start_matches('.').to_ascii_lowercase();
                if normalized.is_empty() {
                    return Err("--ext cannot be empty".to_string());
                }
                if !extensions.contains(&normalized) {
                    extensions.push(normalized);
                }
            }
            "--min-age-hours" => {
                let value = iter
                    .next()
                    .ok_or_else(|| "--min-age-hours requires a non-negative integer".to_string())?;
                let hours = value.parse::<u64>().map_err(|_| {
                    format!(
                        "invalid value '{}' for --min-age-hours: expected non-negative integer",
                        value
                    )
                })?;
                min_age_hours = Some(hours);
            }
            other => {
                return Err(format!(
                    "unknown argument '{}'. Run with --help for usage.",
                    other
                ));
            }
        }
    }

    let mode = if paths.is_empty() {
        TargetMode::SystemTemp
    } else {
        TargetMode::CustomPaths(paths)
    };

    let custom_extensions_supplied = !extensions.is_empty();
    let final_extensions = if custom_extensions_supplied {
        extensions
    } else {
        DEFAULT_EXTENSIONS.iter().map(|s| (*s).to_string()).collect()
    };

    let final_min_age = min_age_hours.unwrap_or(match mode {
        TargetMode::SystemTemp => DEFAULT_TEMP_MIN_AGE_HOURS,
        TargetMode::CustomPaths(_) => 0,
    });

    Ok(ParseOutcome::Run(Config {
        mode,
        extensions: final_extensions,
        custom_extensions_supplied,
        min_age_hours: final_min_age,
        delete,
        yes,
        prune_empty_dirs,
        verbose,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_dry_run_system_temp() {
        let outcome = parse_args(Vec::<String>::new()).unwrap();
        match outcome {
            ParseOutcome::Run(cfg) => {
                assert_eq!(cfg.mode, TargetMode::SystemTemp);
                assert!(!cfg.delete);
                assert!(!cfg.yes);
                assert_eq!(cfg.min_age_hours, 24);
                assert!(!cfg.custom_extensions_supplied);
                assert!(cfg.extensions.contains(&"tmp".to_string()));
            }
            _ => panic!("expected Run outcome"),
        }
    }

    #[test]
    fn parses_custom_paths_and_extensions() {
        let args = [
            "--path",
            r"C:\TempTest",
            "--ext",
            ".TMP",
            "--ext",
            "log",
            "--delete",
            "--yes",
            "--min-age-hours",
            "12",
        ];
        let outcome = parse_args(args).unwrap();
        match outcome {
            ParseOutcome::Run(cfg) => {
                assert_eq!(
                    cfg.mode,
                    TargetMode::CustomPaths(vec![PathBuf::from(r"C:\TempTest")])
                );
                assert_eq!(cfg.extensions, vec!["tmp", "log"]);
                assert!(cfg.custom_extensions_supplied);
                assert!(cfg.delete);
                assert!(cfg.yes);
                assert_eq!(cfg.min_age_hours, 12);
            }
            _ => panic!("expected Run outcome"),
        }
    }

    #[test]
    fn rejects_unknown_flags() {
        let err = parse_args(["--bogus"]).unwrap_err();
        assert!(err.contains("unknown argument"));
    }
}
