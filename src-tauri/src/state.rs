//! État partagé de l'application (`AppState`) : profils, scripts, liaison SSH
//! active (une seule à la fois), empreintes présentées par les serveurs,
//! registre des flux en cours (logs et exécutions de scripts) et registre des
//! transferts de fichiers, chacun identifié par un id pour pouvoir être
//! arrêté proprement.
//!
//! Perte de la liaison : une tâche surveille chaque liaison établie. À la
//! perte, elle passe l'état à `Lost`, appelle une seule fois `on_link_lost`,
//! puis vide les registres de flux et de transferts. Une déconnexion
//! volontaire arrête cette surveillance avant de fermer quoi que ce soit.
//!
//! Ce module ne dépend pas de Tauri : la couche `commands` ne fait que
//! transmettre les appels.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::{oneshot, watch};
use tokio::task::{AbortHandle, JoinHandle, JoinSet};
use ts_rs::TS;
use zeroize::Zeroizing;

use crate::compose::{self, ProjectMemory};
use crate::config::{Profile, ProfileStore};
use crate::docker::ContainerList;
use crate::error::AppError;
use crate::mcp::tools::{LinkSnapshot, LinkState, ProfileRef};
use crate::mcp::{BoxFuture, LinkSource};
use crate::presence::{LinkPhase, PhaseState};
use crate::resources::analysis::{self, AnalysisKind, AnalysisSink};
use crate::resources::monitor::{self, RemoteProbe};
use crate::resources::settings::Thresholds;
use crate::resources::{ResourceHub, ResourceUpdate, UpdateSink};
use crate::scripts::{self, LastRunRecorder, Script, ScriptParser, ScriptStore};
use crate::secrets::Keyring;
use crate::sftp::drop::{
    self as deposit, DropSink, DropStore, DropTarget, ExistingPolicy, ScanProgress, ScanSink,
};
use crate::sftp::fs::SftpFs;
use crate::sftp::transfer::{self, CancelSignal, Progress, ProgressSink};
use crate::ssh::link::{now_millis, LinkTiming, LossCause, LossSignal};
use crate::ssh::{self, host_key, ConnectParams, Connection, Deadline, ServerInfo, StepSink};
use crate::stream::{self, EventSink, LineParser, LogEvent, LogSource};
use crate::{docker, systemd};

/// Intervalle de mesure de la latence.
const LATENCY_INTERVAL: Duration = Duration::from_secs(30);
/// Flux simultanés au maximum (logs et scripts). OpenSSH limite une
/// connexion à 10 canaux par défaut (`MaxSessions`) : il en reste pour la
/// session SFTP, la mesure de latence et les listes.
pub const MAX_STREAMS: usize = 4;
/// Délai d'ouverture d'un flux (canal et envoi de la commande).
const STREAM_OPEN_TIMEOUT: Duration = Duration::from_secs(10);
/// Délai d'arrêt d'un flux : au-delà, sa tâche est abandonnée.
const STREAM_STOP_TIMEOUT: Duration = Duration::from_secs(3);
/// Délai d'annulation d'un transfert (nettoyage du temporaire compris) :
/// au-delà, sa tâche est abandonnée.
const TRANSFER_CANCEL_TIMEOUT: Duration = Duration::from_secs(5);
/// Délai de fermeture de la liaison à la sortie de l'application.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConnectionInfo {
    pub profile_id: String,
    /// Horodatage de la connexion, en millisecondes depuis l'epoch Unix.
    #[ts(type = "number")]
    pub connected_at: u64,
    /// Mesurée toutes les 30 secondes en chronométrant l'ouverture d'un canal
    /// de session (sans commande), refermé aussitôt.
    pub latency_ms: Option<u32>,
}

/// Événement `link-lost` : émis une seule fois par liaison perdue, jamais
/// pour une déconnexion volontaire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LinkLost {
    pub profile_id: String,
    pub cause: LossCause,
    /// Message du serveur ou du système, s'il y en a un.
    pub detail: Option<String>,
    /// Dernière réception de données du serveur (millisecondes depuis l'epoch).
    #[ts(type = "number | null")]
    pub last_received_at: Option<u64>,
    #[ts(type = "number")]
    pub detected_at: u64,
}

/// Destinataire de l'événement `link-lost` (l'émission Tauri, côté `lib.rs`).
pub type LinkLostSink = Arc<dyn Fn(LinkLost) + Send + Sync>;

/// Nom de l'événement émis vers l'interface.
pub const LINK_LOST_EVENT: &str = "link-lost";

struct Active {
    connection: Arc<Connection>,
    profile_id: String,
    connected_at: u64,
    latency: Arc<Mutex<Option<u32>>>,
    latency_task: JoinHandle<()>,
    /// Relevé des ressources du serveur.
    resources_task: JoinHandle<()>,
    /// Numéro de la tentative qui a établi la liaison.
    generation: u64,
    watcher: JoinHandle<()>,
}

impl Active {
    fn info(&self) -> ConnectionInfo {
        ConnectionInfo {
            profile_id: self.profile_id.clone(),
            connected_at: self.connected_at,
            latency_ms: self.latency.lock().ok().and_then(|l| *l),
        }
    }
}

enum Link {
    Idle,
    Connecting {
        attempt: u64,
        profile_id: String,
        abort: AbortHandle,
    },
    Connected(Active),
    /// Liaison perdue, jusqu'à la prochaine connexion ou déconnexion.
    /// `since` : millisecondes depuis l'epoch Unix.
    Lost {
        profile_id: String,
        since: u64,
    },
}

/// Propriétaire exclusif d'un flux : un script, ou un projet compose, n'a
/// qu'une exécution à la fois.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamOwner {
    Script(String),
    Compose(String),
    /// Analyse Docker (`docker_analyze`) : une seule à la fois.
    DockerAnalysis,
}

