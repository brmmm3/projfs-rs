#[cfg(test)]
mod tests {
    use std::cmp::Ordering;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use projfs_rs::helpers::{
        does_name_contain_wildcards, file_name_compare, file_name_match, is_projfs_feature_enabled,
        is_volume_ntfs,
    };
    use projfs_rs::types::{
        DirectoryEntry, FileAttributes, FileTimes, Guid, NotificationMask, PlaceholderInfo,
    };

    #[test]
    fn test_file_times_conversion() {
        let now = SystemTime::now();
        let ticks = FileTimes::to_filetime(Some(now));
        assert!(ticks > 0);

        let recovered = FileTimes::from_filetime(ticks).expect("valid time");
        let diff = if now > recovered {
            now.duration_since(recovered).unwrap()
        } else {
            recovered.duration_since(now).unwrap()
        };
        // Should be accurate within 1 microsecond (10 ticks)
        assert!(diff < Duration::from_micros(1));

        assert_eq!(FileTimes::to_filetime(None), 0);
        assert_eq!(FileTimes::from_filetime(0), None);
        assert_eq!(FileTimes::from_filetime(-1), None);
    }

    #[test]
    fn test_file_times_unix_epoch() {
        let ticks = FileTimes::to_filetime(Some(UNIX_EPOCH));
        // Windows epoch to Unix epoch is exactly 116,444,736,000,000,000 ticks
        assert_eq!(ticks, 116_444_736_000_000_000);

        let recovered = FileTimes::from_filetime(ticks).unwrap();
        assert_eq!(recovered, UNIX_EPOCH);
    }

    #[test]
    fn test_file_attributes_bitwise() {
        let attrs = FileAttributes::READONLY | FileAttributes::HIDDEN;
        assert!(attrs.is_readonly());
        assert!(attrs.is_hidden());
        assert!(!attrs.is_directory());
        assert!(attrs.contains(FileAttributes::READONLY));
        assert!(attrs.contains(FileAttributes::HIDDEN));
        assert!(!attrs.contains(FileAttributes::DIRECTORY));

        let dir = FileAttributes::DIRECTORY;
        assert!(dir.is_directory());
        assert!(!dir.is_readonly());
    }

    #[test]
    fn test_notification_mask() {
        let mask = NotificationMask::FILE_OPENED | NotificationMask::PRE_DELETE;
        assert!(mask.contains(NotificationMask::FILE_OPENED));
        assert!(mask.contains(NotificationMask::PRE_DELETE));
        assert!(!mask.contains(NotificationMask::FILE_RENAMED));

        assert!(NotificationMask::ALL.contains(NotificationMask::FILE_OPENED));
        assert!(NotificationMask::ALL.contains(NotificationMask::PRE_CONVERT_TO_FULL));
    }

    #[test]
    fn test_guid_display_and_parse() {
        let guid = Guid::new_random().expect("guid generation");
        let s = guid.to_string();
        assert_eq!(s.len(), 36);
        assert_eq!(&s[8..9], "-");
        assert_eq!(&s[13..14], "-");
        assert_eq!(&s[18..19], "-");
        assert_eq!(&s[23..24], "-");

        let zero = Guid::zeroed();
        assert_eq!(
            zero.to_string(),
            "00000000-0000-0000-0000-000000000000".to_string()
        );
    }

    #[test]
    fn test_directory_entry_and_placeholder_info() {
        let entry =
            DirectoryEntry::file("test.txt", 1024).with_attributes(FileAttributes::READONLY);
        assert_eq!(entry.name, "test.txt");
        assert!(!entry.is_directory);
        assert_eq!(entry.file_size, 1024);
        assert!(entry.file_attributes.is_readonly());

        let placeholder: PlaceholderInfo = (&entry).into();
        assert!(!placeholder.is_directory);
        assert_eq!(placeholder.file_size, 1024);
        assert!(placeholder.file_attributes.is_readonly());

        let dir_entry = DirectoryEntry::directory("my_dir");
        assert!(dir_entry.is_directory);
        assert_eq!(dir_entry.file_size, 0);
        assert!(dir_entry.file_attributes.is_directory());
    }

    #[test]
    fn test_file_name_match() {
        assert!(file_name_match("readme.txt", "*"));
        assert!(file_name_match("readme.txt", "*.txt"));
        assert!(file_name_match("readme.txt", "read*"));
        assert!(file_name_match("readme.txt", "r?adme.txt"));
        assert!(!file_name_match("readme.txt", "*.doc"));
        assert!(!file_name_match("readme.txt", "foo*"));
        // Case-insensitivity in Windows ProjFS
        assert!(file_name_match("README.TXT", "*.txt"));
    }

    #[test]
    fn test_file_name_compare() {
        assert_eq!(file_name_compare("a.txt", "a.txt"), Ordering::Equal);
        // Windows filenames compare case-insensitively
        assert_eq!(file_name_compare("a.txt", "A.TXT"), Ordering::Equal);
        assert_eq!(file_name_compare("a.txt", "b.txt"), Ordering::Less);
        assert_eq!(file_name_compare("z.txt", "a.txt"), Ordering::Greater);
    }

    #[test]
    fn test_does_name_contain_wildcards() {
        assert!(does_name_contain_wildcards("*.txt"));
        assert!(does_name_contain_wildcards("foo?.txt"));
        assert!(!does_name_contain_wildcards("plain_file.txt"));
    }

    #[test]
    fn test_environment_checks() {
        let enabled = is_projfs_feature_enabled();
        println!("is_projfs_feature_enabled: {enabled}");

        let temp_dir = std::env::temp_dir();
        let is_ntfs = is_volume_ntfs(&temp_dir);
        println!("is_volume_ntfs(temp_dir): {:?}", is_ntfs);
        if let Ok(ntfs) = is_ntfs {
            assert!(ntfs, "Temporary directory should be on an NTFS volume");
        }
    }
}
