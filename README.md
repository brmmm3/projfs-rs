# projfs-rs

[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust](https://img.shields.io/badge/rust-2024%20edition-orange.svg)](Cargo.toml)

A safe, idiomatic, high-performance Rust library for the **Windows Projected File System (ProjFS)**.

`projfs-rs` enables user-mode applications to project virtual files and directories into an NTFS file system tree. Placeholders are presented directly to the Windows OS and file contents are dynamically hydrated on demand.

> **Clean-Room Implementation**: This library is built from scratch on top of Microsoft's official [`windows`](https://crates.io/crates/windows) crate (version 0.101) and native Windows Win32 ProjFS APIs (`ProjectedFSLib`). It contains **no GPL-2.0 code** and is dual-licensed under **MIT OR Apache-2.0**.

---

## Prerequisites & Requirements

### 1. Enable Windows Optional Feature
ProjFS requires the Windows Projected File System optional feature (`Client-ProjFS`) to be enabled on the host machine. Run the following command in an elevated (**Administrator**) PowerShell session:

```powershell
Enable-WindowsOptionalFeature -Online -FeatureName Client-ProjFS -NoRestart
```

### 2. NTFS File System
The virtualization root directory **must reside on a locally mounted NTFS volume**. Windows ProjFS relies on NTFS reparse points and is not supported on ReFS, FAT32, or exFAT.

### 3. Thread Safety
ProjFS callbacks are dispatched concurrently by the Windows OS thread pool. All implementations of [`ProjFsProvider`](src/provider.rs) must implement `Send + Sync + 'static`.

---

## Features

- **Safe RAII Lifecycle**:
  - [`VirtualizationSession`]: Automatically calls `PrjStopVirtualizing` on drop or explicit shutdown.
  - [`AlignedBuffer`]: Manages sector-aligned memory allocated via `PrjAllocateAlignedBuffer`.
  - [`DirEntryBuffer`]: Safe wrapper around `PRJ_DIR_ENTRY_BUFFER_HANDLE`.
  - [`FileDataWriter`]: Chunked, aligned streaming writer for hydration.
- **Panic Boundary Safety**: Every native callback uses `std::panic::catch_unwind` to prevent Rust panics from crossing the FFI boundary into the Windows kernel / ProjectedFSLib driver.
- **Automated Directory Enumeration**:
  - Handles Windows collation order sorting via `PrjFileNameCompare` (required by ProjFS specification).
  - Handles DOS wildcard matching (`*`, `?`) via `PrjFileNameMatch`.
  - Automatically manages pagination across multiple buffer fills and scan restarts.
- **Notifications & File State**:
  - Strong Rust types for notification masks and pre/post-operation events.
  - On-disk file state queries (`Placeholder`, `HydratedPlaceholder`, `DirtyPlaceholder`, `Full`, `Tombstone`).
- **Microsoft Pragmatic Rust Guidelines Compliant**:
  - Strict type safety, rich error reporting, chainable builders, zero clippy warnings.

---

## Quick Start

Add `projfs-rs` to your `Cargo.toml`:

```toml
[dependencies]
projfs-rs = "0.1"
```

### Implementing a Provider

```rust
use std::path::Path;
use projfs_rs::{
    DirectoryEntry, FileDataWriter, PlaceholderInfo, ProjFsError, ProjFsProvider,
    VirtualizationSession,
};

struct MyVirtualFs {
    content: &'static [u8],
}

impl ProjFsProvider for MyVirtualFs {
    fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo, ProjFsError> {
        let p = path.to_str().unwrap_or("").replace('/', "\\");

        if p.is_empty() {
            Ok(PlaceholderInfo::directory())
        } else if p.eq_ignore_ascii_case("hello.txt") {
            Ok(PlaceholderInfo::file(self.content.len() as u64))
        } else {
            Err(ProjFsError::NotFound)
        }
    }

    fn list_directory(&self, path: &Path) -> Result<Vec<DirectoryEntry>, ProjFsError> {
        let p = path.to_str().unwrap_or("").replace('/', "\\");

        if p.is_empty() {
            Ok(vec![DirectoryEntry::file("hello.txt", self.content.len() as u64)])
        } else {
            Err(ProjFsError::NotFound)
        }
    }

    fn read_file_data(
        &self,
        path: &Path,
        byte_offset: u64,
        length: usize,
        writer: &FileDataWriter<'_>,
    ) -> Result<(), ProjFsError> {
        let p = path.to_str().unwrap_or("").replace('/', "\\");

        if p.eq_ignore_ascii_case("hello.txt") {
            let start = (byte_offset as usize).min(self.content.len());
            let end = (start + length).min(self.content.len());
            if start < end {
                writer.write(byte_offset, &self.content[start..end])?;
            }
            Ok(())
        } else {
            Err(ProjFsError::NotFound)
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join("my_projfs_root");
    let provider = MyVirtualFs { content: b"Hello from ProjFS in Rust!" };

    let session = VirtualizationSession::builder(&root, provider).build()?;
    println!("Virtual root mounted at {:?}", session.root_path());

    // The directory can now be browsed by Windows Explorer, PowerShell, or any process.
    let content = std::fs::read_to_string(root.join("hello.txt"))?;
    println!("Read file: {}", content);

    // Virtualization stops automatically when `session` is dropped.
    Ok(())
}
```

---

## Running the Example

Run the included in-memory provider example:

```powershell
cargo run --example simple_provider
```

---

## Running Tests

Run all unit tests and the live integration test:

```powershell
cargo test -- --nocapture
```

---

## License

This project is licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

## LLM usage

The whole project has been built using an AI. The AI used the official documentation, provided by Microsoft, to build this project.
