//! Data types and domain models for ProjFS file system virtualization.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use windows::Win32::Storage::FileSystem::*;
#[cfg(windows)]
use windows::Win32::Storage::ProjectedFileSystem::*;
#[cfg(windows)]
use windows::core::GUID;

/// Difference in 100-nanosecond ticks between the Windows epoch (1601-01-01) and Unix epoch (1970-01-01).
const WINDOWS_EPOCH_TICKS: u64 = 116_444_736_000_000_000;

/// Represents file timestamps for creation, last access, last write, and metadata changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileTimes {
    /// Time when the file was created.
    pub creation_time: Option<SystemTime>,
    /// Time when the file was last accessed.
    pub last_access_time: Option<SystemTime>,
    /// Time when the file was last written / modified.
    pub last_write_time: Option<SystemTime>,
    /// Time when file metadata or attributes changed.
    pub change_time: Option<SystemTime>,
}

impl FileTimes {
    /// Creates an empty set of file times (unspecified).
    #[inline]
    pub const fn new() -> Self {
        Self {
            creation_time: None,
            last_access_time: None,
            last_write_time: None,
            change_time: None,
        }
    }

    /// Creates file times with all timestamps set to the current system time.
    pub fn now() -> Self {
        let now = SystemTime::now();
        Self::from_system_time(now)
    }

    /// Creates file times where all timestamps are set to the given `time`.
    pub const fn from_system_time(time: SystemTime) -> Self {
        Self {
            creation_time: Some(time),
            last_access_time: Some(time),
            last_write_time: Some(time),
            change_time: Some(time),
        }
    }

    /// Sets the creation time.
    pub const fn with_creation_time(mut self, time: SystemTime) -> Self {
        self.creation_time = Some(time);
        self
    }

    /// Sets the last access time.
    pub const fn with_last_access_time(mut self, time: SystemTime) -> Self {
        self.last_access_time = Some(time);
        self
    }

    /// Sets the last write time.
    pub const fn with_last_write_time(mut self, time: SystemTime) -> Self {
        self.last_write_time = Some(time);
        self
    }

    /// Sets the metadata change time.
    pub const fn with_change_time(mut self, time: SystemTime) -> Self {
        self.change_time = Some(time);
        self
    }

    /// Converts an optional `SystemTime` to a Windows 64-bit integer timestamp (100-ns intervals since 1601).
    /// Returns 0 if `None`.
    pub fn to_filetime(time: Option<SystemTime>) -> i64 {
        let Some(t) = time else {
            return 0;
        };

        match t.duration_since(UNIX_EPOCH) {
            Ok(dur) => {
                let ticks = WINDOWS_EPOCH_TICKS
                    .saturating_add(dur.as_secs().saturating_mul(10_000_000))
                    .saturating_add((dur.subsec_nanos() / 100) as u64);
                ticks as i64
            }
            Err(err) => {
                let dur = err.duration();
                let ticks_before =
                    dur.as_secs().saturating_mul(10_000_000) + (dur.subsec_nanos() / 100) as u64;
                (WINDOWS_EPOCH_TICKS.saturating_sub(ticks_before)) as i64
            }
        }
    }

    /// Converts a Windows 64-bit integer timestamp to `Option<SystemTime>`.
    pub fn from_filetime(ticks: i64) -> Option<SystemTime> {
        if ticks <= 0 {
            return None;
        }
        let ticks = ticks as u64;
        if ticks >= WINDOWS_EPOCH_TICKS {
            let diff = ticks - WINDOWS_EPOCH_TICKS;
            let secs = diff / 10_000_000;
            let nanos = (diff % 10_000_000) * 100;
            Some(UNIX_EPOCH + Duration::new(secs, nanos as u32))
        } else {
            let diff = WINDOWS_EPOCH_TICKS - ticks;
            let secs = diff / 10_000_000;
            let nanos = (diff % 10_000_000) * 100;
            UNIX_EPOCH.checked_sub(Duration::new(secs, nanos as u32))
        }
    }
}

/// Standard Windows file attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct FileAttributes(pub u32);

