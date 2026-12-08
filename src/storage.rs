//! Workspace persistence. Signatures are fixed; the data lives in one JSON file.
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::Workspace;

const DATA_DIR_ENV: &str = "RAPIDPOST_DATA_DIR";
const FILE_NAME: &str = "workspace.json";

/// Sequence number of the next snapshot; numbers follow the order in which snapshots are taken.
static NEXT_SEQ: AtomicU64 = AtomicU64::new(1);
/// Sequence number of the last snapshot written. Writes hold this lock, so they never overlap
/// and a snapshot older than the one on disk is dropped instead of overwriting it.
static LAST_WRITTEN: Mutex<u64> = Mutex::new(0);
/// Set when the workspace file exists but could not be read. Saving is refused meanwhile so
/// that the unreadable file is not replaced by an empty workspace.
static READ_FAILED: AtomicBool = AtomicBool::new(false);

/// `<data_dir>/RapidPost/workspace.json`; overridable via env `RAPIDPOST_DATA_DIR`.
pub fn workspace_path() -> PathBuf {
    let dir = match std::env::var_os(DATA_DIR_ENV) {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("RapidPost"),
    };
    dir.join(FILE_NAME)
}

/// Load the workspace; missing file => Default; corrupt file => backed up and Default.
pub fn load() -> Workspace {
    let path = workspace_path();
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Workspace::default(),
        Err(e) if e.kind() == io::ErrorKind::InvalidData => {
            eprintln!(
                "RapidPost: {} is not valid UTF-8 ({e}); starting with an empty workspace",
                path.display()
            );
            backup_corrupt(&path);
            return Workspace::default();
        }
        Err(e) => {
            // Not moved aside: the file may be fine and only temporarily unreadable.
            eprintln!(
                "RapidPost: cannot read {}: {e}; saving is disabled until it can be read",
                path.display()
            );
            READ_FAILED.store(true, Ordering::SeqCst);
            return Workspace::default();
        }
    };
    match serde_json::from_str::<Workspace>(&text) {
        Ok(ws) => ws,
        Err(e) => {
            eprintln!(
                "RapidPost: {} is corrupt ({e}); starting with an empty workspace",
                path.display()
            );
            backup_corrupt(&path);
            Workspace::default()
        }
    }
}

/// Atomic save (write temp file + rename).
pub fn save(ws: &Workspace) -> Result<(), String> {
    save_seq(ws, NEXT_SEQ.fetch_add(1, Ordering::SeqCst))
}

fn save_seq(ws: &Workspace, seq: u64) -> Result<(), String> {
    let mut last = LAST_WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if READ_FAILED.load(Ordering::SeqCst) {
        return Err("the workspace file could not be read at startup, so it was not overwritten".into());
    }
    if seq < *last {
        return Ok(());
    }
    let path = workspace_path();
    let dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let json = serde_json::to_string_pretty(ws).map_err(|e| format!("Cannot serialize workspace: {e}"))?;

    let tmp = dir.join(format!("{FILE_NAME}.tmp"));
    if let Err(e) = write_synced(&tmp, json.as_bytes()) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Cannot write {}: {e}", tmp.display()));
    }
    if let Err(e) = fs::rename(&tmp, &path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Cannot replace {}: {e}", path.display()));
    }
    // Best effort: persist the directory entry too. Not supported everywhere.
    if let Ok(d) = fs::File::open(&dir) {
        let _ = d.sync_all();
    }
    *last = seq;
    Ok(())
}

/// Async wrapper for use from iced `Task::perform`. The snapshot is numbered when this is
/// called (not when the future runs), so saves land on disk in the order they were requested.
pub fn save_async(ws: Workspace) -> impl std::future::Future<Output = Result<(), String>> {
    let seq = NEXT_SEQ.fetch_add(1, Ordering::SeqCst);
    async move {
        tokio::task::spawn_blocking(move || save_seq(&ws, seq))
            .await
            .map_err(|e| e.to_string())?
    }
}

