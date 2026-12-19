//! Point d'entrée Tauri 2 : enregistrement des commandes et de l'état.

pub mod background;
pub mod commands;
pub mod compose;
pub mod config;
pub mod docker;
pub mod editor;
pub mod error;
pub mod mcp;
pub mod preferences;
pub mod presence;
pub mod resources;
pub mod run_state;
pub mod scripts;
pub mod secrets;
pub mod sftp;
#[cfg(test)]
mod shared_cases;
pub mod ssh;
pub mod state;
pub mod stream;
pub mod systemd;

use std::sync::Arc;

use tauri::webview::PageLoadEvent;
use tauri::{Emitter, Manager, RunEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Fenêtres de sélection de fichiers (envoi, téléchargement) et
        // « Afficher » dans l'explorateur local.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let handle = app.handle().clone();
            let on_link_lost: state::LinkLostSink = Arc::new(move |event| {
                let _ = handle.emit(state::LINK_LOST_EVENT, event);
            });
            let handle = app.handle().clone();
            let on_resources: resources::UpdateSink = Arc::new(move |update| {
                let _ = handle.emit(resources::UPDATE_EVENT, update);
            });
            let state = state::AppState::new(
                &config_dir,
                &app.config().identifier,
                on_link_lost,
                on_resources,
            );
            let preferences = preferences::PreferenceStore::load(&config_dir);

            // Présence Discord : uniquement dans l'application installée
            // (build release, hors `tauri dev`).
            let release = !tauri::is_dev() && !cfg!(debug_assertions);
            let handle = app.handle().clone();
            let (presence, task) = presence::Presence::new(
                presence::availability(release, presence::CLIENT_ID),
                preferences.get().discord_presence,
                state.link_phase(),
                ssh::link::now_millis(),
                presence::LocalDiscord,
                Arc::new(move |status| {
                    let _ = handle.emit(presence::STATUS_EVENT, status);
                }),
            );
            tauri::async_runtime::spawn(task);

            // Accès pour Claude : canal local ouvert si l'accès est activé.
            let (on_status, on_journal) = (app.handle().clone(), app.handle().clone());
            let mcp = mcp::McpHub::new(
                &config_dir,
                &app.package_info().version.to_string(),
                state.link_source(),
                Arc::new(move |status| {
                    let _ = on_status.emit(mcp::STATUS_EVENT, status);
                }),
                Arc::new(move |entry| {
                    let _ = on_journal.emit(mcp::JOURNAL_EVENT, entry);
                }),
            );
            let starter = mcp.clone();
            tauri::async_runtime::spawn(async move { starter.apply() });

            app.manage(state);
            app.manage(mcp);
            app.manage(preferences);
            app.manage(presence);
            Ok(())
        })
        // Page (re)chargée : les canaux de l'ancienne page sont morts, mais
        // leur envoi ne signale pas toujours d'erreur. Leurs flux sont
        // arrêtés pour ne pas occuper la liaison, et leurs transferts annulés
        // (plus personne ne les suit).
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                let app = webview.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = app.try_state::<state::AppState>() {
                        tokio::join!(state.stop_all_streams(), state.cancel_all_transfers());
                    }
                });
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::connection::list_profiles,
            commands::connection::save_profile,
            commands::connection::delete_profile,
            commands::connection::set_key_passphrase,
            commands::connection::trust_host_key,
            commands::connection::connect,
            commands::connection::disconnect,
            commands::connection::connection_status,
            commands::connection::server_info,
            commands::docker::docker_list,
            commands::docker::docker_action,
            commands::docker::docker_remove,
            commands::compose::compose_check,
            commands::compose::compose_run,
            commands::compose::compose_stop,
            commands::compose::compose_down_info,
            commands::compose::compose_forget,
            commands::systemd::services_list,
            commands::systemd::service_action,
            commands::systemd::service_unit_preview,
            commands::systemd::service_create,
            commands::systemd::service_delete_info,
            commands::systemd::service_delete,
            commands::systemd::service_set_startup,
            commands::systemd::user_linger,
            commands::logs::logs_start,
            commands::logs::logs_stop,
            commands::scripts::scripts_list,
            commands::scripts::scripts_save,
            commands::scripts::scripts_delete,
            commands::scripts::script_run,
            commands::scripts::script_stop,
            commands::files::home_dir,
            commands::files::list_dir,
            commands::files::create_file,
            commands::files::create_dir,
            commands::files::rename,
            commands::files::dir_summary,
            commands::files::delete_path,
            commands::files::upload,
            commands::files::download,
            commands::files::transfer_cancel,
            commands::drop::drop_target,
            commands::drop::drop_scan,
            commands::drop::drop_scan_cancel,
            commands::drop::drop_send,
            commands::drop::drop_forget,
            commands::editor::file_open,
            commands::editor::file_save,
            commands::editor::authorized_keys_check,
            commands::preferences::preferences_get,
            commands::preferences::preferences_set_dimming,
            commands::preferences::preferences_set_original_colors,
            commands::preferences::background_choose,
            commands::preferences::background_pending_image,
            commands::preferences::background_commit,
            commands::preferences::background_discard,
            commands::preferences::background_image,
            commands::preferences::background_reset,
            commands::preferences::background_lost_at_startup,
            commands::presence::presence_status,
            commands::presence::presence_set_enabled,
            commands::presence::presence_retry,
            commands::resources::resources_watch,
            commands::resources::resources_state,
            commands::resources::resource_thresholds_get,
            commands::resources::resource_thresholds_save,
            commands::resources::resource_thresholds_reset,
            commands::resources::docker_analyze,
            commands::resources::docker_analyze_stop,
            commands::mcp::mcp_status,
            commands::mcp::mcp_set_enabled,
            commands::mcp::mcp_retry,
            commands::mcp::mcp_settings,
            commands::mcp::mcp_set_exposed,
            commands::mcp::mcp_set_folders,
            commands::mcp::mcp_set_services,
            commands::mcp::mcp_install,
            commands::mcp::mcp_journal,
            commands::mcp::mcp_journal_clear,
        ])
        .build(tauri::generate_context!())
        .expect("error while running tauri application")
        .run(|app, event| {
            // Fermeture de l'application : les flux sont arrêtés (aucun
            // processus ne reste sur le serveur), la liaison fermée et
            // l'activité Discord effacée.
            if let RunEvent::Exit = event {
                if let Some(mcp) = app.try_state::<mcp::McpHub>() {
                    mcp.shutdown();
                }
                if let (Some(state), Some(presence)) = (
                    app.try_state::<state::AppState>(),
                    app.try_state::<presence::Presence>(),
                ) {
                    tauri::async_runtime::block_on(async {
                        tokio::join!(state.shutdown(), presence.shutdown());
                    });
                }
            }
        });
}