impl FileAttributes {
    /// The file is read-only.
    pub const READONLY: Self = Self(FILE_ATTRIBUTE_READONLY.0);
    /// The file is hidden.
    pub const HIDDEN: Self = Self(FILE_ATTRIBUTE_HIDDEN.0);
    /// The file is part of or used exclusively by an operating system.
    pub const SYSTEM: Self = Self(FILE_ATTRIBUTE_SYSTEM.0);
    /// The item is a directory.
    pub const DIRECTORY: Self = Self(FILE_ATTRIBUTE_DIRECTORY.0);
    /// The file is an archive file.
    pub const ARCHIVE: Self = Self(FILE_ATTRIBUTE_ARCHIVE.0);
    /// The file does not have other attributes set.
    pub const NORMAL: Self = Self(FILE_ATTRIBUTE_NORMAL.0);
    /// The file is being used for temporary storage.
    pub const TEMPORARY: Self = Self(FILE_ATTRIBUTE_TEMPORARY.0);
    /// The file is a sparse file.
    pub const SPARSE_FILE: Self = Self(FILE_ATTRIBUTE_SPARSE_FILE.0);
    /// The file or directory has an associated reparse point.
    pub const REPARSE_POINT: Self = Self(FILE_ATTRIBUTE_REPARSE_POINT.0);
    /// The file or directory is compressed.
    pub const COMPRESSED: Self = Self(FILE_ATTRIBUTE_COMPRESSED.0);
    /// The data of the file is not immediately available.
    pub const OFFLINE: Self = Self(FILE_ATTRIBUTE_OFFLINE.0);
    /// The file or directory is encrypted.
    pub const ENCRYPTED: Self = Self(FILE_ATTRIBUTE_ENCRYPTED.0);

    /// Creates file attributes from raw Windows `u32` value.
    #[inline]
    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    /// Returns the raw Windows `u32` value.
    #[inline]
    pub const fn raw(&self) -> u32 {
        self.0
    }

    /// Returns true if this has the `DIRECTORY` attribute set.
    #[inline]
    pub const fn is_directory(&self) -> bool {
        (self.0 & FILE_ATTRIBUTE_DIRECTORY.0) != 0
    }

    /// Returns true if this has the `READONLY` attribute set.
    #[inline]
    pub const fn is_readonly(&self) -> bool {
        (self.0 & FILE_ATTRIBUTE_READONLY.0) != 0
    }

    /// Returns true if this has the `HIDDEN` attribute set.
    #[inline]
    pub const fn is_hidden(&self) -> bool {
        (self.0 & FILE_ATTRIBUTE_HIDDEN.0) != 0
    }

