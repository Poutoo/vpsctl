//! Commandes Tauri : accès pour Claude.

use tauri::State;

use crate::error::AppError;
use crate::mcp::journal::JournalEntry;
use crate::mcp::settings::{McpSettings, ServiceFamilies};
use crate::mcp::{self, McpHub, McpInstall, McpStatus};

#[tauri::command]
pub fn mcp_status(hub: State<'_, McpHub>) -> McpStatus {
    hub.status()
}

/// Asynchrone : l'ouverture du canal a lieu dans le runtime tokio.
#[tauri::command]
pub async fn mcp_set_enabled(hub: State<'_, McpHub>, enabled: bool) -> Result<McpStatus, AppError> {
    hub.set_enabled(enabled)
}

#[tauri::command]
pub async fn mcp_retry(hub: State<'_, McpHub>) -> Result<McpStatus, AppError> {
    Ok(hub.retry())
}

#[tauri::command]
pub fn mcp_settings(hub: State<'_, McpHub>) -> McpSettings {
    hub.settings()
}

#[tauri::command]
pub fn mcp_set_exposed(
    hub: State<'_, McpHub>,
    profile_id: String,
    exposed: bool,
) -> Result<McpSettings, AppError> {
    hub.set_exposed(&profile_id, exposed)
}

#[tauri::command]
pub fn mcp_set_folders(
    hub: State<'_, McpHub>,
    profile_id: String,
    folders: Vec<String>,
) -> Result<McpSettings, AppError> {
    hub.set_folders(&profile_id, &folders)
}

#[tauri::command]
pub fn mcp_set_services(
    hub: State<'_, McpHub>,
    profile_id: String,
    services: ServiceFamilies,
) -> Result<McpSettings, AppError> {
    hub.set_services(&profile_id, services)
}

#[tauri::command]
pub fn mcp_install() -> McpInstall {
    mcp::install_info(
        mcp::locate_program().as_deref(),
        std::env::var_os("APPIMAGE").is_some(),
    )
}

#[tauri::command]
pub fn mcp_journal(hub: State<'_, McpHub>) -> Vec<JournalEntry> {
    hub.journal()
}

#[tauri::command]
pub fn mcp_journal_clear(hub: State<'_, McpHub>) -> Result<(), AppError> {
    hub.clear_journal()
}
