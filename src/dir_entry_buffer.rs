//! Safe wrapper around ProjFS directory enumeration buffers.

use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::Storage::ProjectedFileSystem::*;
use windows::core::PCWSTR;

use crate::error::{ProjFsError, Result};
use crate::types::DirectoryEntry;

/// A wrapper around the ProjFS directory entry buffer handle (`PRJ_DIR_ENTRY_BUFFER_HANDLE`).
///
/// Used during directory enumeration to write directory entries back to the OS.
pub struct DirEntryBuffer {
    handle: PRJ_DIR_ENTRY_BUFFER_HANDLE,
}

impl DirEntryBuffer {
    /// Creates a new `DirEntryBuffer` wrapping the given raw handle.
    pub(crate) fn new(handle: PRJ_DIR_ENTRY_BUFFER_HANDLE) -> Self {
        Self { handle }
    }

    /// Attempts to write a single directory entry into the ProjFS buffer.
    ///
    /// # Returns
    /// - `Ok(true)`: The entry was accepted and stored in the buffer.
    /// - `Ok(false)`: The buffer is full (`ERROR_INSUFFICIENT_BUFFER`). The entry was NOT added;
    ///   enumeration should pause and return, and will resume with this entry on the next call.
    /// - `Err(e)`: An unexpected error occurred.
    pub fn write_entry(&mut self, entry: &DirectoryEntry) -> Result<bool> {
        let mut name_u16: Vec<u16> = entry.name.encode_utf16().collect();
        name_u16.push(0);

        let basic_info = entry.to_prj_basic_info();

        // SAFETY: `self.handle` is valid during the execution of GetDirectoryEnumerationCallback,
        // `name_u16` is null-terminated UTF-16, and `basic_info` is a valid pointer.
        let result = unsafe {
            PrjFillDirEntryBuffer(PCWSTR(name_u16.as_ptr()), Some(&basic_info), self.handle)
        };

        match result {
            Ok(()) => Ok(true),
            Err(err) if err.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => Ok(false),
            Err(err) => Err(ProjFsError::from(err)),
        }
    }

    /// Returns the raw Windows directory entry buffer handle.
    #[inline]
    pub fn raw_handle(&self) -> PRJ_DIR_ENTRY_BUFFER_HANDLE {
        self.handle
    }
}

impl std::fmt::Debug for DirEntryBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirEntryBuffer")
            .field("handle", &self.handle.0)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dir_entry_buffer_handle_and_debug() {
        let handle = PRJ_DIR_ENTRY_BUFFER_HANDLE(std::ptr::null_mut());
        let mut buf = DirEntryBuffer::new(handle);
        assert_eq!(buf.raw_handle(), handle);

        let debug_str = format!("{:?}", buf);
        assert!(debug_str.contains("DirEntryBuffer"));

        let entry = DirectoryEntry::file("item.txt", 100);
        // Writing to null handle should return an Err
        assert!(buf.write_entry(&entry).is_err());
    }
}