    /// Returns true if this attribute set contains `other`.
    #[inline]
    pub const fn contains(&self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl std::ops::BitOr for FileAttributes {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl std::ops::BitOrAssign for FileAttributes {
    #[inline]
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl std::ops::BitAnd for FileAttributes {
    type Output = Self;
    #[inline]
    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

/// A directory entry returned when enumerating a directory in the projected namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    /// File or directory name (without leading path components, e.g. "readme.txt").
    pub name: String,
    /// Indicates whether this entry represents a directory.
    pub is_directory: bool,
    /// Size of the file in bytes. For directories, this is typically 0.
    pub file_size: u64,
    /// File attributes (e.g. read-only, hidden, normal).
    pub file_attributes: FileAttributes,
    /// Timestamp metadata.
    pub file_times: FileTimes,
}

impl DirectoryEntry {
    /// Creates a file entry with the given name and size.
    pub fn file(name: impl Into<String>, file_size: u64) -> Self {
        Self {
            name: name.into(),
            is_directory: false,
            file_size,
            file_attributes: FileAttributes::NORMAL,
            file_times: FileTimes::now(),
        }
    }

    /// Creates a directory entry with the given name.
    pub fn directory(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            is_directory: true,
            file_size: 0,
            file_attributes: FileAttributes::DIRECTORY,
            file_times: FileTimes::now(),
        }
    }

    /// Sets the file size in bytes.
    pub const fn with_file_size(mut self, size: u64) -> Self {
        self.file_size = size;
        self
    }

    /// Sets the file attributes.
    pub const fn with_attributes(mut self, attributes: FileAttributes) -> Self {
        self.file_attributes = attributes;
        self
    }

    /// Sets the timestamp metadata.
    pub const fn with_times(mut self, times: FileTimes) -> Self {
        self.file_times = times;
        self
    }

    /// Converts this entry to Windows `PRJ_FILE_BASIC_INFO`.
    #[cfg(windows)]
    pub fn to_prj_basic_info(&self) -> PRJ_FILE_BASIC_INFO {
        PRJ_FILE_BASIC_INFO {
            IsDirectory: if self.is_directory { 1 } else { 0 },
            FileSize: self.file_size as i64,
            CreationTime: FileTimes::to_filetime(self.file_times.creation_time),
            LastAccessTime: FileTimes::to_filetime(self.file_times.last_access_time),
            LastWriteTime: FileTimes::to_filetime(self.file_times.last_write_time),
            ChangeTime: FileTimes::to_filetime(self.file_times.change_time),
            FileAttributes: if self.is_directory {
                (self.file_attributes | FileAttributes::DIRECTORY).raw()
            } else {
                self.file_attributes.raw()
            },
        }
    }
}

/// Metadata describing a placeholder file or directory in the projected namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceholderInfo {
    /// Indicates whether the item is a directory.
    pub is_directory: bool,
    /// Size of the file in bytes. (0 for directories).
    pub file_size: u64,
    /// File attributes.
    pub file_attributes: FileAttributes,
    /// Timestamp metadata.
    pub file_times: FileTimes,
}

impl PlaceholderInfo {
    /// Creates placeholder info for a file of the given size.
    pub fn file(file_size: u64) -> Self {
        Self {
            is_directory: false,
            file_size,
            file_attributes: FileAttributes::NORMAL,
            file_times: FileTimes::now(),
        }
    }

    /// Creates placeholder info for a directory.
    pub fn directory() -> Self {
        Self {
            is_directory: true,
            file_size: 0,
            file_attributes: FileAttributes::DIRECTORY,
            file_times: FileTimes::now(),
        }
    }

    /// Sets the file attributes.
    pub const fn with_attributes(mut self, attributes: FileAttributes) -> Self {
        self.file_attributes = attributes;
        self
    }

    /// Sets the file times.
    pub const fn with_times(mut self, times: FileTimes) -> Self {
        self.file_times = times;
        self
    }

    /// Converts this placeholder info to Windows `PRJ_PLACEHOLDER_INFO`.
    #[cfg(windows)]
    pub fn to_prj_placeholder_info(&self) -> PRJ_PLACEHOLDER_INFO {
        PRJ_PLACEHOLDER_INFO {
            FileBasicInfo: PRJ_FILE_BASIC_INFO {
                IsDirectory: if self.is_directory { 1 } else { 0 },
                FileSize: self.file_size as i64,
                CreationTime: FileTimes::to_filetime(self.file_times.creation_time),
                LastAccessTime: FileTimes::to_filetime(self.file_times.last_access_time),
                LastWriteTime: FileTimes::to_filetime(self.file_times.last_write_time),
                ChangeTime: FileTimes::to_filetime(self.file_times.change_time),
                FileAttributes: if self.is_directory {
                    (self.file_attributes | FileAttributes::DIRECTORY).raw()
                } else {
                    self.file_attributes.raw()
                },
            },
            ..Default::default()
        }
    }
}

impl From<&DirectoryEntry> for PlaceholderInfo {
    fn from(entry: &DirectoryEntry) -> Self {
        Self {
            is_directory: entry.is_directory,
            file_size: entry.file_size,
            file_attributes: entry.file_attributes,
            file_times: entry.file_times,
        }
    }
}

/// On-disk state of a file in the ProjFS virtualization root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDiskFileState {
    /// The file does not exist on disk yet, or is entirely virtual.
    Placeholder,
    /// The file placeholder exists and its content has been written (hydrated).
    HydratedPlaceholder,
    /// The placeholder's metadata or contents have been modified locally.
    DirtyPlaceholder,
    /// The file has been converted to a full, regular NTFS file.
    Full,
    /// The file has been deleted in the virtualization layer (tombstone).
    Tombstone,
    /// An unknown state code.
    Unknown(i32),
}

#[cfg(windows)]
impl From<PRJ_FILE_STATE> for OnDiskFileState {
    fn from(state: PRJ_FILE_STATE) -> Self {
        match state {
            PRJ_FILE_STATE_PLACEHOLDER => Self::Placeholder,
            PRJ_FILE_STATE_HYDRATED_PLACEHOLDER => Self::HydratedPlaceholder,
            PRJ_FILE_STATE_DIRTY_PLACEHOLDER => Self::DirtyPlaceholder,
            PRJ_FILE_STATE_FULL => Self::Full,
            PRJ_FILE_STATE_TOMBSTONE => Self::Tombstone,
            other => Self::Unknown(other.0),
        }
    }
}

/// Types of notifications sent by ProjFS when file actions occur in the virtualization root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationType {
    /// A file handle was opened.
    FileOpened,
    /// A new file was created in the virtual namespace.
    NewFileCreated,
    /// An existing file was overwritten.
    FileOverwritten,
    /// A file is about to be deleted.
    PreDelete,
    /// A file is about to be renamed.
    PreRename,
    /// A file is about to have a hardlink created.
    PreSetHardlink,
    /// A file was successfully renamed.
    FileRenamed,
    /// A hardlink was created.
    HardlinkCreated,
    /// A file handle was closed with no modifications made.
    FileHandleClosedNoModification,
    /// A file handle was closed after file contents were modified.
    FileHandleClosedFileModified,
    /// A file handle was closed after the file was marked for deletion.
    FileHandleClosedFileDeleted,
    /// A file is about to be converted to a full NTFS file.
    FilePreConvertToFull,
    /// Unknown notification code.
    Unknown(i32),
}