/// Flux ou transfert en cours : son signal d'arrêt et sa tâche.
struct StreamEntry {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
    owner: Option<StreamOwner>,
}

type StreamRegistry = Arc<Mutex<HashMap<String, StreamEntry>>>;

pub struct AppState {
    profiles: ProfileStore,
    /// Passphrases des profils, sous le service propre à ce build.
    keyring: Keyring,
    /// Sérialise les lectures-modifications du fichier des profils.
    profiles_lock: Mutex<()>,
    /// Partagé avec les tâches d'exécution, qui enregistrent `lastRun`.
    scripts: Arc<ScriptStore>,
    /// Projets compose mémorisés par profil.
    compose_memory: Arc<ProjectMemory>,
    link: Arc<tokio::sync::Mutex<Link>>,
    attempts: AtomicU64,
    on_link_lost: LinkLostSink,
    timing: LinkTiming,
    /// Dernière empreinte présentée par le serveur de chaque profil, lors
    /// d'une connexion refusée. `trust_host_key` n'accepte que celle-ci.
    presented: Mutex<HashMap<String, String>>,
    /// Flux en cours. Un flux terminé de lui-même s'en retire.
    streams: StreamRegistry,
    /// Sérialise les ouvertures de flux, pour respecter `MAX_STREAMS`.
    stream_start: tokio::sync::Mutex<()>,
    /// Transferts en cours. Un transfert terminé s'en retire.
    transfers: StreamRegistry,
    /// Analyses de dépôt en cours et plans gardés pour leurs envois.
    drops: Arc<DropStore>,
    /// Phase de la liaison (« En liaison » ou « Au sol ») et son début,
    /// suivie par la présence Discord.
    phase: Arc<watch::Sender<PhaseState>>,
    /// Ressources du serveur : mode, dernier relevé, alertes, seuils.
    resources: Arc<ResourceHub>,
}

impl AppState {
    /// `keyring_service` : identifiant de l'application, différent pour le
    /// build des tests E2E.
    pub fn new(
        config_dir: &Path,
        keyring_service: &str,
        on_link_lost: LinkLostSink,
        on_resources: UpdateSink,
    ) -> Self {
        Self {
            profiles: ProfileStore::new(config_dir),
            keyring: Keyring::new(keyring_service),
            profiles_lock: Mutex::new(()),
            scripts: Arc::new(ScriptStore::new(config_dir)),
            compose_memory: Arc::new(ProjectMemory::load(config_dir)),
            link: Arc::new(tokio::sync::Mutex::new(Link::Idle)),
            attempts: AtomicU64::new(0),
            on_link_lost,
            timing: LinkTiming::default(),
            presented: Mutex::new(HashMap::new()),
            streams: Arc::new(Mutex::new(HashMap::new())),
            stream_start: tokio::sync::Mutex::new(()),
            transfers: Arc::new(Mutex::new(HashMap::new())),
            drops: Arc::new(DropStore::default()),
            phase: Arc::new(watch::Sender::new(PhaseState {
                phase: LinkPhase::Ground,
                since: now_millis(),
            })),
            resources: Arc::new(ResourceHub::new(config_dir, on_resources)),
        }
    }

    /// Phase de la liaison : « En liaison » de l'établissement à la perte ou
    /// à la déconnexion, « Au sol » sinon (connexion en cours comprise).
    pub fn link_phase(&self) -> watch::Receiver<PhaseState> {
        self.phase.subscribe()
    }

    /// Réglages de détection de la perte, pour les tests (délais courts).
    pub fn with_link_timing(mut self, timing: LinkTiming) -> Self {
        self.timing = timing;
        self
    }

    fn with_profiles<T>(
        &self,
        f: impl FnOnce(&ProfileStore) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let _guard = self
            .profiles_lock
            .lock()
            .map_err(|_| AppError::io("accès aux profils impossible"))?;
        f(&self.profiles)
    }

    // --- Profils -----------------------------------------------------------

    pub fn list_profiles(&self) -> Result<Vec<Profile>, AppError> {
        self.with_profiles(|store| store.list())
    }

    pub fn save_profile(&self, profile: Profile) -> Result<Profile, AppError> {
        self.with_profiles(|store| store.save(profile))
    }

    /// Supprime un profil et sa passphrase. Refusé pour le profil connecté.
    pub async fn delete_profile(&self, id: &str) -> Result<(), AppError> {
        if self.linked_profile().await.as_deref() == Some(id) {
            return Err(AppError::invalid_input(
                "impossible de supprimer le profil de la liaison en cours",
            ));
        }
        self.with_profiles(|store| store.delete(id))?;
        // Profil déjà supprimé : un échec ici laisse seulement des projets
        // orphelins dans le fichier, jamais relus.
        let _ = self.compose_memory.forget_profile(id);
        let _ = self.resources.forget_profile(id);
        if let Ok(mut presented) = self.presented.lock() {
            presented.remove(id);
        }
        let id = id.to_owned();
        let keyring = self.keyring.clone();
        blocking(move || keyring.delete_passphrase(&id)).await
    }

    /// Vérifie localement la passphrase puis la mémorise dans le trousseau.
    pub async fn set_key_passphrase(
        &self,
        profile_id: &str,
        passphrase: Zeroizing<String>,
    ) -> Result<(), AppError> {
        let profile = self.with_profiles(|store| store.get(profile_id))?;
        let key_path = key_path(&profile);
        let id = profile.id.clone();
        let keyring = self.keyring.clone();
        blocking(move || {
            ssh::verify_passphrase(&key_path, &passphrase)?;
            keyring.set_passphrase(&id, &passphrase)
        })
        .await
    }

