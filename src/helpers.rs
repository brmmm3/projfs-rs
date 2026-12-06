//! Helper functions and platform utilities for Windows ProjFS.

use std::cmp::Ordering;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_REPARSE_POINT_ENCOUNTERED};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::Storage::ProjectedFileSystem::*;
use windows::core::{HSTRING, PCWSTR};

use crate::error::{ProjFsError, Result};
use crate::types::Guid;

/// Marks the specified directory as a ProjFS virtualization root placeholder.
///
/// If the directory is already marked as a virtualization root, this function succeeds without error.
///
/// # Arguments
/// * `root_path` - Path to the directory on an NTFS volume.
/// * `virtualization_instance_id` - Unique GUID identifying this virtualization provider instance.
pub fn mark_directory_as_placeholder(
    root_path: &Path,
    virtualization_instance_id: &Guid,
) -> Result<()> {
    let mut path_u16: Vec<u16> = root_path.as_os_str().encode_wide().collect();
    path_u16.push(0);

    let guid = virtualization_instance_id.raw();

    // SAFETY: path_u16 is a valid null-terminated UTF-16 string and guid is a valid reference.
    let result = unsafe {
        PrjMarkDirectoryAsPlaceholder(PCWSTR(path_u16.as_ptr()), PCWSTR::null(), None, &guid)
    };

    match result {
        Ok(()) => Ok(()),
        Err(err) => {
            let code = err.code();
            // If it's already marked as a placeholder or reparse point, it's ready for virtualization.
            if code == ERROR_REPARSE_POINT_ENCOUNTERED.to_hresult()
                || code == ERROR_ALREADY_EXISTS.to_hresult()
            {
                Ok(())
            } else {
                Err(ProjFsError::from(err))
            }
        }
    }
}

/// Checks whether the volume hosting the given path is formatted with NTFS.
///
/// ProjFS requires the underlying volume to be NTFS (ReFS or FAT are not supported).
pub fn is_volume_ntfs(path: &Path) -> Result<bool> {
    let root_path = get_volume_path(path)?;
    let mut root_u16: Vec<u16> = root_path.as_os_str().encode_wide().collect();
    root_u16.push(0);

    let mut fs_name_buf = [0u16; 64];

    // SAFETY: Buffers and strings are properly sized and null-terminated.
    let success = unsafe {
        GetVolumeInformationW(
            PCWSTR(root_u16.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut fs_name_buf),
        )
    };

    if let Err(err) = success {
        return Err(ProjFsError::from(err));
    }

    let len = fs_name_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(fs_name_buf.len());
    let fs_name = String::from_utf16_lossy(&fs_name_buf[..len]);

    Ok(fs_name.eq_ignore_ascii_case("NTFS"))
}

/// Checks if the Windows Projected File System optional feature (`Client-ProjFS`) is available on this machine.
pub fn is_projfs_feature_enabled() -> bool {
    let dll_path = Path::new("C:\\Windows\\System32\\ProjectedFSLib.dll");
    let driver_path = Path::new("C:\\Windows\\System32\\drivers\\PrjFlt.sys");
    dll_path.exists() && driver_path.exists()
}

/// Compares two file names according to Windows ProjFS collating rules.
///
/// ProjFS requires directory entries to be sorted using this collation order.
pub fn file_name_compare(name1: &str, name2: &str) -> Ordering {
    let n1 = HSTRING::from(name1);
    let n2 = HSTRING::from(name2);

    // SAFETY: n1 and n2 are valid null-terminated HSTRINGs.
    let res = unsafe { PrjFileNameCompare(PCWSTR(n1.as_ptr()), PCWSTR(n2.as_ptr())) };

    if res < 0 {
        Ordering::Less
    } else if res > 0 {
        Ordering::Greater
    } else {
        Ordering::Equal
    }
}

/// Determines whether a file name matches a search expression that may contain wildcards (`*`, `?`).
pub fn file_name_match(file_name: &str, search_expression: &str) -> bool {
    if search_expression == "*" || search_expression.is_empty() {
        return true;
    }

    let name = HSTRING::from(file_name);
    let expr = HSTRING::from(search_expression);

    // SAFETY: name and expr are valid null-terminated HSTRINGs.
    let is_match = unsafe { PrjFileNameMatch(PCWSTR(name.as_ptr()), PCWSTR(expr.as_ptr())) };
    is_match != 0
}

/// Determines whether a search expression contains DOS wildcards (`*`, `?`).
pub fn does_name_contain_wildcards(name: &str) -> bool {
    let s = HSTRING::from(name);
    // SAFETY: s is a valid null-terminated HSTRING.
    let has_wildcards = unsafe { PrjDoesNameContainWildCards(PCWSTR(s.as_ptr())) };
    has_wildcards != 0
}

/// Internal helper to extract the volume root from a path (e.g. `C:\`).
fn get_volume_path(path: &Path) -> Result<PathBuf> {
    let full_path = path
        .canonicalize()
        .or_else(|_| std::env::current_dir().map(|cwd| cwd.join(path)))
        .map_err(ProjFsError::from)?;

    let components: Vec<_> = full_path.components().collect();
    if let Some(std::path::Component::Prefix(prefix)) = components.first() {
        let mut root = PathBuf::from(prefix.as_os_str());
        root.push("\\");
        Ok(root)
    } else {
        Ok(PathBuf::from("C:\\"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mark_directory_as_placeholder_twice() {
        let temp_dir =
            std::env::temp_dir().join(format!("projfs_mark_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let guid = Guid::new_random().unwrap();
        // First mark
        let res1 = mark_directory_as_placeholder(&temp_dir, &guid);
        assert!(res1.is_ok());

        // Second mark on already-placeholder directory should also succeed
        let res2 = mark_directory_as_placeholder(&temp_dir, &guid);
        assert!(res2.is_ok());

        // Mark on non-existent path should return Err
        let fail_res =
            mark_directory_as_placeholder(Path::new("Z:\\non_existent_dir_999999"), &guid);
        assert!(fail_res.is_err());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_get_volume_path() {
        let p1 = Path::new(".");
        let v1 = get_volume_path(p1);
        assert!(v1.is_ok());

        let p2 = Path::new("C:\\Windows\\System32");
        let v2 = get_volume_path(p2);
        assert!(v2.is_ok());

        // Test is_volume_ntfs with invalid path
        let ntfs_err = is_volume_ntfs(Path::new("Z:\\non_existent_drive_xyz\\abc"));
        assert!(ntfs_err.is_err());
    }
}