#[cfg(windows)]
impl From<PRJ_NOTIFICATION> for NotificationType {
    fn from(val: PRJ_NOTIFICATION) -> Self {
        match val {
            PRJ_NOTIFICATION_FILE_OPENED => Self::FileOpened,
            PRJ_NOTIFICATION_NEW_FILE_CREATED => Self::NewFileCreated,
            PRJ_NOTIFICATION_FILE_OVERWRITTEN => Self::FileOverwritten,
            PRJ_NOTIFICATION_PRE_DELETE => Self::PreDelete,
            PRJ_NOTIFICATION_PRE_RENAME => Self::PreRename,
            PRJ_NOTIFICATION_PRE_SET_HARDLINK => Self::PreSetHardlink,
            PRJ_NOTIFICATION_FILE_RENAMED => Self::FileRenamed,
            PRJ_NOTIFICATION_HARDLINK_CREATED => Self::HardlinkCreated,
            PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_NO_MODIFICATION => {
                Self::FileHandleClosedNoModification
            }
            PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_FILE_MODIFIED => Self::FileHandleClosedFileModified,
            PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_FILE_DELETED => Self::FileHandleClosedFileDeleted,
            PRJ_NOTIFICATION_FILE_PRE_CONVERT_TO_FULL => Self::FilePreConvertToFull,
            other => Self::Unknown(other.0),
        }
    }
}

/// Bitmask specifying which notifications the provider wants to receive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NotificationMask(pub u32);

impl NotificationMask {
    /// No notifications requested.
    pub const NONE: Self = Self(PRJ_NOTIFY_NONE.0);
    /// Notify when a file is opened.
    pub const FILE_OPENED: Self = Self(PRJ_NOTIFY_FILE_OPENED.0);
    /// Notify when a new file is created.
    pub const NEW_FILE_CREATED: Self = Self(PRJ_NOTIFY_NEW_FILE_CREATED.0);
    /// Notify when an existing file is overwritten.
    pub const FILE_OVERWRITTEN: Self = Self(PRJ_NOTIFY_FILE_OVERWRITTEN.0);
    /// Notify before a file is deleted.
    pub const PRE_DELETE: Self = Self(PRJ_NOTIFY_PRE_DELETE.0);
    /// Notify before a file is renamed.
    pub const PRE_RENAME: Self = Self(PRJ_NOTIFY_PRE_RENAME.0);
    /// Notify before a hardlink is set.
    pub const PRE_SET_HARDLINK: Self = Self(PRJ_NOTIFY_PRE_SET_HARDLINK.0);
    /// Notify after a file has been renamed.
    pub const FILE_RENAMED: Self = Self(PRJ_NOTIFY_FILE_RENAMED.0);
    /// Notify after a hardlink has been created.
    pub const HARDLINK_CREATED: Self = Self(PRJ_NOTIFY_HARDLINK_CREATED.0);
    /// Notify when a file handle is closed without modification.
    pub const HANDLE_CLOSED_NO_MODIFICATION: Self =
        Self(PRJ_NOTIFY_FILE_HANDLE_CLOSED_NO_MODIFICATION.0);
    /// Notify when a file handle is closed after file data was modified.
    pub const HANDLE_CLOSED_FILE_MODIFIED: Self =
        Self(PRJ_NOTIFY_FILE_HANDLE_CLOSED_FILE_MODIFIED.0);
    /// Notify when a file handle is closed after file was deleted.
    pub const HANDLE_CLOSED_FILE_DELETED: Self = Self(PRJ_NOTIFY_FILE_HANDLE_CLOSED_FILE_DELETED.0);
    /// Notify before a file placeholder is converted to a full file.
    pub const PRE_CONVERT_TO_FULL: Self = Self(PRJ_NOTIFY_FILE_PRE_CONVERT_TO_FULL.0);
    /// Mask matching all available notifications.
    pub const ALL: Self = Self(
        Self::FILE_OPENED.0
            | Self::NEW_FILE_CREATED.0
            | Self::FILE_OVERWRITTEN.0
            | Self::PRE_DELETE.0
            | Self::PRE_RENAME.0
            | Self::PRE_SET_HARDLINK.0
            | Self::FILE_RENAMED.0
            | Self::HARDLINK_CREATED.0
            | Self::HANDLE_CLOSED_NO_MODIFICATION.0
            | Self::HANDLE_CLOSED_FILE_MODIFIED.0
            | Self::HANDLE_CLOSED_FILE_DELETED.0
            | Self::PRE_CONVERT_TO_FULL.0,
    );

