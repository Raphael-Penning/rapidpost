//! Workspace persistence. IMPLEMENTED BY WORKER — signatures are fixed.
use std::path::PathBuf;

use crate::model::Workspace;

/// `<data_dir>/RapidPost/workspace.json`; overridable via env `RAPIDPOST_DATA_DIR`.
pub fn workspace_path() -> PathBuf {
    todo!()
}

/// Load the workspace; missing file => Default; corrupt file => backed up and Default.
pub fn load() -> Workspace {
    todo!()
}

/// Atomic save (write temp file + rename).
pub fn save(_ws: &Workspace) -> Result<(), String> {
    todo!()
}

/// Async wrapper for use from iced `Task::perform`.
pub async fn save_async(ws: Workspace) -> Result<(), String> {
    tokio::task::spawn_blocking(move || save(&ws)).await.map_err(|e| e.to_string())?
}
