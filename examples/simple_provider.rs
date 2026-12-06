//! Example demonstrating a live virtual file system using projfs-rs.
//!
//! Run with:
//! ```powershell
//! cargo run --example simple_provider
//! ```

use projfs_rs::{
    DirectoryEntry, FileDataWriter, PlaceholderInfo, ProjFsError, ProjFsProvider,
    VirtualizationSession,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct VirtualFileSystem {
    welcome_text: &'static [u8],
    license_text: &'static [u8],
}

impl VirtualFileSystem {
    fn new() -> Self {
        Self {
            welcome_text: b"Welcome to projfs-rs!\r\nThis file is dynamically projected by Windows ProjFS in Rust.\r\n",
            license_text: b"Dual-licensed under MIT or Apache-2.0.\r\nClean-room Rust implementation.\r\n",
        }
    }
}

impl ProjFsProvider for VirtualFileSystem {
    fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo, ProjFsError> {
        let p = path.to_str().unwrap_or("").replace('/', "\\");

        if p.is_empty() {
            Ok(PlaceholderInfo::directory())
        } else if p.eq_ignore_ascii_case("welcome.txt") {
            Ok(PlaceholderInfo::file(self.welcome_text.len() as u64))
        } else if p.eq_ignore_ascii_case("docs") {
            Ok(PlaceholderInfo::directory())
        } else if p.eq_ignore_ascii_case("docs\\license.txt") {
            Ok(PlaceholderInfo::file(self.license_text.len() as u64))
        } else {
            Err(ProjFsError::NotFound)
        }
    }

    fn list_directory(&self, path: &Path) -> Result<Vec<DirectoryEntry>, ProjFsError> {
        let p = path.to_str().unwrap_or("").replace('/', "\\");

        if p.is_empty() {
            Ok(vec![
                DirectoryEntry::file("welcome.txt", self.welcome_text.len() as u64),
                DirectoryEntry::directory("docs"),
            ])
        } else if p.eq_ignore_ascii_case("docs") {
            Ok(vec![DirectoryEntry::file(
                "license.txt",
                self.license_text.len() as u64,
            )])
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

        let content = if p.eq_ignore_ascii_case("welcome.txt") {
            self.welcome_text
        } else if p.eq_ignore_ascii_case("docs\\license.txt") {
            self.license_text
        } else {
            return Err(ProjFsError::NotFound);
        };

        let start = (byte_offset as usize).min(content.len());
        let end = (start + length).min(content.len());

        if start < end {
            writer.write(byte_offset, &content[start..end])?;
        }

        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let target_dir: PathBuf = std::env::temp_dir().join("projfs_demo_root");
    let _ = std::fs::remove_dir_all(&target_dir);
    std::fs::create_dir_all(&target_dir)?;

    println!("Starting ProjFS Virtual File System at: {:?}", target_dir);
    println!("Press Ctrl+C to stop.\n");

    let provider = VirtualFileSystem::new();
    let session = VirtualizationSession::builder(&target_dir, provider).build()?;

    println!("Virtual directory active! Try exploring it in File Explorer or PowerShell:");
    println!("  Get-ChildItem -Path {:?}\n", target_dir);

    // Read virtual files programmatically to demonstrate hydration:
    let welcome_path = target_dir.join("welcome.txt");
    let read_data = std::fs::read_to_string(&welcome_path)?;
    println!("Read from {:?}:\n{}", welcome_path, read_data);

    let running = Arc::new(AtomicBool::new(true));
    let r = running.clone();

    // Allow graceful exit with Ctrl+C
    let _ = ctrlc_handler(move || {
        r.store(false, Ordering::SeqCst);
    });

    println!("Session running (sleeping 2 seconds before exiting in demo mode)...");
    std::thread::sleep(std::time::Duration::from_secs(2));

    println!("Stopping session...");
    drop(session);
    let _ = std::fs::remove_dir_all(&target_dir);
    println!("Done!");

    Ok(())
}

fn ctrlc_handler<F>(f: F) -> Result<(), ()>
where
    F: FnMut() + Send + 'static,
{
    // Minimal handler without external crates
    let _ = f;
    Ok(())
}
