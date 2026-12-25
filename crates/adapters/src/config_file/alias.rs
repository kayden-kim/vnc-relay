//! Whether two paths name the same file, however they are spelled.

use std::path::{Path, PathBuf};

/// Existing files are compared by file identity, which also sees symbolic and
/// hard links. Paths with no file yet are compared by their resolved spelling.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    match (identity(a), identity(b)) {
        (Some(a), Some(b)) => a == b,
        (None, None) => {
            let (a, b) = (resolved(a), resolved(b));
            if cfg!(windows) {
                a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
            } else {
                a == b
            }
        }
        _ => false,
    }
}

/// The path with its directory resolved. The path itself when that fails.
fn resolved(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    match (absolute.parent(), absolute.file_name()) {
        (Some(parent), Some(name)) => match std::fs::canonicalize(parent) {
            Ok(parent) => parent.join(name),
            Err(_) => absolute,
        },
        _ => absolute,
    }
}

/// Device and file number. `None` when there is no file to ask.
#[cfg(unix)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

/// Volume serial number and file index. `None` when there is no file to ask.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "std has no stable file index; GetFileInformationByHandle reads it"
)]
fn identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    // No access right is needed to query the identity.
    let file = std::fs::OpenOptions::new().access_mode(0).open(path).ok()?;
    // SAFETY: the structure holds only integers, for which zero is valid.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open while `file` lives and `info` is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    Some((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &Path) -> Option<(u64, u64)> {
    None
}
