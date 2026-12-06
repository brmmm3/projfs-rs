//! Virtualization session lifecycle and builder.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Storage::ProjectedFileSystem::*;
use windows::core::PCWSTR;

use crate::callbacks::*;
use crate::error::{ProjFsError, Result};
use crate::helpers::{is_volume_ntfs, mark_directory_as_placeholder};
use crate::provider::ProjFsProvider;
use crate::types::{Guid, NotificationMask, OnDiskFileState, PlaceholderInfo};

/// Configuration options for a ProjFS virtualization session.
#[derive(Debug, Clone)]
pub struct SessionOptions {
    /// Unique identifier for the virtualization instance.
    pub virtualization_instance_id: Guid,
    /// Whether to enable negative path caching (cache paths that do not exist).
    pub use_negative_path_cache: bool,
    /// Number of worker threads in the ProjFS thread pool.
    pub pool_thread_count: Option<u32>,
    /// Maximum number of concurrently running worker threads.
    pub concurrent_thread_count: Option<u32>,
    /// Notification registrations for paths in the virtual hierarchy.
    pub notification_mappings: Vec<(String, NotificationMask)>,
}

impl Default for SessionOptions {
    fn default() -> Self {
        Self {
            virtualization_instance_id: Guid::new_random().unwrap_or_else(|_| Guid::zeroed()),
            use_negative_path_cache: false,
            pool_thread_count: None,
            concurrent_thread_count: None,
            notification_mappings: Vec::new(),
        }
    }
}

/// Builder for configuring and starting a [`VirtualizationSession`].
pub struct VirtualizationSessionBuilder<P> {
    root_path: PathBuf,
    provider: P,
    options: SessionOptions,
}

impl<P: ProjFsProvider> VirtualizationSessionBuilder<P> {
    /// Creates a new builder for the specified virtualization root and provider.
    pub fn new(root_path: impl Into<PathBuf>, provider: P) -> Self {
        Self {
            root_path: root_path.into(),
            provider,
            options: SessionOptions::default(),
        }
    }

    /// Sets the virtualization instance GUID.
    pub fn virtualization_instance_id(mut self, guid: Guid) -> Self {
        self.options.virtualization_instance_id = guid;
        self
    }

    /// Enables or disables the negative path cache.
    pub fn use_negative_path_cache(mut self, enabled: bool) -> Self {
        self.options.use_negative_path_cache = enabled;
        self
    }

    /// Sets the thread pool worker thread count.
    pub fn pool_thread_count(mut self, count: u32) -> Self {
        self.options.pool_thread_count = Some(count);
        self
    }

    /// Sets the maximum concurrent worker thread count.
    pub fn concurrent_thread_count(mut self, count: u32) -> Self {
        self.options.concurrent_thread_count = Some(count);
        self
    }

    /// Adds a notification registration for the given path prefix and notification mask.
    pub fn add_notification_mapping(
        mut self,
        path_prefix: impl Into<String>,
        mask: NotificationMask,
    ) -> Self {
        self.options
            .notification_mappings
            .push((path_prefix.into(), mask));
        self
    }

