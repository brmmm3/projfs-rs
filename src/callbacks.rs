//! Native FFI callback handlers for Windows ProjFS.

use std::collections::HashMap;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::ProjectedFileSystem::*;
use windows::core::{GUID, HRESULT, PCWSTR};

use crate::aligned_buffer::FileDataWriter;
use crate::dir_entry_buffer::DirEntryBuffer;
use crate::helpers::{file_name_compare, file_name_match};
use crate::provider::ProjFsProvider;
use crate::types::{Guid, NotificationResult, NotificationType};

/// Tracks state for an ongoing directory enumeration.
#[derive(Debug)]
struct ActiveEnumeration {
    entries: Vec<crate::types::DirectoryEntry>,
    cursor: usize,
    has_written_any: bool,
}

/// Shared context passed into Windows ProjFS callbacks via `InstanceContext`.
pub struct VirtualizationContext<P> {
    pub(crate) provider: Arc<P>,
    enumerations: Mutex<HashMap<GUID, ActiveEnumeration>>,
}

impl<P: ProjFsProvider> VirtualizationContext<P> {
    pub fn new(provider: Arc<P>) -> Self {
        Self {
            provider,
            enumerations: Mutex::new(HashMap::new()),
        }
    }
}

/// Safely converts a Windows `PCWSTR` to a relative `PathBuf`.
///
/// ProjFS represents the virtualization root as an empty string `""`.
///
/// # Safety
/// If non-null, `pcwstr` must point to a valid null-terminated UTF-16 string.
unsafe fn pcwstr_to_path(pcwstr: PCWSTR) -> PathBuf {
    if pcwstr.is_null() {
        return PathBuf::new();
    }

    // Determine string length
    let mut len = 0;
    unsafe {
        while *pcwstr.0.add(len) != 0 {
            len += 1;
        }
    }

    if len == 0 {
        return PathBuf::new();
    }

    let slice = unsafe { std::slice::from_raw_parts(pcwstr.0, len) };
    let os_str = OsString::from_wide(slice);
    PathBuf::from(os_str)
}

