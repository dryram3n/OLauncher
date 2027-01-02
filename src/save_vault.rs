//! Content-addressed local Save-Game Vault with SHA-256 deduplication and verified restore.
//!
//! Safety guarantees:
//! - Validates save dirs against protected system/user/library roots and rejects symlinks/reparse points.
//! - Caps each snapshot at 256 MB and 5,000 files.
//! - Refuses snapshots or restores while the target game is running.
//! - Restore verifies every blob SHA-256 FIRST, takes an automatic pre-restore safety snapshot,
//!   and only then writes live save files back.

use crate::cleanup::is_safe_to_delete;
use crate::storage::{now_epoch, read_json, write_json_atomic};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const MAX_SNAPSHOT_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_SNAPSHOT_FILES: usize = 5000;
pub const AUTO_SNAPSHOT_FLUSH_DELAY_SECS: u64 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultFileEntry {
    pub rel_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultSnapshot {
    pub id: String,
    pub label: String,
    pub created_epoch: u64,
    pub total_bytes: u64,
    pub file_count: usize,
    pub files: Vec<VaultFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameVaultManifest {
    pub game_id: String,
    pub save_dir: String,
    pub snapshots: Vec<VaultSnapshot>,
}

pub fn vault_root(data_dir: &Path) -> PathBuf {
    data_dir.join("save_vault")
}

fn blobs_dir(data_dir: &Path) -> PathBuf {
    vault_root(data_dir).join("blobs")
}

fn manifest_path(data_dir: &Path, game_id: &str) -> PathBuf {
    let safe = crate::storage::sanitize_filename(game_id);
    vault_root(data_dir)
        .join("manifests")
        .join(format!("{safe}.json"))
}

pub fn load_manifest(data_dir: &Path, game_id: &str) -> GameVaultManifest {
    read_json(&manifest_path(data_dir, game_id)).unwrap_or_else(|| GameVaultManifest {
        game_id: game_id.to_string(),
        ..Default::default()
    })
}

pub fn save_manifest(data_dir: &Path, manifest: &GameVaultManifest) -> Result<(), String> {
    write_json_atomic(&manifest_path(data_dir, &manifest.game_id), manifest)
}

pub fn total_vault_bytes(data_dir: &Path) -> u64 {
    let dir = blobs_dir(data_dir);
    if !dir.is_dir() {
        return 0;
    }
    WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok().map(|m| m.len()))
        .sum()
}

fn is_reparse_or_symlink(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

pub fn validate_save_dir(save_dir: &Path, olauncher_root: &Path) -> Result<(), String> {
    if !save_dir.is_absolute() {
        return Err("Save directory must be an absolute path.".to_string());
    }
    if !save_dir.is_dir() {
        return Err(format!("Save directory does not exist: {}", save_dir.display()));
    }
    if is_reparse_or_symlink(save_dir) {
        return Err("Save directory cannot be a symlink or junction.".to_string());
    }
    if !is_safe_to_delete(save_dir, olauncher_root) {
        return Err("Refusing to use a protected system, user, or library container as a save folder.".to_string());
    }
    Ok(())
}

fn hash_file_sha256(path: &Path) -> Result<(String, u64), String> {
    let mut file = fs::File::open(path).map_err(|e| format!("Failed opening {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Failed reading {}: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        total = total.saturating_add(n as u64);
        if total > MAX_SNAPSHOT_BYTES {
            return Err("Save folder exceeds 256 MB snapshot limit.".to_string());
        }
        hasher.update(&buf[..n]);
    }
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Ok((hex, total))
}

fn write_blob_if_missing(data_dir: &Path, src: &Path, sha256: &str) -> Result<(), String> {
    let dir = blobs_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("Failed creating vault blobs dir: {e}"))?;
    let dest = dir.join(sha256);
    if dest.is_file() {
        return Ok(());
    }
    let tmp = dir.join(format!("{sha256}.tmp"));
    fs::copy(src, &tmp).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed storing blob {sha256}: {e}")
    })?;
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed committing blob {sha256}: {e}")
    })?;
    Ok(())
}