fn write_synced(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Moves a damaged workspace file aside so that the next save does not overwrite it.
fn backup_corrupt(path: &Path) {
    let dest = corrupt_backup_path(path);
    match fs::rename(path, &dest) {
        Ok(()) => eprintln!("RapidPost: previous workspace kept at {}", dest.display()),
        Err(e) => {
            // The damaged file is still in place; refuse to save over it.
            READ_FAILED.store(true, Ordering::SeqCst);
            eprintln!("RapidPost: could not back up {}: {e}", path.display());
        }
    }
}

fn corrupt_backup_path(path: &Path) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut candidate = dir.join(format!("{FILE_NAME}.corrupt-{ts}"));
    let mut n = 1;
    while candidate.exists() {
        candidate = dir.join(format!("{FILE_NAME}.corrupt-{ts}-{n}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Collection, Environment, HistoryEntry, KeyValue, Request};
    use std::sync::{Mutex, MutexGuard};
    use uuid::Uuid;

    /// Serializes tests that touch the process-wide `RAPIDPOST_DATA_DIR` variable.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    /// Points `RAPIDPOST_DATA_DIR` at a fresh temp directory for the lifetime of the value.
    struct Sandbox {
        dir: PathBuf,
        _guard: MutexGuard<'static, ()>,
    }

    impl Sandbox {
        fn new(tag: &str) -> Self {
            let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let dir = std::env::temp_dir().join(format!("rapidpost-storage-{tag}-{}", Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            std::env::set_var(DATA_DIR_ENV, &dir);
            Sandbox { dir, _guard: guard }
        }

        fn file(&self) -> PathBuf {
            self.dir.join(FILE_NAME)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            std::env::remove_var(DATA_DIR_ENV);
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn sample_workspace() -> Workspace {
        let collection = Collection::new("Shop");
        let env = Environment {
            id: Uuid::new_v4(),
            name: "Dev".into(),
            variables: vec![KeyValue::new("host", "localhost:8080")],
        };
        Workspace {
            active_environment: Some(env.id),
            collections: vec![collection],
            environments: vec![env],
            globals: vec![KeyValue::new("g", "1")],
            history: vec![HistoryEntry {
                id: Uuid::new_v4(),
                timestamp: chrono::Utc::now(),
                request: Request {
                    url: "https://example.com".into(),
                    ..Default::default()
                },
                status: Some(200),
                elapsed_ms: Some(42),
            }],
        }
    }

    #[test]
    fn workspace_path_honours_env_override() {
        let sb = Sandbox::new("path");
        assert_eq!(workspace_path(), sb.dir.join("workspace.json"));
    }

    #[test]
    fn empty_env_value_falls_back_to_default_location() {
        let _sb = Sandbox::new("empty-env");
        std::env::set_var(DATA_DIR_ENV, "");
        let path = workspace_path();
        assert!(path.ends_with("RapidPost/workspace.json"), "{}", path.display());
    }

    #[test]
    fn missing_file_loads_default() {
        let sb = Sandbox::new("missing");
        assert!(!sb.file().exists());
        assert_eq!(load(), Workspace::default());
    }

    #[test]
    fn save_then_load_round_trips() {
        let sb = Sandbox::new("roundtrip");
        let ws = sample_workspace();
        save(&ws).unwrap();
        assert!(sb.file().exists());
        assert_eq!(load(), ws);
    }

    #[test]
    fn save_creates_missing_directories_and_leaves_no_temp_file() {
        let sb = Sandbox::new("nested");
        let nested = sb.dir.join("a").join("b");
        std::env::set_var(DATA_DIR_ENV, &nested);
        let ws = sample_workspace();
        save(&ws).unwrap();
        assert!(nested.join(FILE_NAME).exists());
        assert!(!nested.join(format!("{FILE_NAME}.tmp")).exists());
        assert_eq!(load(), ws);
    }

    #[test]
    fn save_overwrites_previous_contents() {
        let _sb = Sandbox::new("overwrite");
        save(&sample_workspace()).unwrap();
        let second = Workspace {
            globals: vec![KeyValue::new("only", "this")],
            ..Default::default()
        };
        save(&second).unwrap();
        assert_eq!(load(), second);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_default_returned() {
        let sb = Sandbox::new("corrupt");
        fs::write(sb.file(), "{ this is not json").unwrap();
        assert_eq!(load(), Workspace::default());
        assert!(!sb.file().exists(), "corrupt file must be moved away");

        let backups: Vec<String> = fs::read_dir(&sb.dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("workspace.json.corrupt-"))
            .collect();
        assert_eq!(backups.len(), 1, "{backups:?}");
        let kept = fs::read_to_string(sb.dir.join(&backups[0])).unwrap();
        assert_eq!(kept, "{ this is not json");
    }

    #[test]
    fn non_utf8_file_counts_as_corrupt() {
        let sb = Sandbox::new("binary");
        fs::write(sb.file(), [0xff_u8, 0xfe, 0x00, 0x81]).unwrap();
        assert_eq!(load(), Workspace::default());
        assert!(!sb.file().exists());
    }

    #[test]
    fn older_snapshot_finishing_last_does_not_overwrite_newer_one() {
        let sb = Sandbox::new("ordering");
        let mut older = sample_workspace();
        older.globals.push(KeyValue::new("v", "old"));
        let mut newer = sample_workspace();
        newer.globals.push(KeyValue::new("v", "new"));
        let seq_old = NEXT_SEQ.fetch_add(1, Ordering::SeqCst);
        let seq_new = NEXT_SEQ.fetch_add(1, Ordering::SeqCst);
        save_seq(&newer, seq_new).unwrap();
        save_seq(&older, seq_old).unwrap();
        assert_eq!(load(), newer);
        drop(sb);
    }

    #[test]
    fn unreadable_file_is_kept_and_not_overwritten() {
        let sb = Sandbox::new("unreadable");
        fs::create_dir_all(sb.file()).unwrap(); // a directory cannot be read as a file
        assert_eq!(load(), Workspace::default());
        assert!(sb.file().is_dir(), "the unreadable entry must not be moved aside");
        let err = save(&sample_workspace()).unwrap_err();
        assert!(err.contains("not overwritten"), "{err}");
        READ_FAILED.store(false, Ordering::SeqCst);
    }

    #[test]
    fn save_after_corruption_does_not_lose_the_backup() {
        let sb = Sandbox::new("after-corrupt");
        fs::write(sb.file(), "broken").unwrap();
        let _ = load();
        let ws = sample_workspace();
        save(&ws).unwrap();
        assert_eq!(load(), ws);
        let backups = fs::read_dir(&sb.dir)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("workspace.json.corrupt-")
            })
            .count();
        assert_eq!(backups, 1);
    }
}
