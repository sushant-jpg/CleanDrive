mod cleaner;
mod cli;
mod format;
mod safety;
mod scanner;

use std::process::ExitCode;
use std::time::SystemTime;

use cli::{Config, ParseOutcome, TargetMode, help_text, parse_args};
use format::format_bytes;
use scanner::ScanReport;

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {}", err);
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let outcome = parse_args(std::env::args().skip(1))?;
    let config = match outcome {
        ParseOutcome::Help => {
            print!("{}", help_text());
            return Ok(ExitCode::SUCCESS);
        }
        ParseOutcome::Version => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            return Ok(ExitCode::SUCCESS);
        }
        ParseOutcome::Run(cfg) => cfg,
    };

    print_header(&config);

    let report = scanner::scan(&config, SystemTime::now())?;
    print_scan_summary(&report, &config);

    if report.candidates.is_empty() {
        println!("No unwanted files matched. Laptop is already clean.");
        return Ok(ExitCode::SUCCESS);
    }

    if !config.delete {
        println!();
        println!("DRY-RUN ONLY: No files were deleted.");
        println!("To permanently delete these files, re-run with `--delete`.");
        return Ok(ExitCode::SUCCESS);
    }

    if !config.yes {
        let confirmed = cleaner::confirm_deletion(report.candidates.len(), report.total_bytes)
            .map_err(|e| format!("failed to read confirmation: {}", e))?;
        if !confirmed {
            println!("Aborted. No files were deleted.");
            return Ok(ExitCode::SUCCESS);
        }
    }

    let clean_report = cleaner::execute_clean(&report, config.prune_empty_dirs, config.verbose);
    println!();
    println!("Cleanup Summary:");
    println!(
        "  Deleted files:          {}",
        clean_report.deleted_files
    );
    println!(
        "  Space reclaimed:        {}",
        format_bytes(clean_report.reclaimed_bytes)
    );
    println!(
        "  Skipped (in-use/locked): {}",
        clean_report.skipped_locked_or_denied
    );
    if config.prune_empty_dirs {
        println!("  Pruned empty dirs:      {}", clean_report.removed_dirs);
    }

    if !clean_report.failed_files.is_empty() {
        eprintln!(
            "  Failed deletions:       {}",
            clean_report.failed_files.len()
        );
        for (path, err) in clean_report.failed_files.iter().take(10) {
            eprintln!("    - {}: {}", path.display(), err);
        }
        return Ok(ExitCode::FAILURE);
    }

    Ok(ExitCode::SUCCESS)
}

fn print_header(config: &Config) {
    let mode_label = if config.delete { "DELETE" } else { "DRY-RUN" };
    println!("=== Laptop Unwanted File Cleaner [{}] ===", mode_label);
    match &config.mode {
        TargetMode::SystemTemp => {
            println!("Target: System & user temp directories");
            if config.custom_extensions_supplied {
                println!("Extensions: {}", config.extensions.join(", "));
            }
        }
        TargetMode::CustomPaths(paths) => {
            println!("Target paths: {}", paths.len());
            println!("Extensions: {}", config.extensions.join(", "));
        }
    }
    println!("Minimum file age: {} hour(s)", config.min_age_hours);
    println!();
}

fn print_scan_summary(report: &ScanReport, config: &Config) {
    for root in &report.roots_scanned {
        println!("Scanned: {}", root.display());
    }
    for (root, reason) in &report.roots_skipped {
        println!("Skipped root: {} ({})", root.display(), reason);
    }

    println!();
    println!("Scan Summary:");
    println!("  Directories visited:    {}", report.visited_dirs);
    println!("  Matched files:          {}", report.candidates.len());
    println!(
        "  Reclaimable space:      {}",
        format_bytes(report.total_bytes)
    );
    if report.skipped_entries > 0 {
        println!("  Skipped entries:        {}", report.skipped_entries);
    }

    if !report.candidates.is_empty() {
        println!();
        if config.verbose {
            println!("Matched files:");
            for c in &report.candidates {
                println!("  {} ({})", c.path.display(), format_bytes(c.size));
            }
        } else {
            let mut largest: Vec<_> = report.candidates.iter().collect();
            largest.sort_by_key(|a| std::cmp::Reverse(a.size));
            let preview_count = largest.len().min(10);
            println!("Top {} largest matched file(s) (use --verbose for full list):", preview_count);
            for c in largest.into_iter().take(preview_count) {
                println!("  {} ({})", c.path.display(), format_bytes(c.size));
            }
        }
    }
}
