//! Memory buffer management aligned with storage device requirements.

use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use windows::Win32::Storage::ProjectedFileSystem::*;
use windows::core::GUID;

use crate::error::{ProjFsError, Result};

/// An aligned memory buffer allocated via `PrjAllocateAlignedBuffer`.
///
/// ProjFS requires file data provided to `PrjWriteFileData` to meet storage alignment
/// requirements. This type ensures proper alignment and frees the allocated buffer on drop.
pub struct AlignedBuffer {
    ptr: *mut u8,
    len: usize,
    capacity: usize,
}

// SAFETY: The buffer is owned exclusively and its underlying memory is heap-allocated
// by the ProjFS driver, safe to transfer across thread boundaries.
unsafe impl Send for AlignedBuffer {}

impl AlignedBuffer {
    /// Allocates an aligned buffer of the specified `capacity`.
    pub fn new(context: PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT, capacity: usize) -> Result<Self> {
        if capacity == 0 {
            return Err(ProjFsError::Other(
                "Buffer capacity must be greater than zero".into(),
            ));
        }

        // SAFETY: PrjAllocateAlignedBuffer is called with a valid virtualization context.
        let raw_ptr = unsafe { PrjAllocateAlignedBuffer(context, capacity) };
        if raw_ptr.is_null() {
            return Err(ProjFsError::Other(
                "Failed to allocate aligned buffer via PrjAllocateAlignedBuffer".into(),
            ));
        }

        Ok(Self {
            ptr: raw_ptr as *mut u8,
            len: 0,
            capacity,
        })
    }

    /// Allocates an aligned buffer and copies the contents of `data` into it.
    pub fn from_slice(context: PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT, data: &[u8]) -> Result<Self> {
        let mut buffer = Self::new(context, data.len())?;
        // SAFETY: Destination is valid for data.len() bytes and properly aligned.
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), buffer.ptr, data.len());
        }
        buffer.len = data.len();
        Ok(buffer)
    }

    /// Returns the length of valid data in the buffer.
    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns true if the buffer has zero length.
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns the maximum capacity of the allocated buffer.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Sets the length of valid bytes in the buffer.
    ///
    /// # Safety
    /// `new_len` must be less than or equal to `capacity()`, and the bytes up to
    /// `new_len` must be properly initialized.
    pub unsafe fn set_len(&mut self, new_len: usize) {
        debug_assert!(new_len <= self.capacity);
        self.len = new_len;
    }

    /// Returns a raw pointer to the buffer's memory.
    #[inline]
    pub fn as_ptr(&self) -> *const u8 {
        self.ptr
    }

    /// Returns a mutable raw pointer to the buffer's memory.
    #[inline]
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.ptr
    }
}

impl Deref for AlignedBuffer {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &Self::Target {
        // SAFETY: ptr is valid and points to `self.len` initialized bytes.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl DerefMut for AlignedBuffer {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: ptr is valid and points to `self.len` initialized bytes.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for AlignedBuffer {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: self.ptr was allocated with PrjAllocateAlignedBuffer and has not been freed.
            unsafe {
                PrjFreeAlignedBuffer(self.ptr as *mut core::ffi::c_void);
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

impl std::fmt::Debug for AlignedBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlignedBuffer")
            .field("len", &self.len)
            .field("capacity", &self.capacity)
            .finish()
    }
}

/// Helper for safely writing hydrated file contents back to ProjFS.
pub struct FileDataWriter<'a> {
    context: PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT,
    stream_id: GUID,
    _marker: PhantomData<&'a ()>,
}

impl<'a> FileDataWriter<'a> {
    /// Creates a new `FileDataWriter` for a given virtualization context and stream ID.
    ///
    /// # Safety
    /// `context` must be a valid, active ProjFS namespace virtualization context.
    pub(crate) unsafe fn new(
        context: PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT,
        stream_id: GUID,
    ) -> Self {
        Self {
            context,
            stream_id,
            _marker: PhantomData,
        }
    }

