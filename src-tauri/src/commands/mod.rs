//! Commandes `#[tauri::command]` : adaptateurs très fins qui récupèrent l'état,
//! appellent un module métier et renvoient le résultat. Aucune logique propre.

pub mod compose;
pub mod connection;
pub mod docker;
pub mod drop;
pub mod editor;
pub mod files;
pub mod logs;
pub mod mcp;
pub mod preferences;
pub mod presence;
pub mod resources;
pub mod scripts;
pub mod systemd;
