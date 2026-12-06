//! Error types for ProjFS operations.

use std::fmt;

/// Result type alias for ProjFS operations.
pub type Result<T> = std::result::Result<T, ProjFsError>;

/// Represents errors that can occur during ProjFS virtualization and provider operations.
#[derive(Debug)]
pub enum ProjFsError {
    /// The specified file or directory was not found.
    NotFound,

    /// A component of the path was not found.
    PathNotFound,

    /// The specified file or directory already exists.
    AlreadyExists,

    /// Access is denied.
    AccessDenied,

    /// The buffer passed to a callback was insufficient to hold the entry.
    InsufficientBuffer,

    /// The directory enumeration has reached the end of the stream.
    EndOfEnumeration,

    /// The provided path is invalid (e.g. invalid characters, absolute path where relative is expected).
    InvalidPath(String),

    /// The target volume is not formatted with NTFS.
    NotNtfs(String),

    /// The Windows Projected File System optional feature (`Client-ProjFS`) is not enabled on this system.
    FeatureNotEnabled,

    /// The virtualization session has already been stopped or dropped.
    SessionClosed,

    /// An underlying Windows OS error occurred.
    WindowsError(windows::core::Error),

    /// An I/O error occurred.
    Io(std::io::Error),

    /// Operation was cancelled.
    Cancelled,

    /// An unhandled panic occurred inside a provider callback.
    CallbackPanic(String),

    /// A generic or custom error.
    Other(String),
}

impl fmt::Display for ProjFsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "The system cannot find the file specified"),
            Self::PathNotFound => write!(f, "The system cannot find the path specified"),
            Self::AlreadyExists => write!(f, "The file already exists"),
            Self::AccessDenied => write!(f, "Access is denied"),
            Self::InsufficientBuffer => {
                write!(f, "The data area passed to a system call is too small")
            }
            Self::EndOfEnumeration => write!(f, "End of directory enumeration reached"),
            Self::InvalidPath(msg) => write!(f, "Invalid path: {msg}"),
            Self::NotNtfs(path) => write!(
                f,
                "Volume containing '{path}' is not formatted with NTFS. ProjFS requires NTFS."
            ),
            Self::FeatureNotEnabled => write!(
                f,
                "The Windows Projected File System feature is not enabled. Run 'Enable-WindowsOptionalFeature -Online -FeatureName Client-ProjFS -NoRestart' in an elevated PowerShell to enable it."
            ),
            Self::SessionClosed => write!(f, "Virtualization session is closed"),
            Self::WindowsError(err) => write!(f, "Windows error: {err}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
            Self::Cancelled => write!(f, "Operation was cancelled"),
            Self::CallbackPanic(msg) => write!(f, "Provider callback panicked: {msg}"),
            Self::Other(msg) => write!(f, "ProjFS error: {msg}"),
        }
    }
}

impl std::error::Error for ProjFsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::WindowsError(err) => Some(err),
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<windows::core::Error> for ProjFsError {
    fn from(err: windows::core::Error) -> Self {
        Self::WindowsError(err)
    }
}

impl From<std::io::Error> for ProjFsError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