    /// Mémorise l'empreinte, seulement si c'est celle que le serveur vient de
    /// présenter pour ce profil.
    pub fn trust_host_key(&self, profile_id: &str, fingerprint: &str) -> Result<(), AppError> {
        if !host_key::is_valid_fingerprint(fingerprint) {
            return Err(AppError::invalid_input("empreinte invalide"));
        }
        let mut presented = self
            .presented
            .lock()
            .map_err(|_| AppError::io("accès aux empreintes impossible"))?;
        if presented.get(profile_id).map(String::as_str) != Some(fingerprint) {
            return Err(AppError::invalid_input(
                "cette empreinte n'a pas été présentée par le serveur : relancez la connexion",
            ));
        }
        self.with_profiles(|store| store.set_fingerprint(profile_id, fingerprint))?;
        presented.remove(profile_id);
        Ok(())
    }

    // --- Scripts -------------------------------------------------------------

    pub fn list_scripts(&self) -> Result<Vec<Script>, AppError> {
        self.scripts.list()
    }

    pub fn save_script(&self, script: Script) -> Result<Script, AppError> {
        self.scripts.save(script)
    }

    pub fn delete_script(&self, id: &str) -> Result<(), AppError> {
        self.scripts.delete(id)
    }

    // --- Liaison -------------------------------------------------------------

    async fn linked_profile(&self) -> Option<String> {
        match &*self.link.lock().await {
            Link::Idle | Link::Lost { .. } => None,
            Link::Connecting { profile_id, .. } => Some(profile_id.clone()),
            Link::Connected(active) => Some(active.profile_id.clone()),
        }
    }

    /// Établit la liaison. Une liaison existante est d'abord fermée.
    pub async fn connect(
        &self,
        profile_id: &str,
        passphrase: Option<Zeroizing<String>>,
        on_step: StepSink,
    ) -> Result<ConnectionInfo, AppError> {
        let profile = self.with_profiles(|store| store.get(profile_id))?;
        // Rétablissement d'une liaison perdue : les ressources relevées du
        // même profil sont gardées (`ResourceHub::begin`).
        self.close_link().await;

        let passphrase = match passphrase {
            Some(passphrase) => Some(passphrase),
            None => {
                let id = profile.id.clone();
                let keyring = self.keyring.clone();
                // Trousseau indisponible : on se comporte comme sans passphrase.
                blocking(move || keyring.get_passphrase(&id))
                    .await
                    .unwrap_or(None)
            }
        };
        let params = ConnectParams {
            host: profile.host.clone(),
            port: profile.port,
            user: profile.user.clone(),
            key_path: key_path(&profile),
            expected_fingerprint: profile.host_key_fingerprint.clone(),
            passphrase,
            timing: self.timing,
        };

        let attempt = self.attempts.fetch_add(1, Ordering::SeqCst) + 1;
        let task = {
            let mut link = self.link.lock().await;
            let task = tokio::spawn(ssh::connect(params, on_step));
            *link = Link::Connecting {
                attempt,
                profile_id: profile.id.clone(),
                abort: task.abort_handle(),
            };
            task
        };
        let result = match task.await {
            Ok(result) => result,
            Err(_) => Err(AppError::Cancelled),
        };

        let mut link = self.link.lock().await;
        let still_ours = matches!(&*link, Link::Connecting { attempt: a, .. } if *a == attempt);
        if !still_ours {
            // Interrompue entre-temps : la liaison éventuelle est refermée.
            if let Ok(connection) = result {
                connection.close().await;
            }
            return Err(AppError::Cancelled);
        }

        match result {
            Ok(connection) => {
                self.resources.begin(&profile.id);
                let active = self.start_active(profile.id.clone(), connection, attempt);
                let info = active.info();
                *link = Link::Connected(active);
                set_phase(&self.phase, LinkPhase::Linked);
                Ok(info)
            }
            Err(error) => {
                *link = Link::Idle;
                let presented = match &error {
                    AppError::UnknownHostKey { fingerprint } => Some(fingerprint.clone()),
                    AppError::HostKeyMismatch { received, .. } => Some(received.clone()),
                    _ => None,
                };
                if let (Some(fingerprint), Ok(mut map)) = (presented, self.presented.lock()) {
                    map.insert(profile.id.clone(), fingerprint);
                }
                Err(error)
            }
        }
    }

    /// Ferme la liaison, ou interrompt une connexion en cours. La
    /// surveillance de la perte est arrêtée en premier : une déconnexion
    /// volontaire n'émet jamais `link-lost`. Les flux et les transferts en
    /// cours sont ensuite arrêtés (les temporaires des transferts sont
    /// supprimés tant que la liaison est ouverte). Les ressources relevées
    /// sont oubliées.
    pub async fn disconnect(&self) {
        self.close_link().await;
        self.resources.end();
    }

    async fn close_link(&self) {
        if let Link::Connected(active) = &*self.link.lock().await {
            active.watcher.abort();
        }
        self.drops.clear();
        tokio::join!(self.stop_all_streams(), self.cancel_all_transfers());
        let previous = std::mem::replace(&mut *self.link.lock().await, Link::Idle);
        match previous {
            Link::Idle | Link::Lost { .. } => {}
            Link::Connecting { abort, .. } => abort.abort(),
            Link::Connected(active) => close_active(active).await,
        }
        set_phase(&self.phase, LinkPhase::Ground);
    }

    /// Vue de la liaison pour l'accès pour Claude (`mcp`).
    pub fn link_source(&self) -> Arc<dyn LinkSource> {
        Arc::new(LinkView {
            link: self.link.clone(),
            profiles: self.profiles.clone(),
        })
    }