    /// Starts the ProjFS virtualization session.
    ///
    /// # Errors
    /// Returns an error if the root path cannot be created, is not on an NTFS volume,
    /// or fails to start virtualization.
    pub fn build(self) -> Result<VirtualizationSession<P>> {
        // Ensure directory exists
        if !self.root_path.exists() {
            std::fs::create_dir_all(&self.root_path).map_err(ProjFsError::from)?;
        }

        // Verify NTFS volume
        if let Ok(is_ntfs) = is_volume_ntfs(&self.root_path)
            && !is_ntfs
        {
            return Err(ProjFsError::NotNtfs(self.root_path.display().to_string()));
        }

        // Mark directory as placeholder if not already marked
        mark_directory_as_placeholder(&self.root_path, &self.options.virtualization_instance_id)?;

        // Setup callbacks
        let callbacks = PRJ_CALLBACKS {
            StartDirectoryEnumerationCallback: Some(start_directory_enumeration_cb::<P>),
            EndDirectoryEnumerationCallback: Some(end_directory_enumeration_cb::<P>),
            GetDirectoryEnumerationCallback: Some(get_directory_enumeration_cb::<P>),
            GetPlaceholderInfoCallback: Some(get_placeholder_info_cb::<P>),
            GetFileDataCallback: Some(get_file_data_cb::<P>),
            QueryFileNameCallback: Some(query_file_name_cb::<P>),
            NotificationCallback: Some(notification_cb::<P>),
            CancelCommandCallback: Some(cancel_command_cb::<P>),
        };

        let context = Arc::new(VirtualizationContext::new(Arc::new(self.provider)));
        let context_ptr = Arc::into_raw(context);

        // Prepare startup options
        let mut flags = PRJ_FLAG_NONE;
        if self.options.use_negative_path_cache {
            flags = PRJ_FLAG_USE_NEGATIVE_PATH_CACHE;
        }

        let mut start_opts = PRJ_STARTVIRTUALIZING_OPTIONS {
            Flags: flags,
            PoolThreadCount: self.options.pool_thread_count.unwrap_or(0),
            ConcurrentThreadCount: self.options.concurrent_thread_count.unwrap_or(0),
            NotificationMappings: std::ptr::null_mut(),
            NotificationMappingsCount: 0,
        };

        // Prepare notification mappings if specified
        let mut u16_paths: Vec<Vec<u16>> = Vec::new();
        let mut raw_mappings: Vec<PRJ_NOTIFICATION_MAPPING> = Vec::new();

        for (path_prefix, mask) in &self.options.notification_mappings {
            let mut u16_str: Vec<u16> = path_prefix.encode_utf16().collect();
            u16_str.push(0);
            u16_paths.push(u16_str);
            raw_mappings.push(PRJ_NOTIFICATION_MAPPING {
                NotificationBitMask: PRJ_NOTIFY_TYPES(mask.0),
                NotificationRoot: PCWSTR::null(),
            });
        }

        for (i, u16_str) in u16_paths.iter().enumerate() {
            raw_mappings[i].NotificationRoot = PCWSTR(u16_str.as_ptr());
        }

        if !raw_mappings.is_empty() {
            start_opts.NotificationMappings = raw_mappings.as_mut_ptr();
            start_opts.NotificationMappingsCount = raw_mappings.len() as u32;
        }

        let mut root_u16: Vec<u16> = self.root_path.as_os_str().encode_wide().collect();
        root_u16.push(0);

        let handle = unsafe {
            PrjStartVirtualizing(
                PCWSTR(root_u16.as_ptr()),
                &callbacks,
                Some(context_ptr as *const core::ffi::c_void),
                Some(&start_opts),
            )
        };

        match handle {
            Ok(h) => Ok(VirtualizationSession {
                root_path: self.root_path,
                context_ptr,
                handle: Some(h),
                options: self.options,
            }),
            Err(err) => {
                // Reconstitute Arc to prevent memory leak
                unsafe {
                    drop(Arc::from_raw(context_ptr));
                }
                Err(ProjFsError::from(err))
            }
        }
    }
}

/// Represents an active ProjFS virtualization session.
///
/// Automatically stops virtualization and frees resources on drop (RAII).
pub struct VirtualizationSession<P> {
    root_path: PathBuf,
    context_ptr: *const VirtualizationContext<P>,
    handle: Option<PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT>,
    options: SessionOptions,
}

// SAFETY: VirtualizationSession can be sent across threads.
unsafe impl<P: Send + Sync> Send for VirtualizationSession<P> {}
unsafe impl<P: Send + Sync> Sync for VirtualizationSession<P> {}

impl<P: ProjFsProvider> VirtualizationSession<P> {
    /// Creates a builder to configure and start a new virtualization session.
    pub fn builder(root_path: impl Into<PathBuf>, provider: P) -> VirtualizationSessionBuilder<P> {
        VirtualizationSessionBuilder::new(root_path, provider)
    }

    /// Returns the virtualization root path.
    #[inline]
    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    /// Returns a reference to the provider.
    #[inline]
    pub fn provider(&self) -> &P {
        unsafe { &(*self.context_ptr).provider }
    }

    /// Returns the raw Windows namespace virtualization context handle, if active.
    #[inline]
    pub fn raw_handle(&self) -> Option<PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT> {
        self.handle
    }

    /// Returns the configured session options.
    #[inline]
    pub fn options(&self) -> &SessionOptions {
        &self.options
    }

    /// Queries the on-disk state of a file or directory within the virtualization root.
    pub fn get_on_disk_file_state(&self, relative_path: &Path) -> Result<OnDiskFileState> {
        let full_path = self.root_path.join(relative_path);
        let mut path_u16: Vec<u16> = full_path.as_os_str().encode_wide().collect();
        path_u16.push(0);

        let state = unsafe { PrjGetOnDiskFileState(PCWSTR(path_u16.as_ptr())) };
        state.map(OnDiskFileState::from).map_err(ProjFsError::from)
    }

