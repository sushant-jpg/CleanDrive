# Laptop Unwanted File Cleaner (`hello_progarm`)

A zero-dependency Rust CLI utility designed to safely preview and delete unwanted temporary and junk files on Windows while developing in VS Code.

## Safety Guardrails

- **Dry-run by default**: Running without `--delete` only scans and reports reclaimable space.
- **Confirmation prompt**: Passing `--delete` asks for `y/N` confirmation unless `--yes` is explicitly supplied.
- **Protected roots**: Refuses to scan drive roots (`C:\`), OS directories (`C:\Windows`, `System32`, `Program Files`), or `%USERPROFILE%` directly (`C:\Windows\Temp` is allowed).
- **No symlink/junction traversal**: Skips symlinks and Windows reparse points (`FILE_ATTRIBUTE_REPARSE_POINT`) and `.git` directories.
- **Graceful lock handling**: Skips files currently held open by VS Code, browsers, or background services instead of failing.
- **Stale-file guard**: System temp scans default to `--min-age-hours 24` so active temporary files are left untouched.

## Usage in VS Code

Run any task via **Terminal -> Run Task...** (configured in `.vscode/tasks.json`):

- **Rust: Dry-Run Cleaner (Preview)** (`Ctrl+Shift+B`) — safe preview of system temp cleanup.
- **Rust: Run Unit Tests** — runs `cargo test`.
- **Rust: Clippy Lint** — runs `cargo clippy --all-targets -- -D warnings`.
- **Rust: Clean Unwanted Files (Interactive)** — runs `cargo run -- --delete --prune-empty-dirs`.

## CLI Examples

```powershell
# Safe dry-run preview of %TEMP% and C:\Windows\Temp (files older than 24h)
cargo run --

# Include all temp files regardless of age, showing every matched path
cargo run -- --min-age-hours 0 --verbose

# Preview unwanted extensions in a specific folder
cargo run -- --path C:\Users\sushant\Downloads --ext tmp --ext log --ext bak

# Delete matched temp files after confirmation and prune empty subfolders
cargo run -- --delete --prune-empty-dirs
```
