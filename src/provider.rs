//! Provider trait defining the virtual file system interface.

use std::path::Path;

use crate::aligned_buffer::FileDataWriter;
use crate::dir_entry_buffer::DirEntryBuffer;
use crate::error::{ProjFsError, Result};
use crate::types::{DirectoryEntry, Guid, NotificationResult, NotificationType, PlaceholderInfo};

/// The primary trait that virtual file system implementations must provide.
///
/// Windows ProjFS callbacks are invoked concurrently on OS thread-pool threads,
/// so implementations must be thread-safe (`Send + Sync + 'static`).
pub trait ProjFsProvider: Send + Sync + 'static {
    /// Returns placeholder metadata (size, attributes, timestamps) for a file or directory.
    ///
    /// The `path` parameter is relative to the virtualization root. For the root itself,
    /// `path` is an empty path (`""`).
    ///
    /// # Errors
    /// If the path does not exist in the virtual file system, return [`ProjFsError::NotFound`].
    fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo>;

    /// Supplies file stream contents when a file is opened, read, or hydrated by the OS.
    ///
    /// The provider writes content using [`writer.write(...)`](FileDataWriter::write).
    ///
    /// # Arguments
    /// * `path` - Relative path of the file being read.
    /// * `byte_offset` - The byte position in the file where reading starts.
    /// * `length` - Number of bytes requested by the operating system.
    /// * `writer` - Safe writer for feeding aligned file data back to the ProjFS driver.
    fn read_file_data(
        &self,
        path: &Path,
        byte_offset: u64,
        length: usize,
        writer: &FileDataWriter<'_>,
    ) -> Result<()>;

    /// Lists entries in the specified directory.
    ///
    /// When implemented, the runtime library automatically handles Windows ProjFS collation
    /// sorting, DOS wildcard filtering (`*`, `?`), pagination, and buffer overflow recovery.
    ///
    /// # Arguments
    /// * `path` - Relative path of the directory to enumerate (empty path for the root directory).
    fn list_directory(&self, path: &Path) -> Result<Vec<DirectoryEntry>> {
        let _ = path;
        Err(ProjFsError::NotFound)
    }

    /// Invoked when a directory enumeration session begins.
    ///
    /// Advanced providers that maintain custom streaming cursors can override this method.
    /// Default implementation uses [`list_directory`](Self::list_directory).
    fn start_directory_enumeration(&self, path: &Path, enumeration_id: &Guid) -> Result<()> {
        let _ = (path, enumeration_id);
        Ok(())
    }

    /// Invoked when ProjFS requests directory entries.
    ///
    /// Returns entries that match `search_expression`. Advanced providers can override this
    /// method to stream entries directly into `buffer`. Default implementation uses
    /// [`list_directory`](Self::list_directory).
    fn get_directory_enumeration(
        &self,
        path: &Path,
        enumeration_id: &Guid,
        search_expression: Option<&str>,
        restart_scan: bool,
        buffer: &mut DirEntryBuffer,
    ) -> Result<()> {
        let _ = (
            path,
            enumeration_id,
            search_expression,
            restart_scan,
            buffer,
        );
        Err(ProjFsError::Other(
            "get_directory_enumeration not implemented".into(),
        ))
    }

    /// Invoked when a directory enumeration session completes.
    ///
    /// Can be overridden to release any state associated with `enumeration_id`.
    fn end_directory_enumeration(&self, path: &Path, enumeration_id: &Guid) {
        let _ = (path, enumeration_id);
    }

    /// Quickly checks whether a file or directory exists in the virtual namespace.
    ///
    /// The default implementation calls [`get_placeholder_info`](Self::get_placeholder_info).
    fn query_file_name(&self, path: &Path) -> bool {
        self.get_placeholder_info(path).is_ok()
    }

    /// Receives notifications for file system operations (e.g. file opened, pre-delete, pre-rename).
    ///
    /// Return [`NotificationResult::Allow`] to permit the operation, or
    /// [`NotificationResult::Deny`] to block it.
    fn on_notification(
        &self,
        path: &Path,
        is_directory: bool,
        notification: NotificationType,
    ) -> NotificationResult {
        let _ = (path, is_directory, notification);
        NotificationResult::Allow
    }

    /// Invoked when an asynchronous ProjFS command is cancelled.
    fn cancel_command(&self, command_id: i32) {
        let _ = command_id;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MinimalProvider;
    impl ProjFsProvider for MinimalProvider {
        fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo> {
            if path == Path::new("exists.txt") {
                Ok(PlaceholderInfo::file(10))
            } else {
                Err(ProjFsError::NotFound)
            }
        }
        fn read_file_data(
            &self,
            _path: &Path,
            _byte_offset: u64,
            _length: usize,
            _writer: &FileDataWriter<'_>,
        ) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn test_default_provider_methods() {
        let p = MinimalProvider;
        assert!(matches!(
            p.list_directory(Path::new("")),
            Err(ProjFsError::NotFound)
        ));

        let guid = Guid::zeroed();
        assert!(p.start_directory_enumeration(Path::new(""), &guid).is_ok());

        let mut buf = DirEntryBuffer::new(
            windows::Win32::Storage::ProjectedFileSystem::PRJ_DIR_ENTRY_BUFFER_HANDLE(
                std::ptr::null_mut(),
            ),
        );
        assert!(
            p.get_directory_enumeration(Path::new(""), &guid, None, false, &mut buf)
                .is_err()
        );

        p.end_directory_enumeration(Path::new(""), &guid);

        assert!(p.query_file_name(Path::new("exists.txt")));
        assert!(!p.query_file_name(Path::new("missing.txt")));

        assert!(p.get_placeholder_info(Path::new("exists.txt")).is_ok());
        assert!(matches!(
            p.get_placeholder_info(Path::new("missing.txt")),
            Err(ProjFsError::NotFound)
        ));

        let writer = unsafe {
            FileDataWriter::new(windows::Win32::Storage::ProjectedFileSystem::PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT::default(), windows::core::GUID::zeroed())
        };
        assert!(p.read_file_data(Path::new(""), 0, 0, &writer).is_ok());

        assert_eq!(
            p.on_notification(Path::new(""), false, NotificationType::FileOpened),
            NotificationResult::Allow
        );

        p.cancel_command(42);
    }
}