    /// Liaison active, ou `None`. Une liaison fermée dont la perte n'est pas
    /// encore traitée par sa surveillance est déjà absente.
    pub async fn connection_status(&self) -> Option<ConnectionInfo> {
        match &*self.link.lock().await {
            Link::Connected(active) if !active.connection.is_closed() => Some(active.info()),
            _ => None,
        }
    }

    /// Liaison active, pour une opération distante. Le verrou de la liaison
    /// n'est pas gardé pendant l'opération.
    pub async fn connection(&self) -> Result<Arc<Connection>, AppError> {
        match &*self.link.lock().await {
            Link::Connected(active) => Ok(active.connection.clone()),
            Link::Lost { .. } => Err(AppError::LinkLost),
            _ => Err(AppError::NotConnected),
        }
    }

    /// Exécute une opération distante sur la liaison active. Si elle échoue
    /// parce que la liaison est perdue, l'erreur devient `LinkLost`.
    pub async fn remote<T, Fut>(
        &self,
        operation: impl FnOnce(Arc<Connection>) -> Fut,
    ) -> Result<T, AppError>
    where
        Fut: Future<Output = Result<T, AppError>>,
    {
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        operation(connection)
            .await
            .map_err(|error| probe.map(error))
    }

    /// Relevé de fond dont le résultat garde ses parties illisibles sans
    /// échouer (fichiers compose, versions du serveur). Terminé alors que la
    /// liaison est tombée, il vaut `LinkLost` : ses manques viennent de la
    /// perte, pas du serveur.
    async fn reading<T, Fut>(
        &self,
        operation: impl FnOnce(Arc<Connection>) -> Fut,
    ) -> Result<T, AppError>
    where
        Fut: Future<Output = Result<T, AppError>>,
    {
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        let result = operation(connection).await;
        if probe.is_down() {
            return Err(AppError::LinkLost);
        }
        result
    }

    /// Profil de la liaison établie.
    async fn connected_profile(&self) -> Result<String, AppError> {
        match &*self.link.lock().await {
            Link::Connected(active) => Ok(active.profile_id.clone()),
            Link::Lost { .. } => Err(AppError::LinkLost),
            _ => Err(AppError::NotConnected),
        }
    }

    /// Conteneurs et projets compose (mémorisés pour le profil connecté).
    pub async fn docker_list(&self) -> Result<ContainerList, AppError> {
        let profile = self.connected_profile().await?;
        let memory = self.compose_memory.clone();
        self.remote(|connection| async move { compose::list(&connection, &memory, &profile).await })
            .await
    }

    /// Vérifie le dossier et les fichiers des projets compose (SFTP).
    pub async fn compose_check(&self) -> Result<Vec<compose::ProjectCheck>, AppError> {
        let profile = self.connected_profile().await?;
        let memory = self.compose_memory.clone();
        self.reading(
            |connection| async move { compose::check(connection, &memory, &profile).await },
        )
        .await
    }

    /// Lance une commande compose sur un projet relu sur le serveur. Elle
    /// passe par le registre des flux (limite de 4, une seule par projet),
    /// sans échéance ; sa sortie est horodatée à la réception.
    pub async fn compose_run(
        &self,
        project: &str,
        action: compose::ComposeAction,
        sink: EventSink,
    ) -> Result<compose::ComposeRun, AppError> {
        let profile = self.connected_profile().await?;
        let memory = self.compose_memory.clone();
        let command = self
            .remote(|connection| async move {
                compose::prepare(connection, &memory, &profile, project, action).await
            })
            .await?;
        let run_id = self
            .start_stream(
                &command,
                ScriptParser::new(),
                sink,
                Some(StreamOwner::Compose(project.to_owned())),
            )
            .await?;
        Ok(compose::ComposeRun { run_id, command })
    }

    /// Contenu du GO / NO GO de `down`.
    pub async fn compose_down_info(&self, project: &str) -> Result<compose::DownInfo, AppError> {
        let profile = self.connected_profile().await?;
        let memory = self.compose_memory.clone();
        self.remote(|connection| async move {
            compose::down_info(connection, &memory, &profile, project).await
        })
        .await
    }

    /// Oublie un projet compose descendu du profil connecté.
    pub async fn compose_forget(&self, project: &str) -> Result<(), AppError> {
        let profile = self.connected_profile().await?;
        let memory = self.compose_memory.clone();
        self.remote(|connection| async move {
            compose::forget(&connection, &memory, &profile, project).await
        })
        .await
    }

    pub async fn server_info(&self) -> Result<ServerInfo, AppError> {
        self.reading(|connection| async move { Ok(ssh::server_info(&connection).await) })
            .await
    }

    /// Établie : surveillance de la perte et mesure périodique de la
    /// latence (une mesure immédiate).
    fn start_active(&self, profile_id: String, connection: Connection, generation: u64) -> Active {
        let watcher = tokio::spawn(watch_link(
            LinkWatch {
                link: self.link.clone(),
                streams: self.streams.clone(),
                transfers: self.transfers.clone(),
                drops: self.drops.clone(),
                on_link_lost: self.on_link_lost.clone(),
                phase: self.phase.clone(),
            },
            connection.loss_signal(),
            generation,
        ));
        let connection = Arc::new(connection);
        let resources_task = tokio::spawn(monitor::run(
            self.resources.clone(),
            RemoteProbe::new(connection.clone()),
            profile_id.clone(),
        ));
        let latency = Arc::new(Mutex::new(None));
        let latency_task = {
            let connection = connection.clone();
            let latency = latency.clone();
            tokio::spawn(async move {
                loop {
                    let measured = connection.measure_latency().await.ok();
                    if let Ok(mut slot) = latency.lock() {
                        *slot = measured;
                    }
                    tokio::time::sleep(LATENCY_INTERVAL).await;
                }
            })
        };
        Active {
            connection,
            profile_id,
            connected_at: now_millis(),
            latency,
            latency_task,
            resources_task,
            generation,
            watcher,
        }
    }

