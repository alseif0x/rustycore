// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Private `0700` staging directory management for Dynamic Native `.so` libraries (`#99`).
//!
//! Avoids world-writable `/tmp` (preventing symlink/TOCTOU attacks and `noexec /tmp`
//! failures on hardened hosts), creates staged copies exclusively with
//! `O_CREAT | O_EXCL | O_NOFOLLOW` and mode `0700`, and best-effort prunes stale
//! files left behind by dead PIDs.

#![allow(unsafe_code)]

use std::fmt::Write as _;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::{Error, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::dynamic_native::DynamicNativeError;

/// Optional operator override specifying the private `0700` directory used to
/// stage dynamic native `.so` copies before `dlopen`.
pub(crate) const STAGING_DIR_ENV_VAR: &str = "RUSTYCORE_MODULE_STAGING_DIR";

const STAGING_SUBDIR_NAME: &str = ".rustycore-staging";
const STAGED_FILE_PREFIX: &str = "rustycore-dynmod-";
const STAGED_FILE_SUFFIX: &str = ".so";
const MAX_CREATE_ATTEMPTS: usize = 8;

static STAGED_LIB_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Stage `bytes` into a private `0700` directory with an unpredictable filename
/// using `O_CREAT | O_EXCL | O_NOFOLLOW` and mode `0700`.
pub(crate) fn stage_shared_object(
    source_path: &Path,
    bytes: &[u8],
) -> Result<PathBuf, DynamicNativeError> {
    let env_override = std::env::var_os(STAGING_DIR_ENV_VAR)
        .filter(|val| !val.is_empty())
        .map(PathBuf::from);
    stage_shared_object_in(source_path, bytes, env_override.as_deref())
}

fn stage_shared_object_in(
    source_path: &Path,
    bytes: &[u8],
    staging_dir_override: Option<&Path>,
) -> Result<PathBuf, DynamicNativeError> {
    let staging_dir = resolve_staging_dir(source_path, staging_dir_override)?;
    let _ = prune_stale_staged_files(&staging_dir);

    let pid = std::process::id();
    for _ in 0..MAX_CREATE_ATTEMPTS {
        let seq = STAGED_LIB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let suffix = generate_random_hex(bytes, pid, seq);
        let candidate = staging_dir.join(format!(
            "{STAGED_FILE_PREFIX}{pid}-{seq}-{suffix}{STAGED_FILE_SUFFIX}"
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&candidate)
        {
            Ok(mut file) => {
                if let Err(source) = file
                    .set_permissions(Permissions::from_mode(0o700))
                    .and_then(|()| file.write_all(bytes))
                    .and_then(|()| file.flush())
                {
                    drop(file);
                    let _ = std::fs::remove_file(&candidate);
                    return Err(DynamicNativeError::StageIo {
                        path: candidate,
                        source,
                    });
                }
                return Ok(candidate);
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(DynamicNativeError::StageIo {
                    path: candidate,
                    source,
                });
            }
        }
    }

    Err(DynamicNativeError::StageIo {
        path: staging_dir,
        source: Error::new(
            ErrorKind::AlreadyExists,
            "exhausted attempts to create unique staged shared object",
        ),
    })
}

fn resolve_staging_dir(
    source_path: &Path,
    staging_dir_override: Option<&Path>,
) -> Result<PathBuf, DynamicNativeError> {
    if let Some(dir) = staging_dir_override {
        ensure_private_staging_dir(dir, true).map_err(|source| DynamicNativeError::StageIo {
            path: dir.to_path_buf(),
            source,
        })?;
        return Ok(dir.to_path_buf());
    }

    let mut candidates = Vec::with_capacity(3);
    if let Some(parent) = source_path.parent() {
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if !is_world_writable_dir(parent) {
            candidates.push(parent.join(STAGING_SUBDIR_NAME));
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_RUNTIME_DIR").filter(|val| !val.is_empty()) {
        let xdg_path = PathBuf::from(xdg);
        if !is_world_writable_dir(&xdg_path) {
            candidates.push(xdg_path.join("rustycore-module-staging"));
        }
    }
    if let Ok(cwd) = std::env::current_dir()
        && !is_world_writable_dir(&cwd)
    {
        candidates.push(cwd.join(STAGING_SUBDIR_NAME));
    }

    let mut first_error: Option<(PathBuf, Error)> = None;
    for candidate in candidates {
        match ensure_private_staging_dir(&candidate, false) {
            Ok(()) => return Ok(candidate),
            Err(err) => {
                if first_error.is_none() {
                    first_error = Some((candidate, err));
                }
            }
        }
    }

    let (path, source) = first_error.unwrap_or_else(|| {
        (
            source_path.to_path_buf(),
            Error::new(
                ErrorKind::PermissionDenied,
                "no private non-world-writable staging directory available; set RUSTYCORE_MODULE_STAGING_DIR",
            ),
        )
    });
    Err(DynamicNativeError::StageIo { path, source })
}

fn is_world_writable_dir(dir: &Path) -> bool {
    std::fs::metadata(dir).is_ok_and(|meta| (meta.mode() & 0o002) != 0)
}

/// Create (if absent) and verify a private `0700` staging directory owned by
/// the current effective UID, rejecting symlinks and group/world permissions.
pub(crate) fn ensure_private_staging_dir(dir: &Path, create_parents: bool) -> std::io::Result<()> {
    if create_parents
        && let Some(parent) = dir.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }

    match DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }

    let meta = std::fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "staging directory must not be a symlink",
        ));
    }
    if !meta.is_dir() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "staging path exists and is not a directory",
        ));
    }
    // SAFETY: `geteuid` is always safe and returns the process's effective UID.
    let euid = unsafe { libc::geteuid() };
    if meta.uid() != euid {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "staging directory is not owned by the current effective user",
        ));
    }
    let mode = meta.mode() & 0o7777;
    if (mode & 0o077) != 0 || (mode & 0o1000) != 0 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "staging directory must not grant group/other permissions or sticky bit",
        ));
    }
    if (mode & 0o700) != 0o700 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "staging directory must grant owner rwx (0700) permissions",
        ));
    }
    Ok(())
}

