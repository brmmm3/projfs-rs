//! # projfs-rs
//!
//! A safe, fast, and idiomatic Rust library for the Windows Projected File System (ProjFS).
//!
//! Windows ProjFS allows user-mode applications ("providers") to project a virtual file
//! system hierarchy into a directory on an NTFS volume. Placeholders for files and directories
//! are presented to the operating system and hydrated with actual file contents on demand.
//!
//! ## System Prerequisites
//!
//! 1. **Windows Optional Feature**: The ProjFS Windows feature must be enabled on the host machine.
//!    Run the following command in an elevated (Administrator) PowerShell:
//!    ```powershell
//!    Enable-WindowsOptionalFeature -Online -FeatureName Client-ProjFS -NoRestart
//!    ```
//! 2. **NTFS File System**: The virtualization root directory must reside on a locally mounted
//!    NTFS volume (ReFS and FAT filesystems are not supported by ProjFS).
//! 3. **Thread Safety**: Callbacks from Windows arrive concurrently on OS thread-pool threads.
//!    All [`ProjFsProvider`] implementations must be `Send + Sync + 'static`.
//!
//! ## Example
//!
//! ```no_run
//! use std::path::Path;
//! use projfs_rs::{
//!     DirectoryEntry, FileDataWriter, PlaceholderInfo, ProjFsError, ProjFsProvider,
//!     VirtualizationSession,
//! };
//!
//! struct SimpleProvider;
//!
//! impl ProjFsProvider for SimpleProvider {
//!     fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo, ProjFsError> {
//!         if path.as_os_str().is_empty() {
//!             Ok(PlaceholderInfo::directory())
//!         } else if path == Path::new("hello.txt") {
//!             Ok(PlaceholderInfo::file(13))
//!         } else {
//!             Err(ProjFsError::NotFound)
//!         }
//!     }
//!
//!     fn list_directory(&self, path: &Path) -> Result<Vec<DirectoryEntry>, ProjFsError> {
//!         if path.as_os_str().is_empty() {
//!             Ok(vec![DirectoryEntry::file("hello.txt", 13)])
//!         } else {
//!             Err(ProjFsError::NotFound)
//!         }
//!     }
//!
//!     fn read_file_data(
//!         &self,
//!         path: &Path,
//!         byte_offset: u64,
//!         length: usize,
//!         writer: &FileDataWriter<'_>,
//!     ) -> Result<(), ProjFsError> {
//!         if path == Path::new("hello.txt") {
//!             let content = b"Hello, ProjFS";
//!             let start = byte_offset as usize;
//!             let end = (start + length).min(content.len());
//!             if start < content.len() {
//!                 writer.write(byte_offset, &content[start..end])?;
//!             }
//!             Ok(())
//!         } else {
//!             Err(ProjFsError::NotFound)
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), ProjFsError> {
//!     let root = std::env::temp_dir().join("projfs_demo");
//!     let session = VirtualizationSession::builder(&root, SimpleProvider).build()?;
//!
//!     // Files inside `root` are now projected and can be read by any application!
//!     // Dropping `session` automatically stops virtualization.
//!     Ok(())
//! }
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]
#![deny(missing_docs)]

pub mod aligned_buffer;
mod callbacks;
pub mod dir_entry_buffer;
pub mod error;
pub mod helpers;
pub mod provider;
pub mod session;
pub mod types;

// Re-exports
pub use aligned_buffer::{AlignedBuffer, FileDataWriter};
pub use dir_entry_buffer::DirEntryBuffer;
pub use error::{ProjFsError, Result};
pub use helpers::{
    does_name_contain_wildcards, file_name_compare, file_name_match, is_projfs_feature_enabled,
    is_volume_ntfs, mark_directory_as_placeholder,
};
pub use provider::ProjFsProvider;
pub use session::{SessionOptions, VirtualizationSession, VirtualizationSessionBuilder};
pub use types::{
    DirectoryEntry, FileAttributes, FileTimes, Guid, NotificationMask, NotificationResult,
    NotificationType, OnDiskFileState, PlaceholderInfo,
};

// Rust guideline compliant (Microsoft + rust-unofficial)
