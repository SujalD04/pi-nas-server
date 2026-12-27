use pi_nas_server::{config::Config, storage::Storage};
use tempfile::TempDir;

#[test]
fn config_defaults_and_math() {
    let cfg = Config::default();
    assert_eq!(cfg.host, "0.0.0.0");
    assert_eq!(cfg.port, 8080);
    assert_eq!(cfg.max_upload_bytes(), 10_240 * 1024 * 1024);
    assert!(cfg.socket_addr().is_ok());
}

#[test]
fn safe_resolve_allows_normal_nested_paths() {
    let tmp = TempDir::new().unwrap();
    let storage = Storage::new(tmp.path(), 1024 * 1024).unwrap();

    let root = storage.safe_resolve("").unwrap();
    assert_eq!(root, storage.root());

    let nested = storage.safe_resolve("photos/2026/img.jpg").unwrap();
    assert!(nested.starts_with(storage.root()));

    let leading_slash = storage.safe_resolve("/docs/readme.md").unwrap();
    assert!(leading_slash.starts_with(storage.root()));
}

#[test]
fn safe_resolve_blocks_traversal_and_null_bytes() {
    let tmp = TempDir::new().unwrap();
    let storage = Storage::new(tmp.path(), 1024 * 1024).unwrap();

    for bad in [
        "../secret",
        "photos/../../etc/passwd",
        "a/b/../../../c",
        "bad\0name.txt",
    ] {
        assert!(
            storage.safe_resolve(bad).is_err(),
            "expected safe_resolve to reject '{bad}'"
        );
    }
}

#[tokio::test]
async fn hidden_temp_part_files_are_excluded_from_listing() {
    let tmp = TempDir::new().unwrap();
    let storage = Storage::new(tmp.path(), 1024 * 1024).unwrap();

    std::fs::write(storage.root().join(".pi-nas-part-abc123"), b"partial").unwrap();
    std::fs::write(storage.root().join("real.txt"), b"complete").unwrap();

    let entries = storage.list_dir("").await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "real.txt");
}

#[test]
fn disk_usage_cache_returns_consistent_stats_within_ttl() {
    let tmp = TempDir::new().unwrap();
    let storage = Storage::new(tmp.path(), 1024 * 1024).unwrap();

    let first = storage.disk_usage().unwrap();
    let second = storage.disk_usage().unwrap();
    assert!(first.total_bytes > 0);
    assert_eq!(first.total_bytes, second.total_bytes);
    assert_eq!(first.root, second.root);
}