    /// Combines two notification masks.
    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Checks if this mask contains the given notification bit.
    #[inline]
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

impl std::ops::BitOr for NotificationMask {
    type Output = Self;
    #[inline]
    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

/// Provider response to a pre-operation notification (e.g. `PreDelete` or `PreRename`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationResult {
    /// Allow the operation to proceed.
    Allow,
    /// Deny the operation with the specified Windows error code (e.g. access denied).
    Deny(windows::Win32::Foundation::WIN32_ERROR),
}

/// A wrapper around a Windows GUID (Globally Unique Identifier).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Guid(pub GUID);

impl Guid {
    /// Creates a new random GUID (UUID v4).
    pub fn new_random() -> crate::Result<Self> {
        GUID::new().map(Self).map_err(Into::into)
    }

    /// Returns a zeroed GUID.
    pub const fn zeroed() -> Self {
        Self(GUID::zeroed())
    }

    /// Returns the raw Windows `GUID`.
    pub const fn raw(&self) -> GUID {
        self.0
    }
}

impl fmt::Debug for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
            self.0.data1,
            self.0.data2,
            self.0.data3,
            self.0.data4[0],
            self.0.data4[1],
            self.0.data4[2],
            self.0.data4[3],
            self.0.data4[4],
            self.0.data4[5],
            self.0.data4[6],
            self.0.data4[7]
        )
    }
}

impl From<GUID> for Guid {
    fn from(guid: GUID) -> Self {
        Self(guid)
    }
}

