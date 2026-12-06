use projfs_rs::{
    DirectoryEntry, FileDataWriter, PlaceholderInfo, ProjFsError, ProjFsProvider,
    VirtualizationSession,
};
use std::path::{Path, PathBuf};

struct InMemoryProvider {
    file1_content: &'static [u8],
    nested_content: &'static [u8],
}

impl InMemoryProvider {
    fn new() -> Self {
        Self {
            file1_content: b"Hello from Virtual ProjFS World!",
            nested_content: b"Nested file content inside subfolder.",
        }
    }
}

impl ProjFsProvider for InMemoryProvider {
    fn get_placeholder_info(&self, path: &Path) -> Result<PlaceholderInfo, ProjFsError> {
        let path_str = path.to_str().unwrap_or("");
        // Normalize backslashes / forward slashes
        let normalized = path_str.replace('/', "\\");

        if normalized.is_empty() {
            Ok(PlaceholderInfo::directory())
        } else if normalized.eq_ignore_ascii_case("file1.txt") {
            Ok(PlaceholderInfo::file(self.file1_content.len() as u64))
        } else if normalized.eq_ignore_ascii_case("subfolder") {
            Ok(PlaceholderInfo::directory())
        } else if normalized.eq_ignore_ascii_case("subfolder\\nested.txt") {
            Ok(PlaceholderInfo::file(self.nested_content.len() as u64))
        } else {
            Err(ProjFsError::NotFound)
        }
    }

    fn list_directory(&self, path: &Path) -> Result<Vec<DirectoryEntry>, ProjFsError> {
        let path_str = path.to_str().unwrap_or("");
        let normalized = path_str.replace('/', "\\");

        if normalized.is_empty() {
            Ok(vec![
                DirectoryEntry::file("file1.txt", self.file1_content.len() as u64),
                DirectoryEntry::directory("subfolder"),
            ])
        } else if normalized.eq_ignore_ascii_case("subfolder") {
            Ok(vec![DirectoryEntry::file(
                "nested.txt",
                self.nested_content.len() as u64,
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
        let path_str = path.to_str().unwrap_or("");
        let normalized = path_str.replace('/', "\\");

        let content = if normalized.eq_ignore_ascii_case("file1.txt") {
            self.file1_content
        } else if normalized.eq_ignore_ascii_case("subfolder\\nested.txt") {
            self.nested_content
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

#[test]
fn test_live_projfs_virtualization() {
    let pid = std::process::id();
    let root: PathBuf = std::env::temp_dir().join(format!("projfs_test_live_{pid}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("failed to create test directory");

    let provider = InMemoryProvider::new();

    let mut session = match VirtualizationSession::builder(&root, provider).build() {
        Ok(s) => s,
        Err(ProjFsError::FeatureNotEnabled) => {
            eprintln!("Skipping live virtualization test: ProjFS feature not enabled");
            let _ = std::fs::remove_dir_all(&root);
            return;
        }
        Err(err) => {
            let _ = std::fs::remove_dir_all(&root);
            panic!("Failed to start ProjFS session: {err}");
        }
    };

    println!(
        "Virtualization session started at: {:?}",
        session.root_path()
    );

    // 1. Enumerate root directory
    let entries: Vec<_> = std::fs::read_dir(&root)
        .expect("read_dir failed")
        .map(|res| res.unwrap().file_name().to_string_lossy().to_string())
        .collect();

    println!("Root entries: {:?}", entries);
    assert!(
        entries
            .iter()
            .any(|name| name.eq_ignore_ascii_case("file1.txt")),
        "file1.txt should be projected"
    );
    assert!(
        entries
            .iter()
            .any(|name| name.eq_ignore_ascii_case("subfolder")),
        "subfolder should be projected"
    );

    // 2. Read file1.txt content
    let file1_path = root.join("file1.txt");
    let content = std::fs::read_to_string(&file1_path).expect("failed to read file1.txt");
    println!("file1.txt content: '{content}'");
    assert_eq!(content, "Hello from Virtual ProjFS World!");

    // 3. Check metadata
    let meta = std::fs::metadata(&file1_path).expect("failed to get metadata");
    assert_eq!(meta.len(), 32);

    // 4. Enumerate subfolder
    let subfolder_path = root.join("subfolder");
    let sub_entries: Vec<_> = std::fs::read_dir(&subfolder_path)
        .expect("read_dir subfolder failed")
        .map(|res| res.unwrap().file_name().to_string_lossy().to_string())
        .collect();

    println!("Subfolder entries: {:?}", sub_entries);
    assert!(
        sub_entries
            .iter()
            .any(|name| name.eq_ignore_ascii_case("nested.txt")),
        "nested.txt should be in subfolder"
    );

    // 5. Read nested.txt content
    let nested_path = subfolder_path.join("nested.txt");
    let nested_content = std::fs::read_to_string(&nested_path).expect("failed to read nested.txt");
    println!("nested.txt content: '{nested_content}'");
    assert_eq!(nested_content, "Nested file content inside subfolder.");

    // 6. Stop session
    session.stop().expect("failed to stop session");

    // Clean up
    let _ = std::fs::remove_dir_all(&root);
    println!("Test completed successfully!");
}
