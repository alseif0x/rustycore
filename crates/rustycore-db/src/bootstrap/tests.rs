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
    assert_eq!(
        manifest.artifacts[0]
            .archive_members
            .get("world")
            .map(Vec::as_slice),
        Some(["TDB_full_world_343.24081_2024_08_17.sql".to_owned()].as_slice())
    );
    assert_eq!(
        manifest.artifacts[0]
            .archive_members
            .get("hotfixes")
            .map(Vec::as_slice),
        Some(["TDB_full_hotfixes_343.24081_2024_08_17.sql".to_owned()].as_slice())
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
        archive_members: BTreeMap::new(),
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

#[test]
fn multi_db_archive_member_selection_isolates_world_and_hotfixes() {
    let mut members = BTreeMap::new();
    members.insert(
        "world".to_owned(),
        vec!["TDB_full_world_343.24081_2024_08_17.sql".to_owned()],
    );
    members.insert(
        "hotfixes".to_owned(),
        vec!["TDB_full_hotfixes_*.sql".to_owned()],
    );

    let artifact = PinnedBaselineArtifact {
        id: "tdb_full".to_owned(),
        filename: "TDB_full_343.24081_2024_08_17.7z".to_owned(),
        url: "https://example.invalid/TDB_full.7z".to_owned(),
        size_bytes: 1024,
        sha256: "a".repeat(64),
        databases: vec!["world".to_owned(), "hotfixes".to_owned()],
        archive_members: members,
        description: "multi-db archive".to_owned(),
    };

    let extracted = vec![
        PathBuf::from("/tmp/extract/TDB_full_hotfixes_343.24081_2024_08_17.sql"),
        PathBuf::from("/tmp/extract/TDB_full_world_343.24081_2024_08_17.sql"),
    ];

    let world_files =
        select_archive_sql_members_for_database(&artifact, DatabaseKind::World, &extracted)
            .expect("world member resolves");
    assert_eq!(
        world_files,
        vec![PathBuf::from(
            "/tmp/extract/TDB_full_world_343.24081_2024_08_17.sql"
        )]
    );

    let hotfix_files =
        select_archive_sql_members_for_database(&artifact, DatabaseKind::Hotfixes, &extracted)
            .expect("hotfixes wildcard resolves");
    assert_eq!(
        hotfix_files,
        vec![PathBuf::from(
            "/tmp/extract/TDB_full_hotfixes_343.24081_2024_08_17.sql"
        )]
    );

    // Multi-DB archive without explicit archive_members fails closed (never cross-contaminates).
    let mut unmapped = artifact;
    unmapped.archive_members.clear();
    assert!(
        select_archive_sql_members_for_database(&unmapped, DatabaseKind::World, &extracted)
            .is_err()
    );
    assert!(
        select_archive_sql_members_for_database(&unmapped, DatabaseKind::Hotfixes, &extracted)
            .is_err()
    );

    // Single-DB archive with no archive_members keeps backward compatibility.
    let single_db = PinnedBaselineArtifact {
        id: "single".to_owned(),
        filename: "world_only.7z".to_owned(),
        url: "https://example.invalid/world_only.7z".to_owned(),
        size_bytes: 512,
        sha256: "b".repeat(64),
        databases: vec!["world".to_owned()],
        archive_members: BTreeMap::new(),
        description: "single-db archive".to_owned(),
    };
    let single_extracted = vec![PathBuf::from("/tmp/extract/world.sql")];
    assert_eq!(
        select_archive_sql_members_for_database(&single_db, DatabaseKind::World, &single_extracted)
            .unwrap(),
        single_extracted
    );
}

#[test]
fn manifest_validation_rejects_multi_db_7z_without_archive_members() {
    let manifest = BaselineManifest {
        format: 1,
        baseline_id: "TEST".to_owned(),
        expected_world_version: "TDB 343.24081".to_owned(),
        expected_cache_id: 24081,
        provenance: "test".to_owned(),
        license: "GPL-2.0-only".to_owned(),
        release_page: "https://example.invalid/release".to_owned(),
        artifacts: vec![PinnedBaselineArtifact {
            id: "multi".to_owned(),
            filename: "TDB_full.7z".to_owned(),
            url: "https://example.invalid/TDB_full.7z".to_owned(),
            size_bytes: 123,
            sha256: "c".repeat(64),
            databases: vec!["world".to_owned(), "hotfixes".to_owned()],
            archive_members: BTreeMap::new(),
            description: "missing members".to_owned(),
        }],
    };
    assert!(manifest.validate().is_err());
}

#[test]
fn split_bootstrap_sql_handles_comments_backticks_lock_tables_and_delimiters() {
    let script = concat!(
        "\u{feff}-- Header comment; ignored\n",
        "# Hash comment with ; semicolon\n",
        "/* Multi-line\n",
        "   block comment; must not split */\n",
        "/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;\n",
        "LOCK TABLES `my;table` WRITE;\n",
        "INSERT INTO `my;table` (`col``1`) VALUES ('a;b\\'c''d#e--f/*g*/'); # trailing hash\n",
        "UNLOCK TABLES; -- trailing dash comment\n",
        "DELIMITER ;;\n",
        "CREATE PROCEDURE `p`()\n",
        "BEGIN\n",
        "  SELECT 1;\n",
        "  SELECT 2;\n",
        "END;;\n",
        "DELIMITER ;\n",
        "SELECT /* inline; comment */ 42;\n",
        "SELECT/*no_space;comment*/7;\n",
        "/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;\n",
    );

    let statements = split_bootstrap_sql(script);
    assert_eq!(
        statements,
        vec![
            "/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */",
            "LOCK TABLES `my;table` WRITE",
            "INSERT INTO `my;table` (`col``1`) VALUES ('a;b\\'c''d#e--f/*g*/')",
            "UNLOCK TABLES",
            "CREATE PROCEDURE `p`()\nBEGIN\n  SELECT 1;\n  SELECT 2;\nEND",
            "SELECT  42",
            "SELECT 7",
            "/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */",
        ]
    );
}

#[test]
fn escape_mysql_ident_escapes_backticks_and_rejects_empty_or_nul() {
    assert_eq!(escape_mysql_ident("qa_world").unwrap(), "`qa_world`");
    assert_eq!(
        escape_mysql_ident("realm`1;DROP").unwrap(),
        "`realm``1;DROP`"
    );
    assert!(escape_mysql_ident("").is_err());
    assert!(escape_mysql_ident("bad\0name").is_err());
}