impl From<Guid> for GUID {
    fn from(guid: Guid) -> Self {
        guid.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_file_times_builders_and_edge_cases() {
        let empty = FileTimes::new();
        assert!(empty.creation_time.is_none());
        assert!(empty.last_access_time.is_none());
        assert!(empty.last_write_time.is_none());
        assert!(empty.change_time.is_none());

        let t1 = UNIX_EPOCH + Duration::from_secs(10);
        let t2 = UNIX_EPOCH + Duration::from_secs(20);
        let t3 = UNIX_EPOCH + Duration::from_secs(30);
        let t4 = UNIX_EPOCH + Duration::from_secs(40);

        let times = FileTimes::new()
            .with_creation_time(t1)
            .with_last_access_time(t2)
            .with_last_write_time(t3)
            .with_change_time(t4);

        assert_eq!(times.creation_time, Some(t1));
        assert_eq!(times.last_access_time, Some(t2));
        assert_eq!(times.last_write_time, Some(t3));
        assert_eq!(times.change_time, Some(t4));

        // Time before Unix epoch (e.g. 1969)
        let before_unix = UNIX_EPOCH - Duration::from_secs(100);
        let ticks_before = FileTimes::to_filetime(Some(before_unix));
        assert!(ticks_before > 0);
        assert!(ticks_before < WINDOWS_EPOCH_TICKS as i64);

        let recovered = FileTimes::from_filetime(ticks_before).unwrap();
        let diff = before_unix
            .duration_since(recovered)
            .unwrap_or_else(|_| recovered.duration_since(before_unix).unwrap());
        assert!(diff < Duration::from_micros(1));

        // Ticks between 1601 and 1970
        let ticks_mid = (WINDOWS_EPOCH_TICKS / 2) as i64;
        let mid_time = FileTimes::from_filetime(ticks_mid);
        assert!(mid_time.is_some());
    }

    #[test]
    fn test_file_attributes_ops() {
        let raw = FileAttributes::from_raw(FILE_ATTRIBUTE_ARCHIVE.0);
        assert_eq!(raw.raw(), FILE_ATTRIBUTE_ARCHIVE.0);

        let mut a = FileAttributes::READONLY;
        a |= FileAttributes::HIDDEN;
        assert!(a.is_readonly());
        assert!(a.is_hidden());

        let and_res = a & FileAttributes::READONLY;
        assert!(and_res.is_readonly());
        assert!(!and_res.is_hidden());

        assert!(a.contains(FileAttributes::READONLY));
        assert!(a.contains(FileAttributes::HIDDEN));
        assert!(!a.contains(FileAttributes::SYSTEM));
    }

    #[test]
    fn test_entry_and_placeholder_builders() {
        let entry = DirectoryEntry::file("foo.txt", 100)
            .with_file_size(200)
            .with_times(FileTimes::now());
        assert_eq!(entry.file_size, 200);

        let placeholder = PlaceholderInfo::file(100)
            .with_attributes(FileAttributes::READONLY)
            .with_times(FileTimes::now());
        assert_eq!(placeholder.file_attributes, FileAttributes::READONLY);

        let dir_placeholder = PlaceholderInfo::directory();
        assert!(dir_placeholder.is_directory);
    }

    #[test]
    fn test_on_disk_file_state() {
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE_PLACEHOLDER),
            OnDiskFileState::Placeholder
        );
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE_HYDRATED_PLACEHOLDER),
            OnDiskFileState::HydratedPlaceholder
        );
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE_DIRTY_PLACEHOLDER),
            OnDiskFileState::DirtyPlaceholder
        );
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE_FULL),
            OnDiskFileState::Full
        );
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE_TOMBSTONE),
            OnDiskFileState::Tombstone
        );
        assert_eq!(
            OnDiskFileState::from(PRJ_FILE_STATE(999)),
            OnDiskFileState::Unknown(999)
        );
    }

    #[test]
    fn test_notification_types() {
        let cases = vec![
            (PRJ_NOTIFICATION_FILE_OPENED, NotificationType::FileOpened),
            (
                PRJ_NOTIFICATION_NEW_FILE_CREATED,
                NotificationType::NewFileCreated,
            ),
            (
                PRJ_NOTIFICATION_FILE_OVERWRITTEN,
                NotificationType::FileOverwritten,
            ),
            (PRJ_NOTIFICATION_PRE_DELETE, NotificationType::PreDelete),
            (PRJ_NOTIFICATION_PRE_RENAME, NotificationType::PreRename),
            (
                PRJ_NOTIFICATION_PRE_SET_HARDLINK,
                NotificationType::PreSetHardlink,
            ),
            (PRJ_NOTIFICATION_FILE_RENAMED, NotificationType::FileRenamed),
            (
                PRJ_NOTIFICATION_HARDLINK_CREATED,
                NotificationType::HardlinkCreated,
            ),
            (
                PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_NO_MODIFICATION,
                NotificationType::FileHandleClosedNoModification,
            ),
            (
                PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_FILE_MODIFIED,
                NotificationType::FileHandleClosedFileModified,
            ),
            (
                PRJ_NOTIFICATION_FILE_HANDLE_CLOSED_FILE_DELETED,
                NotificationType::FileHandleClosedFileDeleted,
            ),
            (
                PRJ_NOTIFICATION_FILE_PRE_CONVERT_TO_FULL,
                NotificationType::FilePreConvertToFull,
            ),
            (PRJ_NOTIFICATION(1234), NotificationType::Unknown(1234)),
        ];

        for (raw, expected) in cases {
            assert_eq!(NotificationType::from(raw), expected);
        }

        let allow = NotificationResult::Allow;
        let deny = NotificationResult::Deny(windows::Win32::Foundation::ERROR_ACCESS_DENIED);
        assert_ne!(allow, deny);
    }

    #[test]
    fn test_guid_conversions_and_debug() {
        let raw_guid = GUID::new().unwrap();
        let guid: Guid = raw_guid.into();
        let back_to_raw: GUID = guid.into();
        assert_eq!(raw_guid, back_to_raw);
        assert_eq!(guid.raw(), raw_guid);

        let debug_str = format!("{:?}", guid);
        assert!(!debug_str.is_empty());
    }

    #[test]
    fn test_notification_mask_ops() {
        let m1 = NotificationMask::FILE_OPENED;
        let m2 = NotificationMask::PRE_DELETE;
        let union = m1.union(m2);
        let bitor = m1 | m2;
        assert_eq!(union, bitor);
        assert!(union.contains(m1));
        assert!(union.contains(m2));
        assert!(!union.contains(NotificationMask::NEW_FILE_CREATED));
    }
}
