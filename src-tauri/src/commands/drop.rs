//! Commandes Tauri : dépôt de fichiers et de dossiers du poste (SFTP).

use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::State;

use crate::error::AppError;
use crate::sftp::drop::{
    DropProgress, DropSink, DropTarget, ExistingPolicy, ScanProgress, ScanSink,
};
use crate::state::AppState;

#[tauri::command]
pub async fn drop_target(state: State<'_, AppState>, path: String) -> Result<DropTarget, AppError> {
    state.drop_target(path).await
}

#[tauri::command]
pub async fn drop_scan(
    state: State<'_, AppState>,
    local_paths: Vec<String>,
    remote_dir: String,
    on_progress: Channel<ScanProgress>,
) -> Result<String, AppError> {
    let sink: ScanSink = Arc::new(move |event| on_progress.send(event).is_ok());
    state.drop_scan(local_paths, remote_dir, sink).await
}

#[tauri::command]
pub fn drop_scan_cancel(state: State<'_, AppState>, scan_id: String) {
    state.drop_scan_cancel(&scan_id);
}

#[tauri::command]
pub async fn drop_send(
    state: State<'_, AppState>,
    scan_id: String,
    item: String,
    existing: ExistingPolicy,
    only: Option<Vec<String>>,
    exclude: Vec<String>,
    on_progress: Channel<DropProgress>,
) -> Result<String, AppError> {
    let sink: DropSink = Arc::new(move |event| on_progress.send(event).is_ok());
    state
        .drop_send(&scan_id, &item, existing, only, exclude, sink)
        .await
}

#[tauri::command]
pub fn drop_forget(state: State<'_, AppState>, scan_id: String) {
    state.drop_forget(&scan_id);
}
