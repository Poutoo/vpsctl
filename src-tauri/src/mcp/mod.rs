//! Accès pour Claude : canal local ouvert tant que l'accès est activé,
//! relais `atlas-mcp` reliés, exécution et journal des appels d'outils.
//! Voir `docs/04-contrat-commandes.md`, « Accès pour Claude (MCP) ».

pub mod journal;
pub mod settings;
pub mod tools;

use std::collections::BTreeMap;
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use atlas_mcp::channel::{self, Listener};
use atlas_mcp::messages;
use atlas_mcp::protocol::{encode, ClientInfo, LineReader, ToAtlas, ToRelay, PROTOCOL};
use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::task::{JoinHandle, JoinSet};
use ts_rs::TS;

use crate::error::AppError;
use crate::ssh::link::now_millis;
use journal::{arguments_text, Journal, JournalEntry, JournalOutcome};
use settings::{McpSettings, ServiceFamilies, SettingsStore};
use tools::{LinkSnapshot, Outcome};

pub const STATUS_EVENT: &str = "mcp-status";
pub const JOURNAL_EVENT: &str = "mcp-journal";
const MAX_RELAYS: usize = 8;
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const UNKNOWN_CLIENT: &str = "Client inconnu";
const TOOL_NAME_MAX: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum McpState {
    Disabled,
    Waiting,
    Connected,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct McpClient {
    pub name: String,
    pub version: String,
    /// Millisecondes depuis l'epoch Unix.
    #[ts(type = "number")]
    pub since: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct McpStatus {
    pub state: McpState,
    pub clients: Vec<McpClient>,
    /// Cause de `unavailable`.
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct McpInstall {
    pub program: Option<String>,
    pub app_image: bool,
    pub claude_code: Option<String>,
    pub claude_desktop: Option<String>,
}

pub type StatusSink = Arc<dyn Fn(McpStatus) + Send + Sync>;
pub type JournalSink = Arc<dyn Fn(JournalEntry) + Send + Sync>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// État de la liaison SSH vu par les outils (fourni par `AppState`).
pub trait LinkSource: Send + Sync + 'static {
    fn snapshot(&self) -> BoxFuture<'_, LinkSnapshot>;
}

struct Shared {
    settings: SettingsStore,
    journal: Journal,
    link: Arc<dyn LinkSource>,
    version: String,
    clients: Mutex<BTreeMap<u64, McpClient>>,
    next_client: AtomicU64,
    /// Cause de l'échec d'ouverture du canal.
    unavailable: Mutex<Option<String>>,
    on_status: StatusSink,
    on_journal: JournalSink,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Shared {
    fn status(&self) -> McpStatus {
        let clients: Vec<McpClient> = locked(&self.clients).values().cloned().collect();
        let message = locked(&self.unavailable).clone();
        let state = if !self.settings.get().enabled {
            McpState::Disabled
        } else if message.is_some() {
            McpState::Unavailable
        } else if clients.is_empty() {
            McpState::Waiting
        } else {
            McpState::Connected
        };
        McpStatus {
            state,
            clients,
            message,
        }
    }

    fn emit_status(&self) {
        (self.on_status)(self.status());
    }

    /// Relais enregistré, ou `None` au-delà de `MAX_RELAYS`.
    fn register(&self, client: Option<ClientInfo>) -> Option<u64> {
        let id = {
            let mut clients = locked(&self.clients);
            if clients.len() >= MAX_RELAYS {
                return None;
            }
            let id = self.next_client.fetch_add(1, Ordering::SeqCst);
            clients.insert(id, client_entry(client, now_millis()));
            id
        };
        self.emit_status();
        Some(id)
    }

    fn rename(&self, id: u64, client: ClientInfo) {
        if let Some(entry) = locked(&self.clients).get_mut(&id) {
            *entry = client_entry(Some(client), entry.since);
        }
        self.emit_status();
    }

    fn unregister(&self, id: u64) {
        locked(&self.clients).remove(&id);
        self.emit_status();
    }

    fn client_name(&self, id: u64) -> String {
        locked(&self.clients)
            .get(&id)
            .map_or_else(|| UNKNOWN_CLIENT.to_string(), |client| client.name.clone())
    }

    /// Exécute un appel, le journalise et prépare la réponse au relais.
    async fn call(&self, client: u64, id: u64, tool: &str, arguments: &Value) -> ToRelay {
        let started = Instant::now();
        let tool = clean(tool, TOOL_NAME_MAX);
        let snapshot = self.link.snapshot().await;
        let outcome = tools::execute(
            &tool,
            arguments,
            &snapshot,
            &self.settings.get(),
            &self.version,
        );
        let (reply, result, detail) = match outcome {
            Outcome::Ok(content) => (ToRelay::success(id, content), JournalOutcome::Ok, None),
            Outcome::Refused(message) => (
                ToRelay::failure(id, message.clone()),
                JournalOutcome::Refused,
                Some(message),
            ),
            Outcome::Error(message) => (
                ToRelay::failure(id, message.clone()),
                JournalOutcome::Error,
                Some(message),
            ),
        };
        let entry = JournalEntry {
            at: now_millis(),
            client: self.client_name(client),
            profile_id: snapshot.profile.as_ref().map(|p| p.id.clone()),
            profile_name: snapshot.profile.as_ref().map(|p| p.name.clone()),
            tool,
            arguments: arguments_text(arguments),
            outcome: result,
            detail,
            duration_ms: started.elapsed().as_millis() as u64,
        };
        let _ = self.journal.append(&entry);
        (self.on_journal)(entry);
        reply
    }
}

fn client_entry(client: Option<ClientInfo>, since: u64) -> McpClient {
    match client.map(|c| c.sanitized()).filter(|c| !c.name.is_empty()) {
        Some(client) => McpClient {
            name: client.name,
            version: client.version,
            since,
        },
        None => McpClient {
            name: UNKNOWN_CLIENT.into(),
            version: String::new(),
            since,
        },
    }
}

fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

/// Accès pour Claude, partagé entre les commandes (clonable).
#[derive(Clone)]
pub struct McpHub {
    shared: Arc<Shared>,
    server: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl McpHub {
    pub fn new(
        config_dir: &Path,
        version: &str,
        link: Arc<dyn LinkSource>,
        on_status: StatusSink,
        on_journal: JournalSink,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                settings: SettingsStore::load(config_dir),
                journal: Journal::open(config_dir, now_millis()),
                link,
                version: version.to_string(),
                clients: Mutex::new(BTreeMap::new()),
                next_client: AtomicU64::new(1),
                unavailable: Mutex::new(None),
                on_status,
                on_journal,
            }),
            server: Arc::new(Mutex::new(None)),
        }
    }

    /// Ouvre ou ferme le canal selon les réglages. À appeler dans le
    /// runtime tokio.
    pub fn apply(&self) {
        let enabled = self.shared.settings.get().enabled;
        let mut server = locked(&self.server);
        if enabled {
            if server.is_none() {
                match Listener::bind() {
                    Ok(listener) => {
                        *locked(&self.shared.unavailable) = None;
                        *server = Some(tokio::spawn(serve(listener, self.shared.clone())));
                    }
                    Err(error) => *locked(&self.shared.unavailable) = Some(bind_message(&error)),
                }
            }
        } else {
            // Les tâches des relais, arrêtées avec le canal, se retirent
            // elles-mêmes de la liste des clients.
            if let Some(task) = server.take() {
                task.abort();
            }
            *locked(&self.shared.unavailable) = None;
        }
        drop(server);
        self.shared.emit_status();
    }

    pub fn status(&self) -> McpStatus {
        self.shared.status()
    }

    pub fn settings(&self) -> McpSettings {
        self.shared.settings.get()
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<McpStatus, AppError> {
        self.shared.settings.set_enabled(enabled)?;
        self.apply();
        Ok(self.status())
    }

    pub fn retry(&self) -> McpStatus {
        self.apply();
        self.status()
    }

    pub fn set_exposed(&self, profile_id: &str, exposed: bool) -> Result<McpSettings, AppError> {
        self.shared.settings.set_exposed(profile_id, exposed)
    }

    pub fn set_folders(
        &self,
        profile_id: &str,
        folders: &[String],
    ) -> Result<McpSettings, AppError> {
        self.shared.settings.set_folders(profile_id, folders)
    }

    pub fn set_services(
        &self,
        profile_id: &str,
        services: ServiceFamilies,
    ) -> Result<McpSettings, AppError> {
        self.shared.settings.set_services(profile_id, services)
    }

    pub fn forget_profile(&self, profile_id: &str) -> Result<McpSettings, AppError> {
        self.shared.settings.forget_profile(profile_id)
    }

    pub fn journal(&self) -> Vec<JournalEntry> {
        self.shared.journal.entries()
    }

    pub fn clear_journal(&self) -> Result<(), AppError> {
        self.shared.journal.clear()
    }

    /// Fermeture d'Atlas : canal fermé, relais coupés.
    pub fn shutdown(&self) {
        if let Some(task) = locked(&self.server).take() {
            task.abort();
        }
    }
}

fn bind_message(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::AddrInUse => channel::IN_USE.to_string(),
        io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied if error.get_ref().is_some() => {
            error.to_string()
        }
        _ => format!("Le canal local n'a pas pu être ouvert : {error}"),
    }
}

/// Accepte les relais tant que le canal est ouvert. Arrêter cette tâche
/// ferme le canal et arrête les tâches des relais (`JoinSet`).
async fn serve(mut listener: Listener, shared: Arc<Shared>) {
    let mut relays = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => match accepted {
                Ok(stream) => {
                    relays.spawn(relay(stream, shared.clone()));
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
            },
            Some(_) = relays.join_next(), if !relays.is_empty() => {}
        }
    }
}