    /// Deletes a virtual file or placeholder from disk, if it has not been modified by the user.
    pub fn delete_file(&self, relative_path: &Path) -> Result<()> {
        let handle = self.handle.ok_or(ProjFsError::SessionClosed)?;

        let mut path_u16: Vec<u16> = relative_path.as_os_str().encode_wide().collect();
        path_u16.push(0);

        unsafe {
            PrjDeleteFile(
                handle,
                PCWSTR(path_u16.as_ptr()),
                Some(PRJ_UPDATE_TYPES(0)),
                None,
            )
        }
        .map_err(ProjFsError::from)
    }

    /// Updates placeholder metadata on disk for a virtual item.
    pub fn update_file_if_needed(
        &self,
        relative_path: &Path,
        info: &PlaceholderInfo,
    ) -> Result<()> {
        let handle = self.handle.ok_or(ProjFsError::SessionClosed)?;

        let mut path_u16: Vec<u16> = relative_path.as_os_str().encode_wide().collect();
        path_u16.push(0);

        let prj_info = info.to_prj_placeholder_info();

        unsafe {
            PrjUpdateFileIfNeeded(
                handle,
                PCWSTR(path_u16.as_ptr()),
                &prj_info,
                core::mem::size_of::<PRJ_PLACEHOLDER_INFO>() as u32,
                Some(PRJ_UPDATE_TYPES(0)),
                None,
            )
        }
        .map_err(ProjFsError::from)
    }

    /// Explicitly stops the virtualization session.
    pub fn stop(&mut self) -> Result<()> {
        if let Some(handle) = self.handle.take() {
            unsafe {
                PrjStopVirtualizing(handle);
            }
        }
        Ok(())
    }
}

impl<P> Drop for VirtualizationSession<P> {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            unsafe {
                PrjStopVirtualizing(handle);
            }
        }

        if !self.context_ptr.is_null() {
            unsafe {
                drop(Arc::from_raw(self.context_ptr));
            }
            self.context_ptr = std::ptr::null();
        }
    }
}

impl<P> std::fmt::Debug for VirtualizationSession<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VirtualizationSession")
            .field("root_path", &self.root_path)
            .field("is_active", &self.handle.is_some())
            .field("options", &self.options)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aligned_buffer::FileDataWriter;

    struct TestProvider;
    impl ProjFsProvider for TestProvider {
        fn get_placeholder_info(&self, _path: &Path) -> Result<PlaceholderInfo> {
            Ok(PlaceholderInfo::directory())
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
    fn test_session_builder_and_options() {
        let temp_dir = std::env::temp_dir().join(format!("projfs_sess_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);

        let guid = Guid::new_random().unwrap();
        let builder = VirtualizationSession::builder(&temp_dir, TestProvider)
            .virtualization_instance_id(guid)
            .use_negative_path_cache(true)
            .pool_thread_count(2)
            .concurrent_thread_count(2)
            .add_notification_mapping("dir1", NotificationMask::FILE_OPENED);

        assert_eq!(builder.options.virtualization_instance_id, guid);
        assert!(builder.options.use_negative_path_cache);
        assert_eq!(builder.options.pool_thread_count, Some(2));
        assert_eq!(builder.options.concurrent_thread_count, Some(2));
        assert_eq!(builder.options.notification_mappings.len(), 1);

        if let Ok(mut session) = builder.build() {
            assert_eq!(session.root_path(), &temp_dir);
            assert!(session.raw_handle().is_some());
            let provider = session.provider();
            assert!(provider.get_placeholder_info(Path::new("")).is_ok());
            let writer = unsafe {
                FileDataWriter::new(session.raw_handle().unwrap(), windows::core::GUID::zeroed())
            };
            assert!(
                provider
                    .read_file_data(Path::new(""), 0, 0, &writer)
                    .is_ok()
            );

            let _ = session.options();

            let debug_str = format!("{:?}", session);
            assert!(debug_str.contains("VirtualizationSession"));

            let state = session.get_on_disk_file_state(Path::new("dummy.txt"));
            assert!(state.is_ok());

            let info = PlaceholderInfo::file(100);
            let _ = session.update_file_if_needed(Path::new("dummy.txt"), &info);
            let _ = session.delete_file(Path::new("dummy.txt"));

            assert!(session.stop().is_ok());
            // Calling stop again should succeed cleanly
            assert!(session.stop().is_ok());

            // After stop, calls return SessionClosed
            assert!(matches!(
                session.delete_file(Path::new("x")),
                Err(ProjFsError::SessionClosed)
            ));
            assert!(matches!(
                session.update_file_if_needed(Path::new("x"), &info),
                Err(ProjFsError::SessionClosed)
            ));
        }

        // Test invalid path build failure
        let invalid_path = PathBuf::from("Z:\\non_existent_volume_dir\\test");
        let fail_builder = VirtualizationSession::builder(&invalid_path, TestProvider);
        assert!(fail_builder.build().is_err());

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