    /// Sortie de l'application : flux arrêtés et liaison fermée, en temps
    /// limité.
    pub async fn shutdown(&self) {
        let _ = tokio::time::timeout(SHUTDOWN_TIMEOUT, self.disconnect()).await;
    }

    // --- Ressources du serveur ---------------------------------------------

    /// Écran Ressources affiché et fenêtre visible : relevé complet.
    pub fn resources_watch(&self, foreground: bool) {
        self.resources.set_foreground(foreground);
    }

    /// Dernier relevé de la session (rechargement de l'interface).
    pub fn resources_state(&self) -> Option<ResourceUpdate> {
        self.resources.last()
    }

    pub fn resource_thresholds(&self, profile_id: &str) -> Thresholds {
        self.resources.thresholds(profile_id)
    }

    pub fn save_resource_thresholds(
        &self,
        profile_id: &str,
        thresholds: Thresholds,
    ) -> Result<Thresholds, AppError> {
        self.resources.save_thresholds(profile_id, thresholds)
    }

    pub fn reset_resource_thresholds(&self, profile_id: &str) -> Result<Thresholds, AppError> {
        self.resources.reset_thresholds(profile_id)
    }

    /// Analyse Docker à la demande, par le registre des flux. Renvoie
    /// l'identifiant du flux.
    pub async fn docker_analyze(
        &self,
        kind: AnalysisKind,
        out: AnalysisSink,
    ) -> Result<String, AppError> {
        let connection = self.connection().await?;
        let volume_users = move || {
            let connection = connection.clone();
            async move {
                let output = connection
                    .exec(crate::resources::containers::VOLUME_USERS_COMMAND)
                    .await?;
                Ok(output.stdout_text())
            }
        };
        self.start_stream(
            kind.command(),
            analysis::WholeLines,
            analysis::collector(kind, volume_users, out),
            Some(StreamOwner::DockerAnalysis),
        )
        .await
    }

    // --- Flux ----------------------------------------------------------------

    /// Ouvre le flux de logs d'un conteneur ou d'un service. Les arguments
    /// sont validés et échappés par `docker` et `systemd`.
    pub async fn start_logs(
        &self,
        source: &LogSource,
        tail: u32,
        sink: EventSink,
    ) -> Result<String, AppError> {
        match source {
            LogSource::Docker(id) => {
                let command = docker::logs_command(id, tail)?;
                self.start_stream(&command, docker::DockerLogParser, sink, None)
                    .await
            }
            LogSource::Systemd(unit) => {
                let command = systemd::logs_command(unit, tail)?;
                self.start_stream(&command, systemd::JournalParser, sink, None)
                    .await
            }
        }
    }

    /// Exécute un script dans le shell de connexion de l'utilisateur, avec
    /// sa commande enregistrée à cet instant. `lastRun` est enregistré à la
    /// fin de l'exécution (voir `LastRunRecorder`). Renvoie l'identifiant
    /// du flux.
    pub async fn run_script(&self, id: &str, sink: EventSink) -> Result<String, AppError> {
        let script = self.scripts.get(id)?;
        let command = scripts::run_command(&script.command);
        let recorder = LastRunRecorder::new(self.scripts.clone(), script.id.clone(), now_millis());
        let result = self
            .start_stream(
                &command,
                ScriptParser::new(),
                recorder.wrap(sink),
                Some(StreamOwner::Script(script.id)),
            )
            .await;
        if result.is_err() {
            recorder.disarm();
        }
        result
    }

    /// Lance `command` (enveloppée dans le script de surveillance) et lit sa
    /// sortie avec `parser`. `owner` : script ou projet compose exécuté.
    /// Renvoie l'identifiant du flux.
    pub async fn start_stream(
        &self,
        command: &str,
        parser: impl LineParser,
        sink: EventSink,
        owner: Option<StreamOwner>,
    ) -> Result<String, AppError> {
        let _start = self.stream_start.lock().await;
        if let Some(owner) = &owner {
            let running = lock_streams(&self.streams)
                .values()
                .any(|entry| entry.owner.as_ref() == Some(owner));
            if running {
                return Err(AppError::invalid_input(match owner {
                    StreamOwner::Script(_) => {
                        "ce script est déjà en cours d'exécution : attendez sa fin ou interrompez-le"
                    }
                    StreamOwner::Compose(_) => {
                        "une commande compose est déjà en cours sur ce projet : attendez sa fin ou interrompez-la"
                    }
                    StreamOwner::DockerAnalysis => {
                        "une analyse Docker est déjà en cours : attendez sa fin ou annulez-la"
                    }
                }));
            }
        }
        if self.stream_count() >= MAX_STREAMS {
            return Err(AppError::invalid_input(match owner {
                Some(StreamOwner::Script(_)) => format!(
                    "{MAX_STREAMS} flux déjà ouverts : fermez un onglet de télémétrie pour lancer ce script"
                ),
                Some(StreamOwner::Compose(_)) => format!(
                    "{MAX_STREAMS} flux déjà ouverts : fermez un onglet de télémétrie pour lancer cette commande"
                ),
                Some(StreamOwner::DockerAnalysis) => format!(
                    "{MAX_STREAMS} flux déjà ouverts : fermez un onglet de télémétrie pour lancer l'analyse"
                ),
                None => {
                    format!("{MAX_STREAMS} flux au maximum : fermez-en un avant d'en ouvrir un autre")
                }
            }));
        }
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        let channel = connection
            .open_stream(
                &stream::guarded_command(command),
                Deadline::after(STREAM_OPEN_TIMEOUT),
            )
            .await
            .map_err(|error| probe.map(error))?;
        let sink = without_loss_error(sink, connection.loss_signal());

        let id = uuid::Uuid::new_v4().to_string();
        let (stop, stopped) = oneshot::channel();
        // Verrou tenu jusqu'à l'insertion : la tâche, qui se retire du
        // registre à sa fin, ne peut pas le faire avant d'y figurer.
        let mut streams = lock_streams(&self.streams);
        let task = {
            let registry = self.streams.clone();
            let id = id.clone();
            tokio::spawn(async move {
                stream::run(channel, parser, sink, stopped).await;
                lock_streams(&registry).remove(&id);
            })
        };
        streams.insert(id.clone(), StreamEntry { stop, task, owner });
        Ok(id)
    }

