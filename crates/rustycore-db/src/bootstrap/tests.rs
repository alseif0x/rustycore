// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[test]
fn checked_in_baseline_manifest_is_valid_and_pinned() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../database/baseline-manifest.toml");
    let manifest = BaselineManifest::load(&path).expect("checked-in baseline manifest valid");
    assert_eq!(manifest.baseline_id, "TDB343.24081");
    assert_eq!(manifest.expected_cache_id, 24081);
    assert_eq!(manifest.artifacts.len(), 1);
    assert_eq!(manifest.artifacts[0].size_bytes, 84_836_093);
    assert_eq!(
        manifest.artifacts[0].sha256,
        "147c053d35d06b73af1d91c3053d0f199a7f583c138b414f459fb4a362b8765e"
    );
}

#[test]
fn offline_cache_verification_accepts_exact_match_and_rejects_missing_size_and_sha_mismatch() {
    let dir = std::env::temp_dir().join(format!(
        "rustycore_bootstrap_cache_test_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let payload = b"SELECT 1;\n";
    let file_path = dir.join("fixture.sql");
    fs::write(&file_path, payload).unwrap();
    let sha = sha256_file(&file_path).unwrap();

    let artifact = PinnedBaselineArtifact {
        id: "fixture".to_owned(),
        filename: "fixture.sql".to_owned(),
        url: "https://example.invalid/fixture.sql".to_owned(),
        size_bytes: payload.len() as u64,
        sha256: sha.clone(),
        databases: vec!["auth".to_owned()],
        description: "fixture".to_owned(),
    };

    // Exact match passes.
    let ok = verify_cached_artifact(&dir, &artifact).unwrap();
    assert_eq!(ok.status, CacheArtifactStatus::Verified);

    // Wrong checksum fails closed.
    let mut bad_sha = artifact.clone();
    bad_sha.sha256 = "0".repeat(64);
    assert_eq!(
        verify_cached_artifact(&dir, &bad_sha).unwrap().status,
        CacheArtifactStatus::ChecksumMismatch
    );

    // Wrong size fails closed.
    let mut bad_size = artifact.clone();
    bad_size.size_bytes += 1;
    assert_eq!(
        verify_cached_artifact(&dir, &bad_size).unwrap().status,
        CacheArtifactStatus::SizeMismatch
    );

    // Missing file fails closed.
    let mut missing = artifact;
    missing.filename = "absent.sql".to_owned();
    assert_eq!(
        verify_cached_artifact(&dir, &missing).unwrap().status,
        CacheArtifactStatus::Missing
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remote_host_detection_distinguishes_loopback_from_remote_targets() {
    assert!(!is_remote_host("127.0.0.1"));
    assert!(!is_remote_host("::1"));
    assert!(!is_remote_host("localhost"));
    assert!(!is_remote_host("."));
    assert!(is_remote_host("203.0.113.50"));
    assert!(is_remote_host("db.example.com"));
}