/// Start directory enumeration callback.
pub(crate) unsafe extern "system" fn start_directory_enumeration_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
    enumeration_id: *const GUID,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() || enumeration_id.is_null() {
            return E_INVALIDARG;
        }

        let (enum_id, path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let enum_id = *enumeration_id;
            let path = pcwstr_to_path(cb_data.FilePathName);
            (enum_id, path, ctx)
        };

        // Register new enumeration session
        if let Ok(mut lock) = ctx.enumerations.lock() {
            lock.insert(
                enum_id,
                ActiveEnumeration {
                    entries: Vec::new(),
                    cursor: 0,
                    has_written_any: false,
                },
            );
        }

        match ctx
            .provider
            .start_directory_enumeration(&path, &Guid(enum_id))
        {
            Ok(()) => S_OK,
            Err(err) => err.to_hresult(),
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in start_directory_enumeration callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Get directory enumeration entries callback.
pub(crate) unsafe extern "system" fn get_directory_enumeration_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
    enumeration_id: *const GUID,
    search_expression: PCWSTR,
    dir_entry_buffer_handle: PRJ_DIR_ENTRY_BUFFER_HANDLE,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() || enumeration_id.is_null() {
            return E_INVALIDARG;
        }

        let (cb_flags, enum_id, path, pattern_buf, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let enum_id = *enumeration_id;
            let path = pcwstr_to_path(cb_data.FilePathName);
            let pattern_buf = pcwstr_to_path(search_expression);
            (cb_data.Flags, enum_id, path, pattern_buf, ctx)
        };

        let pattern = pattern_buf.to_str().unwrap_or("*");
        let restart_scan = (cb_flags.0 & PRJ_CB_DATA_FLAG_ENUM_RESTART_SCAN.0) != 0;

        let mut buffer = DirEntryBuffer::new(dir_entry_buffer_handle);

        let mut lock = match ctx.enumerations.lock() {
            Ok(guard) => guard,
            Err(_) => return E_FAIL,
        };

        let session = match lock.get_mut(&enum_id) {
            Some(s) => s,
            None => {
                // If not found, insert a new session
                lock.entry(enum_id).or_insert(ActiveEnumeration {
                    entries: Vec::new(),
                    cursor: 0,
                    has_written_any: false,
                })
            }
        };

        // Populate entries if restarting or on first call
        if restart_scan || session.entries.is_empty() {
            match ctx.provider.list_directory(&path) {
                Ok(mut list) => {
                    // Filter matching entries
                    list.retain(|entry| file_name_match(&entry.name, pattern));
                    // ProjFS specification requires entries to be sorted by Windows collation order
                    list.sort_by(|a, b| file_name_compare(&a.name, &b.name));

                    session.entries = list;
                    session.cursor = 0;
                }
                Err(err) => return err.to_hresult(),
            }
        }

        // Fill buffer with entries
        while session.cursor < session.entries.len() {
            let entry = &session.entries[session.cursor];
            match buffer.write_entry(entry) {
                Ok(true) => {
                    session.cursor += 1;
                    session.has_written_any = true;
                }
                Ok(false) => {
                    // Buffer is full. Return S_OK; ProjFS will call again to get remaining entries.
                    return S_OK;
                }
                Err(err) => return err.to_hresult(),
            }
        }

        // Check if no entries were returned at all on initial scan
        if !session.has_written_any && session.entries.is_empty() {
            ERROR_FILE_NOT_FOUND.to_hresult()
        } else {
            S_OK
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in get_directory_enumeration callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// End directory enumeration callback.
pub(crate) unsafe extern "system" fn end_directory_enumeration_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
    enumeration_id: *const GUID,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() || enumeration_id.is_null() {
            return E_INVALIDARG;
        }

        let (enum_id, path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let enum_id = *enumeration_id;
            let path = pcwstr_to_path(cb_data.FilePathName);
            (enum_id, path, ctx)
        };

        if let Ok(mut lock) = ctx.enumerations.lock() {
            lock.remove(&enum_id);
        }

        ctx.provider
            .end_directory_enumeration(&path, &Guid(enum_id));
        S_OK
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in end_directory_enumeration callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Get placeholder info callback.
pub(crate) unsafe extern "system" fn get_placeholder_info_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() {
            return E_INVALIDARG;
        }

        let (virt_context, file_path_name, path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let path = pcwstr_to_path(cb_data.FilePathName);
            (
                cb_data.NamespaceVirtualizationContext,
                cb_data.FilePathName,
                path,
                ctx,
            )
        };

        let placeholder_info = match ctx.provider.get_placeholder_info(&path) {
            Ok(info) => info,
            Err(err) => return err.to_hresult(),
        };

        let prj_info = placeholder_info.to_prj_placeholder_info();

        let write_res = unsafe {
            PrjWritePlaceholderInfo(
                virt_context,
                file_path_name,
                &prj_info,
                core::mem::size_of::<PRJ_PLACEHOLDER_INFO>() as u32,
            )
        };

        match write_res {
            Ok(()) => S_OK,
            Err(err) => err.code(),
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in get_placeholder_info callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Get file data callback.
pub(crate) unsafe extern "system" fn get_file_data_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
    byte_offset: u64,
    length: u32,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() {
            return E_INVALIDARG;
        }

        let (virt_context, stream_id, path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let path = pcwstr_to_path(cb_data.FilePathName);
            (
                cb_data.NamespaceVirtualizationContext,
                cb_data.DataStreamId,
                path,
                ctx,
            )
        };

        let writer = unsafe { FileDataWriter::new(virt_context, stream_id) };

        match ctx
            .provider
            .read_file_data(&path, byte_offset, length as usize, &writer)
        {
            Ok(()) => S_OK,
            Err(err) => err.to_hresult(),
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in get_file_data callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Query file name callback.
pub(crate) unsafe extern "system" fn query_file_name_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
) -> HRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() {
            return E_INVALIDARG;
        }

        let (path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let path = pcwstr_to_path(cb_data.FilePathName);
            (path, ctx)
        };

        if ctx.provider.query_file_name(&path) {
            S_OK
        } else {
            ERROR_FILE_NOT_FOUND.to_hresult()
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in query_file_name callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Notification callback.
pub(crate) unsafe extern "system" fn notification_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
    is_directory: u8,
    notification: PRJ_NOTIFICATION,
    destination_file_name: PCWSTR,
    _operation_parameters: *mut PRJ_NOTIFICATION_PARAMETERS,
) -> HRESULT {
    let _ = destination_file_name;
    let result = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() {
            return E_INVALIDARG;
        }

        let (path, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            let path = pcwstr_to_path(cb_data.FilePathName);
            (path, ctx)
        };

        let notif_type = NotificationType::from(notification);
        match ctx
            .provider
            .on_notification(&path, is_directory != 0, notif_type)
        {
            NotificationResult::Allow => S_OK,
            NotificationResult::Deny(win_err) => win_err.to_hresult(),
        }
    }));

    match result {
        Ok(hr) => hr,
        Err(panic) => {
            log::error!("Panic in notification callback: {:?}", panic);
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        }
    }
}

