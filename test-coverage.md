# Test Coverage Report

This report documents the test coverage of **`projfs-rs`**, measured using LLVM source-based code coverage (`cargo-llvm-cov`).

## Summary

- **Total Line Coverage**: **97.24%** (Target: >95%)
- **Function Execution**: **98.77%**
- **Region Coverage**: **96.45%**
- **Test Status**: **All 31 tests passing** (20 in-crate unit tests + 10 integration unit tests + 1 live kernel virtualization test)

---

## Detailed Coverage by File

| Source File | Line Coverage | Lines Total | Missed Lines | Functions Executed | Region Coverage |
| :--- | :---: | :---: | :---: | :---: | :---: |
| [`src/error.rs`](src/error.rs) | **100.00%** | 164 | 0 | 100.00% (8/8) | 100.00% |
| [`src/provider.rs`](src/provider.rs) | **100.00%** | 86 | 0 | 100.00% (10/10) | 100.00% |
| [`src/types.rs`](src/types.rs) | **98.44%** | 384 | 6 | 98.00% (49/50) | 97.96% |
| [`src/helpers.rs`](src/helpers.rs) | **98.08%** | 104 | 2 | 100.00% (12/12) | 96.67% |
| [`src/aligned_buffer.rs`](src/aligned_buffer.rs) | **96.75%** | 154 | 5 | 100.00% (19/19) | 96.55% |
| [`src/dir_entry_buffer.rs`](src/dir_entry_buffer.rs) | **96.67%** | 30 | 1 | 100.00% (5/5) | 94.74% |
| [`src/session.rs`](src/session.rs) | **95.88%** | 243 | 10 | 95.65% (22/23) | 94.98% |
| [`src/callbacks.rs`](src/callbacks.rs) | **95.32%** | 427 | 20 | 100.00% (35/35) | 93.76% |
| **TOTAL** | **97.24%** | **1592** | **44** | **98.77% (160/162)** | **96.45%** |

---

## Tested Components & Scenarios

### 1. Error Handling (`src/error.rs`) — 100%
- Covers every `ProjFsError` variant: `NotFound`, `PathNotFound`, `AlreadyExists`, `AccessDenied`, `InsufficientBuffer`, `EndOfEnumeration`, `InvalidPath`, `NotNtfs`, `FeatureNotEnabled`, `SessionClosed`, `WindowsError`, `Io`, `Cancelled`, `CallbackPanic`, `Other`.
- Covers `std::fmt::Display` string formatting for every error variant.
- Covers `std::error::Error::source()` for underlying system and I/O errors.
- Covers `.to_hresult()` mapping to the exact Win32 HRESULTs expected by the Windows kernel ProjFS filter driver (`PrjFlt.sys`).

### 2. Provider Interface (`src/provider.rs`) — 100%
- Covers all default trait implementations (`list_directory`, `start_directory_enumeration`, `get_directory_enumeration`, `end_directory_enumeration`, `query_file_name`, `on_notification`, `cancel_command`).
- Validates provider thread safety requirements (`Send + Sync + 'static`).

### 3. Domain Models & Types (`src/types.rs`) — 98.44%
- **`FileTimes`**: Bidirectional conversion between Windows 64-bit 100-nanosecond intervals (since 1601-01-01) and Rust `SystemTime` (Unix epoch), handling timestamps before 1970 and edge cases (0 ticks).
- **`FileAttributes`**: Bitwise operations (`|`, `&`, `|=`), attribute tests (`is_directory`, `is_readonly`, `is_hidden`, `contains`).
- **`DirectoryEntry` & `PlaceholderInfo`**: Builder methods, conversions to Windows `PRJ_FILE_BASIC_INFO` and `PRJ_PLACEHOLDER_INFO`.
- **`OnDiskFileState`**: All 5 state mappings (`Placeholder`, `HydratedPlaceholder`, `DirtyPlaceholder`, `Full`, `Tombstone`) plus unknown codes.
- **`NotificationType` & `NotificationMask`**: All 12 ProjFS notification types, bitmask union/bitor operations, and provider responses (`Allow` vs. `Deny`).
- **`Guid`**: Zeroed GUIDs, UUID v4 generation, 36-character hyphenated uppercase hex display, and raw FFI conversions.

### 4. Platform Helpers (`src/helpers.rs`) — 98.08%
- **Reparse Point Marking**: `mark_directory_as_placeholder`, handling fresh marking, already-marked directories (`ERROR_REPARSE_POINT_ENCOUNTERED`), and failure on non-existent paths.
- **NTFS Volume Detection**: `is_volume_ntfs` and volume root extraction using Windows `GetVolumeInformationW`.
- **Collation & Sorting**: `file_name_compare` verifying case-insensitive Windows ProjFS sorting order.
- **Wildcard Matching**: `file_name_match` and `does_name_contain_wildcards` for DOS wildcard patterns (`*`, `?`).
- **Feature Detection**: `is_projfs_feature_enabled` verifying existence of `ProjectedFSLib.dll` and `PrjFlt.sys`.

### 5. Memory Management (`src/aligned_buffer.rs`) — 96.75%
- Allocation via `PrjAllocateAlignedBuffer` and safe RAII deallocation via `PrjFreeAlignedBuffer` on drop.
- Zero-capacity allocation rejection (`Err`).
- `Deref` / `DerefMut` slice access, length manipulation, and null-pointer drop safety.
- Streaming `FileDataWriter` for small writes, zero-length writes, and chunked buffer writes exceeding 1 MB.

### 6. Buffer Handling (`src/dir_entry_buffer.rs`) — 96.67%
- Safe encapsulation of `PRJ_DIR_ENTRY_BUFFER_HANDLE`.
- Handles `ERROR_INSUFFICIENT_BUFFER` overflow during pagination.
- Error propagation on invalid buffer handles.

### 7. Virtualization Session (`src/session.rs`) — 95.88%
- Builder configuration: GUIDs, negative path caching, worker thread pool sizing, and notification mappings.
- Full session startup and clean teardown (`PrjStartVirtualizing` / `PrjStopVirtualizing`).
- Idempotent explicit `stop()` and automatic drop cleanup.
- Closed session protection returning `ProjFsError::SessionClosed`.
- On-disk file state queries, placeholder metadata updates, and placeholder deletion.

### 8. Native FFI Callbacks (`src/callbacks.rs`) — 95.32%
- Null-pointer guards across all 8 callback entrypoints returning `E_INVALIDARG`.
- Full panic boundary protection: every callback wraps provider execution in `std::panic::catch_unwind`, ensuring Rust unwinding never crosses FFI boundaries into C/kernel code (`ERROR_UNHANDLED_EXCEPTION`).
- Directory enumeration pagination, sorting, filtering, and session cursor cleanup.
- Permission enforcement for notifications (`NotificationResult::Deny`).

### 9. Live Integration Test (`tests/integration_test.rs`)
- Mounts a real in-memory provider into a temporary NTFS directory.
- Verifies directory enumeration via `std::fs::read_dir`.
- Verifies dynamic file hydration via `std::fs::read_to_string`.
- Verifies nested subdirectory navigation and metadata queries.

---

## How to Reproduce

Run the coverage tool with the 95% threshold enforcement:

```powershell
# Enforce >95% line coverage (fails if coverage drops below 95%)
cargo llvm-cov --fail-under-lines 95 --summary-only

# Generate text report with line-by-line coverage details
cargo llvm-cov --text

# Generate interactive HTML report in target/llvm-cov/html
cargo llvm-cov --html
```