    /// Arrête un flux et attend que la commande distante soit arrêtée (3 s
    /// au plus). Un identifiant inconnu (flux déjà terminé) est ignoré.
    pub async fn stop_stream(&self, id: &str) {
        let entry = lock_streams(&self.streams).remove(id);
        if let Some(entry) = entry {
            stop_entry(entry, STREAM_STOP_TIMEOUT).await;
        }
    }

    pub fn stream_count(&self) -> usize {
        lock_streams(&self.streams).len()
    }

    /// Arrête tous les flux en parallèle.
    pub async fn stop_all_streams(&self) {
        stop_all(&self.streams, STREAM_STOP_TIMEOUT).await;
    }

    // --- Transferts ----------------------------------------------------------

    /// Vérifie puis lance un envoi. Renvoie l'identifiant du transfert.
    pub async fn upload(
        &self,
        local: &str,
        remote: &str,
        overwrite: bool,
        sink: ProgressSink,
    ) -> Result<String, AppError> {
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        let sink = without_loss_ending(sink, connection.loss_signal());
        let fs = SftpFs::shared(connection);
        let upload = transfer::prepare_upload(&*fs, local, remote, overwrite)
            .await
            .map_err(|error| probe.map(error))?;
        Ok(self.spawn_transfer(move |cancel| transfer::run_upload(fs, upload, cancel, sink)))
    }

    /// Vérifie puis lance un téléchargement. Renvoie l'identifiant du transfert.
    pub async fn download(
        &self,
        remote: &str,
        local: &str,
        sink: ProgressSink,
    ) -> Result<String, AppError> {
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        let sink = without_loss_ending(sink, connection.loss_signal());
        let fs = SftpFs::shared(connection);
        let download = transfer::prepare_download(&*fs, remote, local)
            .await
            .map_err(|error| probe.map(error))?;
        Ok(self.spawn_transfer(move |cancel| transfer::run_download(fs, download, cancel, sink)))
    }

    fn spawn_transfer<Fut>(&self, start: impl FnOnce(CancelSignal) -> Fut) -> String
    where
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let id = uuid::Uuid::new_v4().to_string();
        let (stop, stopped) = oneshot::channel();
        // Verrou tenu jusqu'à l'insertion, comme pour les flux.
        let mut transfers = lock_streams(&self.transfers);
        let task = {
            let registry = self.transfers.clone();
            let id = id.clone();
            let run = start(stopped);
            tokio::spawn(async move {
                run.await;
                lock_streams(&registry).remove(&id);
            })
        };
        transfers.insert(
            id.clone(),
            StreamEntry {
                stop,
                task,
                owner: None,
            },
        );
        id
    }

    /// Annule un transfert et attend la fin du nettoyage (5 s au plus). Un
    /// identifiant inconnu (transfert terminé) est ignoré.
    pub async fn cancel_transfer(&self, id: &str) {
        let entry = lock_streams(&self.transfers).remove(id);
        if let Some(entry) = entry {
            stop_entry(entry, TRANSFER_CANCEL_TIMEOUT).await;
        }
    }

    /// Annule tous les transferts en parallèle.
    pub async fn cancel_all_transfers(&self) {
        stop_all(&self.transfers, TRANSFER_CANCEL_TIMEOUT).await;
    }

    // --- Dépôt ---------------------------------------------------------------

    /// Dossier visé par un dépôt : inscriptible ou non, propriétaire, droits.
    pub async fn drop_target(&self, path: String) -> Result<DropTarget, AppError> {
        self.remote(|connection| async move {
            let user = connection.user().to_owned();
            let fs = SftpFs::shared(connection);
            deposit::target(&*fs, &path, &user).await
        })
        .await
    }

    /// Lance l'analyse d'un dépôt ; l'avancement et le plan arrivent par
    /// `sink`. Renvoie l'identifiant de l'analyse.
    pub async fn drop_scan(
        &self,
        local_paths: Vec<String>,
        remote_dir: String,
        sink: ScanSink,
    ) -> Result<String, AppError> {
        let connection = self.connection().await?;
        let probe = LinkProbe::new(&connection);
        let fs = SftpFs::shared(connection);
        let id = uuid::Uuid::new_v4().to_string();
        let cancel = self.drops.start(&id);
        let drops = self.drops.clone();
        let scan_id = id.clone();
        tokio::spawn(async move {
            let outcome = deposit::scan(&fs, local_paths, &remote_dir, cancel, sink.clone()).await;
            let event = match outcome {
                Ok(Some((mut plan, items))) => {
                    plan.scan_id = scan_id.clone();
                    if drops.finish(&scan_id, plan.target.clone(), items) {
                        ScanProgress::Done { plan }
                    } else {
                        ScanProgress::Cancelled
                    }
                }
                Ok(None) => {
                    drops.forget(&scan_id);
                    ScanProgress::Cancelled
                }
                Err(error) => {
                    drops.forget(&scan_id);
                    // Perte de la liaison : `link-lost` en tient lieu.
                    if probe.is_down() {
                        return;
                    }
                    ScanProgress::Error { error }
                }
            };
            sink(event);
        });
        Ok(id)
    }

    /// Arrête une analyse en cours ; elle émet `cancelled`.
    pub fn drop_scan_cancel(&self, scan_id: &str) {
        self.drops.cancel(scan_id);
    }

    /// Oublie le plan d'une analyse.
    pub fn drop_forget(&self, scan_id: &str) {
        self.drops.forget(scan_id);
    }

    /// Lance l'envoi d'un élément d'un dépôt analysé. Renvoie l'identifiant
    /// du transfert (annulable par `cancel_transfer`).
    pub async fn drop_send(
        &self,
        scan_id: &str,
        item: &str,
        existing: ExistingPolicy,
        only: Option<Vec<String>>,
        exclude: Vec<String>,
        sink: DropSink,
    ) -> Result<String, AppError> {
        let connection = self.connection().await?;
        let expired = || AppError::invalid_input("analyse du dépôt expirée : déposez à nouveau");
        let plan = self.drops.plan(scan_id).ok_or_else(expired)?;
        let item = plan.item(item).ok_or_else(expired)?;
        let signal = connection.loss_signal();
        let sink: DropSink = Arc::new(move |event| match event {
            deposit::DropProgress::Error { .. } | deposit::DropProgress::Cancelled { .. }
                if signal.is_lost() =>
            {
                true
            }
            event => sink(event),
        });
        let fs = SftpFs::shared(connection);
        let target = plan.target.clone();
        let selection = deposit::send::Selection {
            only: only.map(|paths| paths.into_iter().collect()),
            exclude: exclude.into_iter().collect(),
        };
        Ok(self.spawn_transfer(move |cancel| {
            deposit::send::run(fs, target, item, existing, selection, cancel, sink)
        }))
    }
}