    /// Writes a slice of data to the file stream at the specified `byte_offset`.
    ///
    /// Handles aligned buffer allocation automatically. For large writes exceeding 1MB,
    /// splits the data into chunks to manage memory footprint.
    pub fn write(&self, byte_offset: u64, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }

        const CHUNK_SIZE: usize = 1024 * 1024; // 1 MB chunks

        let mut current_offset = byte_offset;
        for chunk in data.chunks(CHUNK_SIZE) {
            let aligned = AlignedBuffer::from_slice(self.context, chunk)?;

            // SAFETY: aligned buffer was created with PrjAllocateAlignedBuffer for this context,
            // chunk.len() is valid, and stream_id corresponds to the active read request.
            unsafe {
                PrjWriteFileData(
                    self.context,
                    &self.stream_id,
                    aligned.as_ptr() as *const core::ffi::c_void,
                    current_offset,
                    chunk.len() as u32,
                )
            }
            .map_err(ProjFsError::from)?;

            current_offset += chunk.len() as u64;
        }

        Ok(())
    }
}

impl fmt::Debug for FileDataWriter<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileDataWriter")
            .field("stream_id", &self.stream_id)
            .finish()
    }
}
use std::fmt;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::ProjFsProvider;
    use crate::session::VirtualizationSession;
    use crate::types::PlaceholderInfo;
    use std::path::Path;

    struct DummyProvider;
    impl ProjFsProvider for DummyProvider {
        fn get_placeholder_info(&self, _path: &Path) -> Result<PlaceholderInfo> {
            Ok(PlaceholderInfo::directory())
        }
        fn read_file_data(
            &self,
            _path: &Path,
            _offset: u64,
            _len: usize,
            _writer: &FileDataWriter<'_>,
        ) -> Result<()> {
            Ok(())
        }
    }

    #[test]
    fn test_aligned_buffer_zero_capacity() {
        let fake_ctx = PRJ_NAMESPACE_VIRTUALIZATION_CONTEXT::default();
        let res = AlignedBuffer::new(fake_ctx, 0);
        assert!(res.is_err());
    }

    #[test]
    fn test_aligned_buffer_operations_in_session() {
        let root = std::env::temp_dir().join(format!("projfs_buf_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let _ = std::fs::create_dir_all(&root);

        if let Ok(session) = VirtualizationSession::builder(&root, DummyProvider).build() {
            let ctx = session.raw_handle().unwrap();

            let mut buf = AlignedBuffer::new(ctx, 128).expect("allocate aligned buffer");
            assert_eq!(buf.capacity(), 128);
            assert_eq!(buf.len(), 0);
            assert!(buf.is_empty());

            unsafe {
                *buf.as_mut_ptr() = 42;
                buf.set_len(1);
            }
            assert_eq!(buf.len(), 1);
            assert!(!buf.is_empty());
            assert_eq!(buf[0], 42);

            buf[0] = 99;
            assert_eq!(buf[0], 99);

            let debug_repr = format!("{:?}", buf);
            assert!(debug_repr.contains("AlignedBuffer"));

            let from_slice = AlignedBuffer::from_slice(ctx, b"hello aligned world").unwrap();
            assert_eq!(&from_slice[..], b"hello aligned world");
            assert_eq!(from_slice.len(), 19);

            let writer = unsafe { FileDataWriter::new(ctx, GUID::zeroed()) };
            let writer_debug = format!("{:?}", writer);
            assert!(writer_debug.contains("FileDataWriter"));

            // Empty write
            assert!(writer.write(0, &[]).is_ok());

            // Chunked write (>1MB)
            let large_data = vec![0xABu8; 1024 * 1024 + 256];
            let _ = writer.write(0, &large_data);

            // Exercise DummyProvider methods
            let p = DummyProvider;
            assert!(p.get_placeholder_info(Path::new("")).is_ok());
            assert!(p.read_file_data(Path::new(""), 0, 0, &writer).is_ok());

            drop(session);
        }

        // Drop null ptr buffer branch
        let null_buf = AlignedBuffer {
            ptr: std::ptr::null_mut(),
            len: 0,
            capacity: 0,
        };
        drop(null_buf);

        let _ = std::fs::remove_dir_all(&root);
    }
}