/// Best-effort cleanup of stale staged `.so` files left behind by dead PIDs.
/// Never removes files belonging to the current process or any live PID.
pub(crate) fn prune_stale_staged_files(staging_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(staging_dir) else {
        return 0;
    };
    let self_pid = std::process::id();
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(pid) = parse_staged_file_pid(name) else {
            continue;
        };
        if pid == self_pid || !is_pid_dead(pid) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn parse_staged_file_pid(file_name: &str) -> Option<u32> {
    let rest = file_name
        .strip_prefix(STAGED_FILE_PREFIX)?
        .strip_suffix(STAGED_FILE_SUFFIX)?;
    let (pid_str, _) = rest.split_once('-')?;
    let pid = pid_str.parse::<u32>().ok()?;
    (pid > 0).then_some(pid)
}

fn is_pid_dead(pid: u32) -> bool {
    let Ok(raw_pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    if raw_pid <= 0 {
        return false;
    }
    // SAFETY: `kill(pid, 0)` probes process existence without sending any signal.
    let rc = unsafe { libc::kill(raw_pid, 0) };
    if rc == 0 {
        return false;
    }
    Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

fn generate_random_hex(bytes: &[u8], pid: u32, seq: u64) -> String {
    let mut entropy = [0u8; 16];
    let got_urandom = File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut entropy))
        .is_ok();
    if !got_urandom {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0u128, |d| d.as_nanos());
        let mut h1: u64 = 0xcbf2_9ce4_8422_2325 ^ u64::from(pid) ^ seq;
        let mut h2: u64 = (nanos as u64) ^ ((nanos >> 64) as u64) ^ 0x9e37_79b9_7f4a_7c15;
        for &byte in bytes.iter().take(4096) {
            h1 ^= u64::from(byte);
            h1 = h1.wrapping_mul(0x0100_0000_01b3);
            h2 = h2.rotate_left(13) ^ h1;
        }
        entropy[..8].copy_from_slice(&h1.to_le_bytes());
        entropy[8..].copy_from_slice(&h2.to_le_bytes());
    }
    let mut hex = String::with_capacity(32);
    for byte in entropy {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_root(label: &str) -> PathBuf {
        let seq = STAGED_LIB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "rustycore-staging-unit-{label}-{}-{seq}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        DirBuilder::new()
            .mode(0o700)
            .create(&dir)
            .expect("create private test root");
        dir
    }

    #[test]
    fn stage_shared_object_creates_private_0700_dir_and_file_next_to_source() {
        let root = test_root("private-dir");
        let source_path = root.join("libdemo.so");
        let payload = b"fake-elf-payload-bytes";

        let staged = stage_shared_object_in(&source_path, payload, None).expect("stage ok");
        let expected_dir = root.join(STAGING_SUBDIR_NAME);
        assert_eq!(staged.parent(), Some(expected_dir.as_path()));
        assert_ne!(staged.parent(), Some(std::env::temp_dir().as_path()));

        let dir_meta = std::fs::symlink_metadata(&expected_dir).expect("dir metadata");
        assert!(dir_meta.is_dir());
        assert_eq!(dir_meta.mode() & 0o777, 0o700);

        let file_meta = std::fs::symlink_metadata(&staged).expect("file metadata");
        assert!(file_meta.is_file());
        assert_eq!(file_meta.mode() & 0o777, 0o700);
        assert_eq!(std::fs::read(&staged).expect("read staged"), payload);

        // Two sequential stages must produce distinct randomized filenames.
        let staged_second =
            stage_shared_object_in(&source_path, payload, None).expect("second stage ok");
        assert_ne!(staged, staged_second);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ensure_private_staging_dir_rejects_symlinks_and_loose_permissions() {
        let root = test_root("reject-insecure");

        let loose_dir = root.join("loose");
        DirBuilder::new()
            .mode(0o755)
            .create(&loose_dir)
            .expect("create loose dir");
        std::fs::set_permissions(&loose_dir, Permissions::from_mode(0o755)).expect("chmod 0755");
        let loose_err = ensure_private_staging_dir(&loose_dir, false)
            .expect_err("0755 staging dir must be rejected");
        assert_eq!(loose_err.kind(), ErrorKind::PermissionDenied);

        let target_dir = root.join("real-target");
        DirBuilder::new()
            .mode(0o700)
            .create(&target_dir)
            .expect("create real target");
        let symlink_dir = root.join("symlink-stage");
        std::os::unix::fs::symlink(&target_dir, &symlink_dir).expect("create symlink");
        let symlink_err = ensure_private_staging_dir(&symlink_dir, false)
            .expect_err("symlink staging dir must be rejected");
        assert_eq!(symlink_err.kind(), ErrorKind::PermissionDenied);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_stale_staged_files_removes_dead_pid_and_preserves_live_pid() {
        let root = test_root("prune-stale");
        let staging_dir = root.join(STAGING_SUBDIR_NAME);
        ensure_private_staging_dir(&staging_dir, false).expect("create staging dir");

        let live_file = staging_dir.join(format!(
            "{STAGED_FILE_PREFIX}{}-1-abcdef0123456789{STAGED_FILE_SUFFIX}",
            std::process::id()
        ));
        std::fs::write(&live_file, b"live").expect("write live file");

        // Find a guaranteed-dead high PID to simulate a crashed previous server process.
        let dead_pid = (4_000_000u32..4_194_300u32)
            .rev()
            .find(|&pid| is_pid_dead(pid))
            .expect("find an unused PID for stale cleanup test");
        let stale_file = staging_dir.join(format!(
            "{STAGED_FILE_PREFIX}{dead_pid}-1-0123456789abcdef{STAGED_FILE_SUFFIX}"
        ));
        std::fs::write(&stale_file, b"stale").expect("write stale file");

        let removed = prune_stale_staged_files(&staging_dir);
        assert_eq!(removed, 1);
        assert!(!stale_file.exists(), "dead-PID staged file must be pruned");
        assert!(live_file.exists(), "live-PID staged file must be preserved");

        let _ = std::fs::remove_dir_all(&root);
    }
}