/// Arrête toutes les tâches d'un registre en parallèle.
async fn stop_all(registry: &StreamRegistry, timeout: Duration) {
    let entries: Vec<StreamEntry> = lock_streams(registry)
        .drain()
        .map(|(_, entry)| entry)
        .collect();
    let mut stopping = JoinSet::new();
    for entry in entries {
        stopping.spawn(stop_entry(entry, timeout));
    }
    while stopping.join_next().await.is_some() {}
}

fn lock_streams(
    registry: &StreamRegistry,
) -> std::sync::MutexGuard<'_, HashMap<String, StreamEntry>> {
    // Un verrou empoisonné ne protège qu'une table : elle reste utilisable.
    registry
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Demande l'arrêt d'un flux ou d'un transfert et attend sa tâche ; au-delà
/// du délai, elle est abandonnée (pour un flux, le script de surveillance
/// termine alors la commande distante à la fermeture du canal).
async fn stop_entry(entry: StreamEntry, timeout: Duration) {
    let StreamEntry { stop, mut task, .. } = entry;
    let _ = stop.send(());
    if tokio::time::timeout(timeout, &mut task).await.is_err() {
        task.abort();
    }
}

fn key_path(profile: &Profile) -> std::path::PathBuf {
    ssh::resolve_key_path(&profile.key_path, std::env::home_dir().as_deref())
}

/// Constate après coup qu'une opération a échoué à cause de la perte de la
/// liaison. La liaison fermée (`is_closed`) couvre le court instant où russh
/// a fermé la session sans avoir encore publié la perte.
struct LinkProbe {
    signal: LossSignal,
    connection: std::sync::Weak<Connection>,
}

impl LinkProbe {
    fn new(connection: &Arc<Connection>) -> Self {
        Self {
            signal: connection.loss_signal(),
            connection: Arc::downgrade(connection),
        }
    }

    fn is_down(&self) -> bool {
        let closed = self
            .connection
            .upgrade()
            .is_none_or(|connection| connection.is_closed());
        self.signal.is_lost() || closed
    }

    fn map(&self, error: AppError) -> AppError {
        if self.is_down() {
            AppError::LinkLost
        } else {
            error
        }
    }
}

/// Un flux coupé par la perte de la liaison ne signale pas sa fin :
/// `link-lost` en tient lieu.
fn without_loss_error(sink: EventSink, signal: LossSignal) -> EventSink {
    Arc::new(move |event| match event {
        LogEvent::Error { .. } if signal.is_lost() => true,
        event => sink(event),
    })
}

/// Idem pour un transfert : ni erreur ni annulation après la perte.
fn without_loss_ending(sink: ProgressSink, signal: LossSignal) -> ProgressSink {
    Arc::new(move |event| match event {
        Progress::Error { .. } | Progress::Cancelled if signal.is_lost() => true,
        event => sink(event),
    })
}

/// Ce dont la surveillance d'une liaison a besoin dans l'état partagé.
struct LinkWatch {
    link: Arc<tokio::sync::Mutex<Link>>,
    streams: StreamRegistry,
    transfers: StreamRegistry,
    drops: Arc<DropStore>,
    on_link_lost: LinkLostSink,
    phase: Arc<watch::Sender<PhaseState>>,
}

/// Liaison vue par les outils de Claude : état et profil, sans détenir le
/// verrou au-delà de la lecture.
struct LinkView {
    link: Arc<tokio::sync::Mutex<Link>>,
    profiles: ProfileStore,
}