#[cfg(windows)]
impl ProjFsError {
    /// Converts this error into the corresponding Windows `HRESULT` for ProjFS callbacks.
    pub fn to_hresult(&self) -> windows::core::HRESULT {
        use windows::Win32::Foundation::*;

        match self {
            Self::NotFound => ERROR_FILE_NOT_FOUND.to_hresult(),
            Self::PathNotFound => ERROR_PATH_NOT_FOUND.to_hresult(),
            Self::AlreadyExists => ERROR_FILE_EXISTS.to_hresult(),
            Self::AccessDenied => ERROR_ACCESS_DENIED.to_hresult(),
            Self::InsufficientBuffer => ERROR_INSUFFICIENT_BUFFER.to_hresult(),
            Self::EndOfEnumeration => ERROR_HANDLE_EOF.to_hresult(),
            Self::InvalidPath(_) => ERROR_INVALID_NAME.to_hresult(),
            Self::NotNtfs(_) => ERROR_NOT_SUPPORTED.to_hresult(),
            Self::FeatureNotEnabled => ERROR_NOT_SUPPORTED.to_hresult(),
            Self::SessionClosed => ERROR_INVALID_HANDLE.to_hresult(),
            Self::WindowsError(err) => err.code(),
            Self::Io(err) => {
                if let Some(raw_os_error) = err.raw_os_error() {
                    WIN32_ERROR(raw_os_error as u32).to_hresult()
                } else {
                    E_FAIL
                }
            }
            Self::Cancelled => ERROR_CANCELLED.to_hresult(),
            Self::CallbackPanic(_) => ERROR_UNHANDLED_EXCEPTION.to_hresult(),
            Self::Other(_) => E_FAIL,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;
    use windows::Win32::Foundation::*;

    #[test]
    fn test_error_display() {
        let cases: Vec<(ProjFsError, &str)> = vec![
            (
                ProjFsError::NotFound,
                "The system cannot find the file specified",
            ),
            (
                ProjFsError::PathNotFound,
                "The system cannot find the path specified",
            ),
            (ProjFsError::AlreadyExists, "The file already exists"),
            (ProjFsError::AccessDenied, "Access is denied"),
            (
                ProjFsError::InsufficientBuffer,
                "The data area passed to a system call is too small",
            ),
            (
                ProjFsError::EndOfEnumeration,
                "End of directory enumeration reached",
            ),
            (ProjFsError::InvalidPath("bad".into()), "Invalid path: bad"),
            (
                ProjFsError::NotNtfs("D:\\".into()),
                "Volume containing 'D:\\' is not formatted with NTFS. ProjFS requires NTFS.",
            ),
            (
                ProjFsError::FeatureNotEnabled,
                "The Windows Projected File System feature is not enabled. Run 'Enable-WindowsOptionalFeature -Online -FeatureName Client-ProjFS -NoRestart' in an elevated PowerShell to enable it.",
            ),
            (
                ProjFsError::SessionClosed,
                "Virtualization session is closed",
            ),
            (
                ProjFsError::WindowsError(windows::core::Error::from_hresult(E_FAIL)),
                "Windows error:",
            ),
            (
                ProjFsError::Io(std::io::Error::new(std::io::ErrorKind::Other, "io err")),
                "I/O error: io err",
            ),
            (ProjFsError::Cancelled, "Operation was cancelled"),
            (
                ProjFsError::CallbackPanic("oops".into()),
                "Provider callback panicked: oops",
            ),
            (ProjFsError::Other("custom".into()), "ProjFS error: custom"),
        ];

        for (err, substr) in cases {
            let msg = err.to_string();
            assert!(
                msg.contains(substr),
                "Expected '{msg}' to contain '{substr}'"
            );
        }
    }

    #[test]
    fn test_error_source_and_conversions() {
        let win_err = windows::core::Error::from_hresult(E_ACCESSDENIED);
        let proj_win_err: ProjFsError = win_err.into();
        assert!(proj_win_err.source().is_some());

        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "not found");
        let proj_io_err: ProjFsError = io_err.into();
        assert!(proj_io_err.source().is_some());

        assert!(ProjFsError::NotFound.source().is_none());
    }

    #[test]
    fn test_to_hresult() {
        assert_eq!(
            ProjFsError::NotFound.to_hresult(),
            ERROR_FILE_NOT_FOUND.to_hresult()
        );
        assert_eq!(
            ProjFsError::PathNotFound.to_hresult(),
            ERROR_PATH_NOT_FOUND.to_hresult()
        );
        assert_eq!(
            ProjFsError::AlreadyExists.to_hresult(),
            ERROR_FILE_EXISTS.to_hresult()
        );
        assert_eq!(
            ProjFsError::AccessDenied.to_hresult(),
            ERROR_ACCESS_DENIED.to_hresult()
        );
        assert_eq!(
            ProjFsError::InsufficientBuffer.to_hresult(),
            ERROR_INSUFFICIENT_BUFFER.to_hresult()
        );
        assert_eq!(
            ProjFsError::EndOfEnumeration.to_hresult(),
            ERROR_HANDLE_EOF.to_hresult()
        );
        assert_eq!(
            ProjFsError::InvalidPath("x".into()).to_hresult(),
            ERROR_INVALID_NAME.to_hresult()
        );
        assert_eq!(
            ProjFsError::NotNtfs("x".into()).to_hresult(),
            ERROR_NOT_SUPPORTED.to_hresult()
        );
        assert_eq!(
            ProjFsError::FeatureNotEnabled.to_hresult(),
            ERROR_NOT_SUPPORTED.to_hresult()
        );
        assert_eq!(
            ProjFsError::SessionClosed.to_hresult(),
            ERROR_INVALID_HANDLE.to_hresult()
        );
        assert_eq!(
            ProjFsError::Cancelled.to_hresult(),
            ERROR_CANCELLED.to_hresult()
        );
        assert_eq!(
            ProjFsError::CallbackPanic("x".into()).to_hresult(),
            ERROR_UNHANDLED_EXCEPTION.to_hresult()
        );
        assert_eq!(ProjFsError::Other("x".into()).to_hresult(), E_FAIL);

        let win_err = windows::core::Error::from_hresult(E_INVALIDARG);
        assert_eq!(
            ProjFsError::WindowsError(win_err).to_hresult(),
            E_INVALIDARG
        );

        let raw_io = std::io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32);
        assert_eq!(
            ProjFsError::Io(raw_io).to_hresult(),
            ERROR_ACCESS_DENIED.to_hresult()
        );

        let custom_io = std::io::Error::new(std::io::ErrorKind::Other, "foo");
        assert_eq!(ProjFsError::Io(custom_io).to_hresult(), E_FAIL);
    }
}
