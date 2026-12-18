use std::ffi::OsStr;
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// Returns `true` if `name` is a sensitive directory name that must never be entered.
pub fn is_protected_entry_name(name: &OsStr) -> bool {
    name.to_str()
        .map(|s| s.eq_ignore_ascii_case(".git"))
        .unwrap_or(false)
}

/// Returns `true` if the metadata describes a symlink or Windows reparse point (e.g. junction).
///
/// Never traversing reparse points ensures cleanup cannot escape the intended target tree.
pub fn is_symlink_or_reparse(metadata: &Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }

    false
}

/// Normalizes a path for case-insensitive comparison on Windows and strips verbatim prefixes.
pub fn normalize_for_comparison(path: &Path) -> String {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut text = resolved.to_string_lossy().replace('/', "\\");

    if let Some(stripped) = text.strip_prefix(r"\\?\UNC\") {
        text = format!(r"\\{}", stripped);
    } else if let Some(stripped) = text.strip_prefix(r"\\?\") {
        text = stripped.to_string();
    }

    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }

    #[cfg(windows)]
    {
        text.make_ascii_lowercase();
    }

    text
}

/// Returns `true` if `path` points to a critical system, drive, or user-profile root.
///
/// Specific temp subdirectories such as `C:\Windows\Temp` remain permitted.
pub fn is_protected_root(path: &Path) -> bool {
    let normalized = normalize_for_comparison(path);
    if normalized.is_empty() {
        return true;
    }

    // Drive roots like `c:\` or `/`
    let candidate = PathBuf::from(&normalized);
    if candidate.parent().is_none() {
        return true;
    }
    #[cfg(windows)]
    if normalized.len() == 3 && normalized.ends_with(":\\") {
        return true;
    }

    let mut protected: Vec<String> = vec![
        r"c:\windows",
        r"c:\windows\system32",
        r"c:\windows\syswow64",
        r"c:\program files",
        r"c:\program files (x86)",
        r"c:\programdata",
        r"c:\users",
        "/",
        "/bin",
        "/sbin",
        "/usr",
        "/etc",
        "/var",
        "/home",
    ]
    .into_iter()
    .map(str::to_string)
    .collect();

    if let Ok(profile) = std::env::var("USERPROFILE") {
        protected.push(normalize_for_comparison(Path::new(&profile)));
    }
    if let Ok(home) = std::env::var("HOME") {
        protected.push(normalize_for_comparison(Path::new(&home)));
    }
    if let Ok(system_root) = std::env::var("SystemRoot") {
        let root_norm = normalize_for_comparison(Path::new(&system_root));
        protected.push(format!(r"{}\system32", root_norm));
        protected.push(root_norm);
    }

    protected.iter().any(|p| p == &normalized)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn protects_git_directory() {
        assert!(is_protected_entry_name(OsStr::new(".git")));
        assert!(is_protected_entry_name(OsStr::new(".GIT")));
        assert!(!is_protected_entry_name(OsStr::new("logs")));
    }

    #[test]
    fn protects_system_roots_but_allows_windows_temp() {
        assert!(is_protected_root(Path::new(r"C:\")));
        assert!(is_protected_root(Path::new(r"C:\Windows")));
        assert!(is_protected_root(Path::new(r"C:\Windows\System32")));
        assert!(is_protected_root(Path::new(r"C:\Program Files")));
        assert!(!is_protected_root(Path::new(r"C:\Windows\Temp")));
    }
}