impl LinkSource for LinkView {
    fn snapshot(&self) -> BoxFuture<'_, LinkSnapshot> {
        Box::pin(async move {
            let (link, profile_id) = match &*self.link.lock().await {
                Link::Connected(active) if !active.connection.is_closed() => {
                    (LinkState::Connected, Some(active.profile_id.clone()))
                }
                Link::Connected(active) => (
                    LinkState::Lost {
                        since: now_millis(),
                    },
                    Some(active.profile_id.clone()),
                ),
                Link::Lost { profile_id, since } => {
                    (LinkState::Lost { since: *since }, Some(profile_id.clone()))
                }
                Link::Idle | Link::Connecting { .. } => (LinkState::None, None),
            };
            let profile = profile_id
                .and_then(|id| self.profiles.get(&id).ok())
                .map(|p| ProfileRef {
                    id: p.id,
                    name: p.name,
                    user: p.user,
                    host: p.host,
                });
            LinkSnapshot { link, profile }
        })
    }
}

/// Attend la perte de la liaison `generation`. Si elle est toujours la
/// liaison active, la passe à `Lost`, émet l'événement (une fois : le signal
/// n'est publié qu'une fois et l'état ne quitte `Connected` qu'une fois), puis
/// vide les registres. Une déconnexion volontaire interrompt cette tâche.
async fn watch_link(watch: LinkWatch, signal: LossSignal, generation: u64) {
    let loss = signal.lost().await;
    let active = {
        let mut link = watch.link.lock().await;
        let current = matches!(&*link, Link::Connected(active) if active.generation == generation);
        if !current {
            return;
        }
        let lost = Link::Lost {
            profile_id: String::new(),
            since: now_millis(),
        };
        let Link::Connected(active) = std::mem::replace(&mut *link, lost) else {
            return;
        };
        if let Link::Lost { profile_id, .. } = &mut *link {
            profile_id.clone_from(&active.profile_id);
        }
        active
    };
    active.latency_task.abort();
    active.resources_task.abort();
    set_phase(&watch.phase, LinkPhase::Ground);
    (watch.on_link_lost)(LinkLost {
        profile_id: active.profile_id.clone(),
        cause: loss.cause,
        detail: loss.detail,
        last_received_at: loss.last_received_at,
        detected_at: now_millis(),
    });
    drop(active);
    watch.drops.clear();
    tokio::join!(
        stop_all(&watch.streams, STREAM_STOP_TIMEOUT),
        stop_all(&watch.transfers, TRANSFER_CANCEL_TIMEOUT)
    );
}

/// Change la phase ; son début n'est remis à zéro que si elle change.
fn set_phase(sender: &watch::Sender<PhaseState>, phase: LinkPhase) {
    sender.send_if_modified(|current| {
        let changed = current.phase != phase;
        if changed {
            *current = PhaseState {
                phase,
                since: now_millis(),
            };
        }
        changed
    });
}

async fn close_active(active: Active) {
    active.watcher.abort();
    active.latency_task.abort();
    active.resources_task.abort();
    // Tâches abandonnées attendues : elles rendent leurs références à la
    // liaison, qui peut alors être fermée proprement.
    let _ = active.latency_task.await;
    let _ = active.resources_task.await;
    if let Ok(connection) = Arc::try_unwrap(active.connection) {
        connection.close().await;
    }
    // Sinon, la dernière référence fermera la liaison à sa destruction.
}

/// Exécute un appel synchrone (trousseau, déchiffrement de clé) hors du fil
/// asynchrone.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<T, AppError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| AppError::io("opération interrompue"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn connection_info_serializes_in_camel_case() {
        let info = ConnectionInfo {
            profile_id: "p1".into(),
            connected_at: 1_760_000_000_000,
            latency_ms: Some(42),
        };
        assert_eq!(
            serde_json::to_value(info).unwrap(),
            json!({ "profileId": "p1", "connectedAt": 1_760_000_000_000_u64, "latencyMs": 42 })
        );
    }

    #[test]
    fn link_lost_serializes_in_camel_case() {
        let event = LinkLost {
            profile_id: "p1".into(),
            cause: LossCause::Reset,
            detail: None,
            last_received_at: Some(1_000),
            detected_at: 2_000,
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            json!({
                "profileId": "p1", "cause": "reset", "detail": null,
                "lastReceivedAt": 1_000, "detectedAt": 2_000,
            })
        );
    }

    fn state() -> (AppState, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vpsctl-state-{}", uuid::Uuid::new_v4()));
        (
            AppState::new(
                &dir,
                "dev.poutoo.atlas.test",
                Arc::new(|_| {}),
                Arc::new(|_| {}),
            ),
            dir,
        )
    }

    use std::path::PathBuf;

    #[test]
    fn trust_host_key_only_accepts_the_presented_fingerprint() {
        let (state, dir) = state();
        let profile = state
            .save_profile(Profile {
                id: String::new(),
                name: "vps".into(),
                host: "vps.example".into(),
                port: 22,
                user: "deploy".into(),
                key_path: "~/.ssh/id_ed25519".into(),
                host_key_fingerprint: None,
                is_default: false,
            })
            .unwrap();
        let presented = include_str!("../tests/fixtures/host_ed25519.fingerprint");
        let other = include_str!("../tests/fixtures/host_rsa.fingerprint");

        // Rien n'a été présenté : refus.
        assert!(state.trust_host_key(&profile.id, presented).is_err());

        state
            .presented
            .lock()
            .unwrap()
            .insert(profile.id.clone(), presented.to_owned());

        // Format invalide ou autre empreinte : refus.
        assert!(state.trust_host_key(&profile.id, "SHA256:court").is_err());
        assert!(state.trust_host_key(&profile.id, other).is_err());

        // Empreinte présentée : acceptée une seule fois.
        state.trust_host_key(&profile.id, presented).unwrap();
        assert_eq!(
            state.list_profiles().unwrap()[0]
                .host_key_fingerprint
                .as_deref(),
            Some(presented)
        );
        assert!(state.trust_host_key(&profile.id, presented).is_err());

        let _ = std::fs::remove_dir_all(dir);
    }
}