pub fn create_snapshot(
    data_dir: &Path,
    olauncher_root: &Path,
    game_id: &str,
    save_dir: &Path,
    label: &str,
    is_game_running: bool,
    sync_dir: Option<&Path>,
) -> Result<VaultSnapshot, String> {
    if is_game_running {
        return Err("Cannot snapshot saves while the game is running.".to_string());
    }
    validate_save_dir(save_dir, olauncher_root)?;

    let mut entries: BTreeMap<String, VaultFileEntry> = BTreeMap::new();
    let mut total_bytes = 0u64;

    for entry in WalkDir::new(save_dir).follow_links(false) {
        let entry = entry.map_err(|e| format!("Error scanning save directory: {e}"))?;
        let p = entry.path();
        if p == save_dir {
            continue;
        }
        if is_reparse_or_symlink(p) {
            return Err(format!(
                "Aborted snapshot: save directory contains a symlink or junction ({}).",
                p.display()
            ));
        }
        if !entry.file_type().is_file() {
            continue;
        }
        if entries.len() >= MAX_SNAPSHOT_FILES {
            return Err("Save folder exceeds 5,000-file snapshot limit.".to_string());
        }
        let rel = p
            .strip_prefix(save_dir)
            .map_err(|_| "Failed computing relative save path.".to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains("..") {
            return Err("Unsafe relative path in save directory.".to_string());
        }
        let (sha, size) = hash_file_sha256(p)?;
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_SNAPSHOT_BYTES {
            return Err("Save folder exceeds 256 MB snapshot limit.".to_string());
        }
        write_blob_if_missing(data_dir, p, &sha)?;
        if let Some(sdir) = sync_dir
            && sdir.is_dir()
        {
            let _ = write_blob_if_missing(sdir, p, &sha);
        }
        entries.insert(
            rel.clone(),
            VaultFileEntry {
                rel_path: rel,
                sha256: sha,
                size_bytes: size,
            },
        );
    }

    let ts = now_epoch();
    static SNAP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let seq = SNAP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let snap = VaultSnapshot {
        id: format!("snap_{ts}_{}_{}", entries.len(), seq),
        label: label.trim().to_string(),
        created_epoch: ts,
        total_bytes,
        file_count: entries.len(),
        files: entries.into_values().collect(),
    };

    let mut manifest = load_manifest(data_dir, game_id);
    manifest.game_id = game_id.to_string();
    manifest.save_dir = save_dir.to_string_lossy().to_string();
    manifest.snapshots.insert(0, snap.clone());
    // Retain up to 25 snapshots per game
    manifest.snapshots.truncate(25);
    save_manifest(data_dir, &manifest)?;
    if let Some(sdir) = sync_dir
        && sdir.is_dir()
    {
        let _ = save_manifest(sdir, &manifest);
    }
    Ok(snap)
}

pub fn verify_snapshot(data_dir: &Path, snap: &VaultSnapshot) -> Result<(), String> {
    let dir = blobs_dir(data_dir);
    for f in &snap.files {
        let bp = dir.join(&f.sha256);
        if !bp.is_file() {
            return Err(format!("Missing vault blob for {} ({}).", f.rel_path, f.sha256));
        }
        let (actual, _) = hash_file_sha256(&bp)?;
        if !actual.eq_ignore_ascii_case(&f.sha256) {
            return Err(format!(
                "Corrupt vault blob for {}: expected {}, got {actual}.",
                f.rel_path, f.sha256
            ));
        }
    }
    Ok(())
}

/// Restore a snapshot safely:
/// 1. Refuse while running.
/// 2. Validate destination save dir.
/// 3. Verify EVERY blob SHA-256 BEFORE touching any live file.
/// 4. Take an automatic pre-restore safety snapshot of current live files.
/// 5. Atomically copy verified blobs into place.
pub fn restore_snapshot(
    data_dir: &Path,
    olauncher_root: &Path,
    game_id: &str,
    snapshot_id: &str,
    is_game_running: bool,
) -> Result<VaultSnapshot, String> {
    if is_game_running {
        return Err("Cannot restore saves while the game is running.".to_string());
    }
    let manifest = load_manifest(data_dir, game_id);
    let save_dir = PathBuf::from(&manifest.save_dir);
    validate_save_dir(&save_dir, olauncher_root)?;
    let snap = manifest
        .snapshots
        .iter()
        .find(|s| s.id == snapshot_id)
        .cloned()
        .ok_or_else(|| "Snapshot not found in vault manifest.".to_string())?;

    // Mandatory step 1: verify all blobs before touching live saves.
    verify_snapshot(data_dir, &snap)?;

    // Mandatory step 2: create automatic pre-restore safety snapshot.
    let safety = create_snapshot(
        data_dir,
        olauncher_root,
        game_id,
        &save_dir,
        "Pre-Restore Safety Backup",
        false,
        None,
    )?;

    // Mandatory step 3: restore verified blobs atomically.
    let dir = blobs_dir(data_dir);
    for f in &snap.files {
        if f.rel_path.contains("..") || Path::new(&f.rel_path).is_absolute() {
            return Err(format!("Blocked unsafe path in snapshot: {}", f.rel_path));
        }
        let target = save_dir.join(f.rel_path.replace('/', "\\"));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating save subfolder: {e}"))?;
        }
        let tmp = target.with_extension("ol_restore_tmp");
        let blob = dir.join(&f.sha256);
        fs::copy(&blob, &tmp).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Failed restoring {}: {e}", f.rel_path)
        })?;
        fs::rename(&tmp, &target).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Failed replacing {}: {e}", f.rel_path)
        })?;
    }
    Ok(safety)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn vault_dedup_verify_safety_backup_and_tamper_reject() {
        let td = tempdir().unwrap();
        let data = td.path().join("data");
        let ol = td.path().join("olauncher_app");
        let save = td.path().join("MyCoolGameSaves");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&ol).unwrap();
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("slot1.sav"), b"save_v1").unwrap();

        // Blocks protected Windows root
        assert!(validate_save_dir(Path::new(r"C:\Windows"), &ol).is_err());

        // Blocks snapshot while game is running
        assert!(create_snapshot(&data, &ol, "g1", &save, "run", true, None).is_err());

        let snap1 = create_snapshot(&data, &ol, "g1", &save, "Initial", false, None).unwrap();
        assert_eq!(snap1.file_count, 1);

        // Mutate live save and restore: creates pre-restore safety snapshot first
        fs::write(save.join("slot1.sav"), b"save_v2").unwrap();
        let safety = restore_snapshot(&data, &ol, "g1", &snap1.id, false).unwrap();
        assert_eq!(safety.label, "Pre-Restore Safety Backup");
        assert_eq!(fs::read(save.join("slot1.sav")).unwrap(), b"save_v1");

        // Tamper with blob and verify restore rejects BEFORE overwriting live save
        let blob = blobs_dir(&data).join(&snap1.files[0].sha256);
        fs::write(&blob, b"CORRUPTED").unwrap();
        fs::write(save.join("slot1.sav"), b"save_v3_keep_me").unwrap();
        assert!(restore_snapshot(&data, &ol, "g1", &snap1.id, false).is_err());
        assert_eq!(fs::read(save.join("slot1.sav")).unwrap(), b"save_v3_keep_me");
    }
}