/// Cancel command callback.
pub(crate) unsafe extern "system" fn cancel_command_cb<P: ProjFsProvider>(
    callback_data: *const PRJ_CALLBACK_DATA,
) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if callback_data.is_null() {
            return;
        }

        let (command_id, ctx) = unsafe {
            let cb_data = &*callback_data;
            let ctx = &*(cb_data.InstanceContext as *const VirtualizationContext<P>);
            (cb_data.CommandId, ctx)
        };
        ctx.provider.cancel_command(command_id);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ProjFsError;
    use crate::types::PlaceholderInfo;
    use std::path::Path;

    struct PanickingProvider;
    impl ProjFsProvider for PanickingProvider {
        fn list_directory(&self, _path: &Path) -> crate::Result<Vec<crate::types::DirectoryEntry>> {
            panic!("list_directory panic test");
        }
        fn get_placeholder_info(&self, _path: &Path) -> crate::Result<PlaceholderInfo> {
            panic!("get_placeholder_info panic test");
        }
        fn read_file_data(
            &self,
            _path: &Path,
            _byte_offset: u64,
            _length: usize,
            _writer: &FileDataWriter<'_>,
        ) -> crate::Result<()> {
            panic!("read_file_data panic test");
        }
        fn start_directory_enumeration(&self, _path: &Path, _enum_id: &Guid) -> crate::Result<()> {
            panic!("start_dir_enum panic test");
        }
        fn end_directory_enumeration(&self, _path: &Path, _enum_id: &Guid) {
            panic!("end_dir_enum panic test");
        }
        fn query_file_name(&self, _path: &Path) -> bool {
            panic!("query_file_name panic test");
        }
        fn on_notification(
            &self,
            _path: &Path,
            _is_dir: bool,
            _notif: NotificationType,
        ) -> NotificationResult {
            panic!("notification panic test");
        }
        fn cancel_command(&self, _command_id: i32) {
            panic!("cancel_command panic test");
        }
    }

    struct DenyingProvider;
    impl ProjFsProvider for DenyingProvider {
        fn get_placeholder_info(&self, _path: &Path) -> crate::Result<PlaceholderInfo> {
            Err(ProjFsError::NotFound)
        }
        fn read_file_data(
            &self,
            _path: &Path,
            _byte_offset: u64,
            _length: usize,
            _writer: &FileDataWriter<'_>,
        ) -> crate::Result<()> {
            Err(ProjFsError::AccessDenied)
        }
        fn query_file_name(&self, _path: &Path) -> bool {
            false
        }
        fn on_notification(
            &self,
            _path: &Path,
            _is_dir: bool,
            _notif: NotificationType,
        ) -> NotificationResult {
            NotificationResult::Deny(ERROR_ACCESS_DENIED)
        }
    }

    #[test]
    fn test_callbacks_null_ptrs() {
        let fake_guid = GUID::zeroed();

        unsafe {
            assert_eq!(
                start_directory_enumeration_cb::<PanickingProvider>(std::ptr::null(), &fake_guid),
                E_INVALIDARG
            );
            assert_eq!(
                start_directory_enumeration_cb::<PanickingProvider>(
                    &PRJ_CALLBACK_DATA::default(),
                    std::ptr::null()
                ),
                E_INVALIDARG
            );

            assert_eq!(
                get_directory_enumeration_cb::<PanickingProvider>(
                    std::ptr::null(),
                    &fake_guid,
                    PCWSTR::null(),
                    PRJ_DIR_ENTRY_BUFFER_HANDLE::default(),
                ),
                E_INVALIDARG
            );

            assert_eq!(
                end_directory_enumeration_cb::<PanickingProvider>(std::ptr::null(), &fake_guid),
                E_INVALIDARG
            );

            assert_eq!(
                get_placeholder_info_cb::<PanickingProvider>(std::ptr::null()),
                E_INVALIDARG
            );

            assert_eq!(
                get_file_data_cb::<PanickingProvider>(std::ptr::null(), 0, 0),
                E_INVALIDARG
            );

            assert_eq!(
                query_file_name_cb::<PanickingProvider>(std::ptr::null()),
                E_INVALIDARG
            );

            assert_eq!(
                notification_cb::<PanickingProvider>(
                    std::ptr::null(),
                    0,
                    PRJ_NOTIFICATION(0),
                    PCWSTR::null(),
                    std::ptr::null_mut(),
                ),
                E_INVALIDARG
            );

            cancel_command_cb::<PanickingProvider>(std::ptr::null());
        }
    }

    #[test]
    fn test_callbacks_panic_handling() {
        let ctx = Arc::new(VirtualizationContext::new(Arc::new(PanickingProvider)));
        let ctx_ptr = Arc::into_raw(ctx);

        let cb_data = windows::Win32::Storage::ProjectedFileSystem::PRJ_CALLBACK_DATA {
            InstanceContext: ctx_ptr as *mut core::ffi::c_void,
            ..Default::default()
        };
        let guid = GUID::zeroed();

        unsafe {
            // Panic in start_dir_enum
            let res = start_directory_enumeration_cb::<PanickingProvider>(&cb_data, &guid);
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in get_dir_enum
            let res = get_directory_enumeration_cb::<PanickingProvider>(
                &cb_data,
                &guid,
                PCWSTR::null(),
                PRJ_DIR_ENTRY_BUFFER_HANDLE::default(),
            );
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in get_placeholder_info
            let res = get_placeholder_info_cb::<PanickingProvider>(&cb_data);
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in get_file_data
            let res = get_file_data_cb::<PanickingProvider>(&cb_data, 0, 10);
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in query_file_name
            let res = query_file_name_cb::<PanickingProvider>(&cb_data);
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in notification
            let res = notification_cb::<PanickingProvider>(
                &cb_data,
                0,
                PRJ_NOTIFICATION(0),
                PCWSTR::null(),
                std::ptr::null_mut(),
            );
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in end_dir_enum
            let res = end_directory_enumeration_cb::<PanickingProvider>(&cb_data, &guid);
            assert_eq!(res, ERROR_UNHANDLED_EXCEPTION.to_hresult());

            // Panic in cancel_command
            cancel_command_cb::<PanickingProvider>(&cb_data);

            drop(Arc::from_raw(ctx_ptr));
        }
    }

    #[test]
    fn test_callbacks_with_denying_provider() {
        let ctx = Arc::new(VirtualizationContext::new(Arc::new(DenyingProvider)));
        let ctx_ptr = Arc::into_raw(ctx);

        let cb_data = windows::Win32::Storage::ProjectedFileSystem::PRJ_CALLBACK_DATA {
            InstanceContext: ctx_ptr as *mut core::ffi::c_void,
            ..Default::default()
        };

        unsafe {
            let res = get_placeholder_info_cb::<DenyingProvider>(&cb_data);
            assert_eq!(res, ERROR_FILE_NOT_FOUND.to_hresult());

            let res = get_file_data_cb::<DenyingProvider>(&cb_data, 0, 10);
            assert_eq!(res, ERROR_ACCESS_DENIED.to_hresult());

            let res = query_file_name_cb::<DenyingProvider>(&cb_data);
            assert_eq!(res, ERROR_FILE_NOT_FOUND.to_hresult());

            let res = notification_cb::<DenyingProvider>(
                &cb_data,
                0,
                PRJ_NOTIFICATION(0),
                PCWSTR::null(),
                std::ptr::null_mut(),
            );
            assert_eq!(res, ERROR_ACCESS_DENIED.to_hresult());

            // Test start_dir_enum with denying provider (override start to Err)
            let guid = GUID::zeroed();
            let start_res = start_directory_enumeration_cb::<DenyingProvider>(&cb_data, &guid);
            assert_eq!(start_res, S_OK); // default start_dir_enum is Ok(())

            // Test get_dir_enum where list_directory returns Err(NotFound)
            let get_res = get_directory_enumeration_cb::<DenyingProvider>(
                &cb_data,
                &guid,
                PCWSTR::null(),
                PRJ_DIR_ENTRY_BUFFER_HANDLE::default(),
            );
            assert_eq!(get_res, ERROR_FILE_NOT_FOUND.to_hresult());

            let end_res = end_directory_enumeration_cb::<DenyingProvider>(&cb_data, &guid);
            assert_eq!(end_res, S_OK);

            drop(Arc::from_raw(ctx_ptr));
        }
    }
}