/// Retire le relais de la liste à la fin de sa tâche, arrêt compris.
struct Registration {
    shared: Arc<Shared>,
    id: u64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.shared.unregister(self.id);
    }
}

async fn send<W: AsyncWrite + Unpin>(writer: &mut W, message: &ToRelay) -> io::Result<()> {
    writer.write_all(&encode(message)).await
}

async fn relay<S>(stream: S, shared: Arc<Shared>)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
{
    let (read, mut writer) = tokio::io::split(stream);
    let mut reader = LineReader::new(read);
    let client = match tokio::time::timeout(HELLO_TIMEOUT, reader.next::<ToAtlas>()).await {
        Ok(Ok(Some(ToAtlas::Hello { protocol, client }))) if protocol == PROTOCOL => client,
        Ok(Ok(Some(ToAtlas::Hello { .. }))) => {
            let message = messages::PROTOCOL_MISMATCH.to_string();
            let _ = send(&mut writer, &ToRelay::Refused { message }).await;
            return;
        }
        _ => return,
    };
    let Some(id) = shared.register(client) else {
        let message = messages::TOO_MANY_RELAYS.to_string();
        let _ = send(&mut writer, &ToRelay::Refused { message }).await;
        return;
    };
    let _registration = Registration {
        shared: shared.clone(),
        id,
    };
    let welcome = ToRelay::Welcome {
        atlas: shared.version.clone(),
    };
    if send(&mut writer, &welcome).await.is_err() {
        return;
    }
    while let Ok(Some(message)) = reader.next::<ToAtlas>().await {
        match message {
            ToAtlas::Hello { .. } => {}
            ToAtlas::Client { client } => shared.rename(id, client),
            ToAtlas::Call {
                id: call,
                tool,
                arguments,
            } => {
                let reply = shared.call(id, call, &tool, &arguments).await;
                if send(&mut writer, &reply).await.is_err() {
                    break;
                }
            }
        }
    }
}

const PROGRAM: &str = if cfg!(windows) {
    "atlas-mcp.exe"
} else {
    "atlas-mcp"
};

/// `atlas-mcp` installé à côté de l'exécutable d'Atlas.
pub fn locate_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let program = exe.parent()?.join(PROGRAM);
    program.is_file().then_some(program)
}

/// Commande Claude Code et extrait Claude Desktop pour `program`.
pub fn install_info(program: Option<&Path>, app_image: bool) -> McpInstall {
    let program = program.map(|p| p.display().to_string());
    McpInstall {
        claude_code: program
            .as_ref()
            .map(|p| format!("claude mcp add --scope user atlas -- \"{p}\"")),
        claude_desktop: program.as_ref().map(|p| {
            serde_json::to_string_pretty(&json!({ "mcpServers": { "atlas": { "command": p } } }))
                .expect("JSON")
        }),
        program,
        app_image,
    }
}

#[cfg(test)]
mod tests;
