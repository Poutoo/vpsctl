//! Envoi d'un élément déposé : dossiers créés d'abord (parents d'abord),
//! puis fichiers, `PARALLEL_FILES` à la fois, chacun par l'envoi atomique
//! des transferts. Une erreur propre à un fichier n'arrête pas les autres ;
//! une erreur de transport ou un disque plein arrête l'élément. Ce qui est
//! envoyé reste sur le serveur dans tous les cas.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use tokio::task::JoinSet;

use super::plan::{ItemPlan, PlannedFile};
use super::{
    rel_within, DropFailure, DropGroup, DropProgress, DropSink, ExistingPolicy, FailureReason,
    ItemKind, PARALLEL_FILES,
};
use crate::error::{AppError, FileSide};
use crate::sftp::fs::RemoteFs;
use crate::sftp::transfer::{
    upload_file, CancelSignal, Progress, ProgressSink, Stop, Upload, PROGRESS_INTERVAL,
};
use crate::sftp::{path, EntryKind};

/// Issue d'un fichier.
enum Outcome {
    Sent,
    Skipped,
    Failed(FailureReason, Option<String>),
    /// Erreur qui arrête l'élément (transport, disque plein).
    Halt(AppError),
    Cancelled,
}

/// Erreur de transport, ou disque plein : la suite échouerait de même.
fn halts(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Network { .. } | AppError::LinkLost | AppError::InsufficientSpace { .. }
    )
}

fn failure_of(error: AppError) -> Outcome {
    if halts(&error) {
        return Outcome::Halt(error);
    }
    let message = Some(error.to_string());
    let reason = match &error {
        AppError::PermissionDenied {
            side: FileSide::Remote,
            ..
        } => FailureReason::PermissionDenied,
        AppError::PermissionDenied {
            side: FileSide::Local,
            ..
        }
        | AppError::NotFound {
            side: FileSide::Local,
            ..
        } => FailureReason::LocalUnreadable,
        AppError::AlreadyExists { is_dir: true, .. } => FailureReason::TypeConflict,
        _ => FailureReason::Other,
    };
    Outcome::Failed(reason, message)
}

/// Sous-dossier de premier niveau d'un fichier (`""` : à la racine de
/// l'élément) ; `None` pour un fichier déposé seul.
fn group_of<'a>(item: &ItemPlan, rel: &'a str) -> Option<&'a str> {
    if item.kind == ItemKind::File {
        return None;
    }
    let inside = rel.split_once('/').map_or("", |(_, rest)| rest);
    Some(inside.split_once('/').map_or("", |(first, _)| first))
}

/// Compteurs de l'envoi, lus par les événements de progression.
struct Tally {
    files_done: u64,
    bytes_done: u64,
    sent: u64,
    skipped: u64,
    failures: Vec<DropFailure>,
    groups: Vec<DropGroup>,
    confirmed: Vec<String>,
}

impl Tally {
    fn group(&mut self, name: Option<&str>) -> Option<&mut DropGroup> {
        let name = name?;
        self.groups.iter_mut().find(|group| group.name == name)
    }

    fn fail(
        &mut self,
        file: &PlannedFile,
        group: Option<&str>,
        reason: FailureReason,
        message: Option<String>,
    ) {
        self.files_done += 1;
        self.bytes_done += file.size;
        if let Some(group) = self.group(group) {
            group.failed += 1;
        }
        self.failures.push(DropFailure {
            path: file.rel.clone(),
            reason,
            message,
        });
    }

    fn confirm(&mut self, file: &PlannedFile, group: Option<&str>, sent: bool) {
        self.files_done += 1;
        self.bytes_done += file.size;
        if sent {
            self.sent += 1;
        } else {
            self.skipped += 1;
        }
        if let Some(group) = self.group(group) {
            group.done += 1;
        }
        self.confirmed.push(file.rel.clone());
    }
}

/// Signal d'annulation partagé par les fichiers en cours.
type CancelWait = Pin<Box<dyn Future<Output = ()> + Send>>;

fn cancel_wait(receiver: &watch::Receiver<bool>) -> CancelWait {
    let mut receiver = receiver.clone();
    Box::pin(async move {
        let _ = receiver.wait_for(|stop| *stop).await;
    })
}

/// Fichiers d'un élément à envoyer : `only` (relance des échecs) ou tous,
/// moins `exclude` (fichiers déjà confirmés, à la reprise de la file).
#[derive(Debug, Default)]
pub struct Selection {
    pub only: Option<HashSet<String>>,
    pub exclude: HashSet<String>,
}

impl Selection {
    fn keeps(&self, rel: &str) -> bool {
        self.only.as_ref().is_none_or(|only| only.contains(rel)) && !self.exclude.contains(rel)
    }
}

/// Envoie un élément déposé dans `target`, puis émet l'événement final.
pub async fn run<F: RemoteFs>(
    fs: Arc<F>,
    target: String,
    item: Arc<ItemPlan>,
    policy: ExistingPolicy,
    selection: Selection,
    cancel: CancelSignal,
    sink: DropSink,
) {
    let files: Vec<PlannedFile> = item
        .files
        .iter()
        .filter(|file| selection.keeps(&file.rel))
        .cloned()
        .collect();
    // Relance d'échecs : seuls leurs dossiers. Sinon tous, vides compris
    // (un dossier déjà présent est réutilisé).
    let dirs: Vec<String> = match selection.only {
        None => item.dirs.clone(),
        Some(_) => item
            .dirs
            .iter()
            .filter(|dir| files.iter().any(|file| rel_within(&file.rel, dir)))
            .cloned()
            .collect(),
    };
    let bytes_total = files.iter().map(|f| f.size).sum::<u64>();
    let mut groups: Vec<DropGroup> = Vec::new();
    for file in &files {
        let Some(name) = group_of(&item, &file.rel) else {
            continue;
        };
        match groups.iter_mut().find(|group| group.name == name) {
            Some(group) => group.total += 1,
            None => groups.push(DropGroup {
                name: name.to_owned(),
                done: 0,
                total: 1,
                failed: 0,
            }),
        }
    }
    groups.sort_by_key(|group| !group.name.is_empty());
    let tally = Arc::new(Mutex::new(Tally {
        files_done: 0,
        bytes_done: 0,
        sent: 0,
        skipped: 0,
        failures: Vec::new(),
        groups,
        confirmed: Vec::new(),
    }));

    // Annulation demandée par l'interface, relayée à tous les fichiers.
    let (stop_tx, stop_rx) = watch::channel(false);
    let stop_tx = Arc::new(stop_tx);
    let relay = {
        let stop_tx = stop_tx.clone();
        tokio::spawn(async move {
            let _ = cancel.await;
            stop_tx.send_replace(true);
        })
    };
    let in_flight = Arc::new(Mutex::new(HashMap::<usize, Arc<AtomicU64>>::new()));
    let files_total = files.len() as u64;
    let emit = {
        let tally = tally.clone();
        let in_flight = in_flight.clone();
        let sink = sink.clone();
        move || -> bool {
            let mut tally = tally.lock().unwrap_or_else(|p| p.into_inner());
            let moving: u64 = in_flight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .values()
                .map(|bytes| bytes.load(Ordering::Relaxed))
                .sum();
            sink(DropProgress::Progress {
                files_done: tally.files_done,
                files_total,
                bytes_done: (tally.bytes_done + moving).min(bytes_total),
                bytes_total,
                groups: tally.groups.clone(),
                confirmed: std::mem::take(&mut tally.confirmed),
            })
        }
    };

    let mut halt: Option<AppError> = None;
    if !emit() {
        stop_tx.send_replace(true);
    }

    // 1. Dossiers. Un dossier impossible à créer fait échouer ses fichiers.
    let mut blocked: Vec<(String, FailureReason, Option<String>)> = Vec::new();
    for dir in &dirs {
        if *stop_rx.borrow() || halt.is_some() {
            break;
        }
        if blocked.iter().any(|(b, _, _)| rel_within(dir, b)) {
            continue;
        }
        match make_dir(&*fs, &path::join(&target, dir)).await {
            Ok(()) => {}
            Err(Outcome::Halt(error)) => halt = Some(error),
            Err(Outcome::Failed(reason, message)) => blocked.push((dir.clone(), reason, message)),
            Err(_) => {}
        }
    }

    // 2. Fichiers.
    let mut pending = files.into_iter().enumerate();
    let mut running: JoinSet<(PlannedFile, Outcome)> = JoinSet::new();
    let mut ticker = tokio::time::interval(PROGRESS_INTERVAL);
    ticker.tick().await;
    loop {
        let stopping = *stop_rx.borrow() || halt.is_some();
        while !stopping && running.len() < PARALLEL_FILES {
            let Some((index, file)) = pending.next() else {
                break;
            };
            let group = group_of(&item, &file.rel).map(str::to_owned);
            if let Some((_, reason, message)) = blocked
                .iter()
                .find(|(dir, _, _)| rel_within(&file.rel, dir))
            {
                let mut tally = tally.lock().unwrap_or_else(|p| p.into_inner());
                tally.fail(&file, group.as_deref(), *reason, message.clone());
                continue;
            }
            let moving = Arc::new(AtomicU64::new(0));
            in_flight
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(index, moving.clone());
            let fs = fs.clone();
            let remote = path::join(&target, &file.rel);
            let wait = cancel_wait(&stop_rx);
            let stopped = stop_tx.clone();
            running.spawn(async move {
                let outcome = send_file(&*fs, &file, &remote, policy, wait, moving, stopped).await;
                (file, outcome)
            });
        }
        if running.is_empty() {
            break;
        }
        tokio::select! {
            joined = running.join_next() => {
                let Some(joined) = joined else { break };
                let Ok((file, outcome)) = joined else { continue };
                in_flight.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, bytes| {
                    Arc::strong_count(bytes) > 1
                });
                let group = group_of(&item, &file.rel).map(str::to_owned);
                let mut tally = tally.lock().unwrap_or_else(|p| p.into_inner());
                match outcome {
                    Outcome::Sent => tally.confirm(&file, group.as_deref(), true),
                    Outcome::Skipped => tally.confirm(&file, group.as_deref(), false),
                    Outcome::Failed(reason, message) => {
                        tally.fail(&file, group.as_deref(), reason, message);
                    }
                    Outcome::Halt(error) => {
                        let message = Some(error.to_string());
                        tally.fail(&file, group.as_deref(), reason_of_halt(&error), message);
                        if halt.is_none() {
                            halt = Some(error);
                            stop_tx.send_replace(true);
                        }
                    }
                    Outcome::Cancelled => {
                        if let Some(error) = &halt {
                            let message = Some(error.to_string());
                            tally.fail(&file, group.as_deref(), reason_of_halt(error), message);
                        }
                    }
                }
            }
            _ = ticker.tick() => {
                if !emit() {
                    stop_tx.send_replace(true);
                }
            }
        }
    }
    relay.abort();
    // Dernières confirmations, avant l'événement final.
    emit();

    let mut tally = tally.lock().unwrap_or_else(|p| p.into_inner());
    // Élément arrêté par une erreur : les fichiers non envoyés sont des échecs.
    if let Some(error) = &halt {
        let reason = reason_of_halt(error);
        for (_, file) in pending {
            let group = group_of(&item, &file.rel).map(str::to_owned);
            tally.fail(&file, group.as_deref(), reason, Some(error.to_string()));
        }
    }
    let failures = std::mem::take(&mut tally.failures);
    let event = match halt {
        Some(error) => DropProgress::Error {
            error,
            sent: tally.sent,
            failures,
        },
        None if *stop_rx.borrow() => DropProgress::Cancelled {
            sent: tally.sent,
            failures,
        },
        None => DropProgress::Done {
            sent: tally.sent,
            skipped: tally.skipped,
            failures,
        },
    };
    drop(tally);
    sink(event);
}

fn reason_of_halt(error: &AppError) -> FailureReason {
    match error {
        AppError::Network { .. } | AppError::LinkLost => FailureReason::Network,
        _ => FailureReason::Other,
    }
}

/// Crée un dossier ; un dossier déjà présent est réutilisé.
async fn make_dir(fs: &impl RemoteFs, dir: &str) -> Result<(), Outcome> {
    let error = match fs.create_dir(dir).await {
        Ok(()) => return Ok(()),
        Err(error) if halts(&error) => return Err(Outcome::Halt(error)),
        Err(error) => error,
    };
    match fs.lstat(dir).await {
        Ok(Some(meta)) => match meta.kind {
            EntryKind::Dir => Ok(()),
            EntryKind::Symlink => Err(Outcome::Failed(FailureReason::SymlinkOnServer, None)),
            _ => Err(Outcome::Failed(FailureReason::TypeConflict, None)),
        },
        Ok(None) => Err(failure_of(error)),
        Err(error) => Err(failure_of(error)),
    }
}

/// Envoie un fichier après avoir relu sa cible.
async fn send_file(
    fs: &impl RemoteFs,
    file: &PlannedFile,
    remote: &str,
    policy: ExistingPolicy,
    mut wait: CancelWait,
    moving: Arc<AtomicU64>,
    stopped: Arc<watch::Sender<bool>>,
) -> Outcome {
    if *stopped.borrow() {
        return Outcome::Cancelled;
    }
    let overwrite = match fs.lstat(remote).await {
        Err(error) => return failure_of(error),
        Ok(None) => false,
        Ok(Some(meta)) => match (meta.kind, policy) {
            (EntryKind::File, ExistingPolicy::Skip) => return Outcome::Skipped,
            (EntryKind::File, ExistingPolicy::Replace) => true,
            (EntryKind::Symlink, _) => {
                return Outcome::Failed(FailureReason::SymlinkOnServer, None)
            }
            _ => return Outcome::Failed(FailureReason::TypeConflict, None),
        },
    };
    let size = match tokio::fs::symlink_metadata(&file.path).await {
        Ok(meta) if meta.is_file() => meta.len(),
        Ok(_) => return Outcome::Failed(FailureReason::Changed, None),
        Err(error) => {
            return Outcome::Failed(FailureReason::LocalUnreadable, Some(error.to_string()))
        }
    };
    let upload = match Upload::new(file.path.clone(), remote, size, overwrite, true) {
        Ok(upload) => upload,
        Err(error) => return failure_of(error),
    };
    let alive = Arc::new(AtomicBool::new(true));
    let sink: ProgressSink = {
        let alive = alive.clone();
        Arc::new(move |event| {
            if let Progress::Progress { transferred, .. } = event {
                moving.store(transferred, Ordering::Relaxed);
            }
            alive.load(Ordering::Relaxed)
        })
    };
    match upload_file(fs, &upload, &mut wait, &sink).await {
        Ok(()) => Outcome::Sent,
        Err(Stop::Cancelled) => Outcome::Cancelled,
        Err(Stop::Changed) => Outcome::Failed(FailureReason::Changed, None),
        Err(Stop::Failed(AppError::AlreadyExists { is_dir: false, .. }))
            if policy == ExistingPolicy::Skip =>
        {
            Outcome::Skipped
        }
        Err(Stop::Failed(error)) => failure_of(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::local::{tests::LocalDir, walk};
    use super::super::plan::{check, Place};
    use super::*;
    use crate::sftp::fs::mem::MemFs;
    use tokio::sync::oneshot;

    const HOME: &str = "/home/deploy";
    const DEPOT: &str = "/home/deploy/depot";

    async fn items(fs: &Arc<MemFs>, paths: &[std::path::PathBuf]) -> Vec<Arc<ItemPlan>> {
        let scan = walk(paths, &AtomicBool::new(false), &mut |_, _| {})
            .unwrap()
            .unwrap();
        let place = Place {
            target: DEPOT.to_owned(),
            resolved: DEPOT.to_owned(),
            home: HOME.to_owned(),
        };
        let (_, items) = check(fs, &place, scan, &AtomicBool::new(false), &|_, _| {})
            .await
            .unwrap()
            .unwrap();
        items.into_iter().map(Arc::new).collect()
    }

    /// Envoie un élément et renvoie tous ses événements.
    async fn send(
        fs: &Arc<MemFs>,
        item: Arc<ItemPlan>,
        policy: ExistingPolicy,
        only: Option<HashSet<String>>,
    ) -> Vec<DropProgress> {
        let selection = Selection {
            only,
            exclude: HashSet::new(),
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: DropSink = {
            let events = events.clone();
            Arc::new(move |event| {
                events.lock().unwrap().push(event);
                true
            })
        };
        let (_keep, cancel) = oneshot::channel();
        run(
            fs.clone(),
            DEPOT.to_owned(),
            item,
            policy,
            selection,
            cancel,
            sink,
        )
        .await;
        let events = std::mem::take(&mut *events.lock().unwrap());
        events
    }

    fn assets(local: &LocalDir) -> std::path::PathBuf {
        local.file("assets/index.html", b"<html>");
        local.file("assets/css/main.css", b"body{}");
        local.file("assets/js/app.js", b"js");
        local.file("assets/js/locked/a.json", b"{}");
        local.dir("assets/vide");
        local.0.join("assets")
    }

    fn confirmed(events: &[DropProgress]) -> Vec<String> {
        let mut all: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                DropProgress::Progress { confirmed, .. } => Some(confirmed.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        all.sort();
        all
    }

    #[tokio::test]
    async fn sends_a_whole_tree_with_empty_folders_and_no_temporary() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        let items = items(&fs, &[assets(&local)]).await;
        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, None).await;

        assert!(matches!(
            events.last(),
            Some(DropProgress::Done { sent: 4, skipped: 0, failures }) if failures.is_empty()
        ));
        assert_eq!(
            fs.content("/home/deploy/depot/assets/css/main.css")
                .unwrap(),
            b"body{}"
        );
        assert_eq!(
            fs.content("/home/deploy/depot/assets/js/locked/a.json")
                .unwrap(),
            b"{}"
        );
        assert!(fs.exists("/home/deploy/depot/assets/vide"));
        assert!(!fs.paths().iter().any(|p| p.contains(".part")));
        let first = match &events[0] {
            DropProgress::Progress {
                files_total,
                bytes_total,
                groups,
                ..
            } => (*files_total, *bytes_total, groups.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(first.0, 4);
        assert_eq!(first.1, 6 + 6 + 2 + 2);
        let names: Vec<&str> = first.2.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names[0], "");
        assert!(names.contains(&"css") && names.contains(&"js"));
        assert_eq!(first.2.iter().find(|g| g.name == "js").unwrap().total, 2);
    }

    #[tokio::test]
    async fn existing_files_are_skipped_or_replaced_with_their_permissions() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.add_file("/home/deploy/depot/assets/css/main.css", b"ancien");
        fs.set_file_mode("/home/deploy/depot/assets/css/main.css", 0o600);
        let items = items(&fs, &[assets(&local)]).await;

        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, None).await;
        assert!(matches!(
            events.last(),
            Some(DropProgress::Done {
                sent: 3,
                skipped: 1,
                ..
            })
        ));
        assert_eq!(
            fs.content("/home/deploy/depot/assets/css/main.css")
                .unwrap(),
            b"ancien"
        );
        assert!(confirmed(&events).contains(&"assets/css/main.css".to_owned()));

        let events = send(&fs, items[0].clone(), ExistingPolicy::Replace, None).await;
        assert!(matches!(
            events.last(),
            Some(DropProgress::Done {
                sent: 4,
                skipped: 0,
                ..
            })
        ));
        assert_eq!(
            fs.content("/home/deploy/depot/assets/css/main.css")
                .unwrap(),
            b"body{}"
        );
        assert_eq!(
            fs.mode("/home/deploy/depot/assets/css/main.css"),
            Some(0o100_600)
        );
    }

    #[tokio::test]
    async fn a_read_only_folder_fails_its_files_only_and_they_can_be_sent_again() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all("/home/deploy/depot/assets/js/locked");
        fs.faults
            .lock()
            .unwrap()
            .read_only_dirs
            .insert("/home/deploy/depot/assets/js/locked".to_owned());
        let items = items(&fs, &[assets(&local)]).await;
        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, None).await;

        let Some(DropProgress::Done { sent, failures, .. }) = events.last() else {
            panic!("{:?}", events.last());
        };
        assert_eq!(*sent, 3);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].path, "assets/js/locked/a.json");
        assert_eq!(failures[0].reason, FailureReason::PermissionDenied);
        assert!(fs.exists("/home/deploy/depot/assets/index.html"));

        fs.faults.lock().unwrap().read_only_dirs.clear();
        let only = HashSet::from(["assets/js/locked/a.json".to_owned()]);
        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, Some(only)).await;
        assert!(matches!(
            events.last(),
            Some(DropProgress::Done { sent: 1, skipped: 0, failures }) if failures.is_empty()
        ));
        assert_eq!(confirmed(&events), ["assets/js/locked/a.json"]);
    }

    #[tokio::test]
    async fn a_target_that_became_a_link_or_a_folder_is_never_replaced() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        let items = items(&fs, &[assets(&local)]).await;
        fs.add_link("/home/deploy/depot/assets/index.html", "/etc/passwd");
        fs.mkdir_all("/home/deploy/depot/assets/css/main.css");
        let events = send(&fs, items[0].clone(), ExistingPolicy::Replace, None).await;

        let Some(DropProgress::Done { failures, .. }) = events.last() else {
            panic!("{:?}", events.last());
        };
        let reasons: HashMap<&str, FailureReason> = failures
            .iter()
            .map(|f| (f.path.as_str(), f.reason))
            .collect();
        assert_eq!(reasons["assets/index.html"], FailureReason::SymlinkOnServer);
        assert_eq!(reasons["assets/css/main.css"], FailureReason::TypeConflict);
    }

    #[tokio::test]
    async fn a_lost_link_stops_the_item_and_lists_unsent_files() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        let items = items(&fs, &[assets(&local)]).await;
        fs.faults.lock().unwrap().offline = true;
        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, None).await;

        let Some(DropProgress::Error {
            error,
            sent,
            failures,
        }) = events.last()
        else {
            panic!("{:?}", events.last());
        };
        assert!(matches!(error, AppError::Network { .. }));
        assert_eq!(*sent, 0);
        assert_eq!(failures.len(), 4);
        assert!(failures.iter().all(|f| f.reason == FailureReason::Network));
    }

    #[tokio::test]
    async fn cancel_keeps_what_was_sent_and_leaves_no_temporary() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        local.file("gros/a.bin", &vec![7_u8; 600_000]);
        let items = items(&fs, &[local.0.join("gros")]).await;
        fs.faults.lock().unwrap().write_stall = Some(300_000);

        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: DropSink = {
            let events = events.clone();
            Arc::new(move |event| {
                events.lock().unwrap().push(event);
                true
            })
        };
        let (stop, cancel) = oneshot::channel();
        let task = tokio::spawn(run(
            fs.clone(),
            DEPOT.to_owned(),
            items[0].clone(),
            ExistingPolicy::Skip,
            Selection::default(),
            cancel,
            sink,
        ));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        stop.send(()).unwrap();
        task.await.unwrap();

        assert!(matches!(
            events.lock().unwrap().last(),
            Some(DropProgress::Cancelled { sent: 0, failures }) if failures.is_empty()
        ));
        assert!(fs.exists("/home/deploy/depot/gros"));
        assert!(!fs.paths().iter().any(|p| p.contains(".part")));
    }

    #[tokio::test]
    async fn excluded_files_are_not_sent_again() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        let items = items(&fs, &[assets(&local)]).await;
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink: DropSink = {
            let events = events.clone();
            Arc::new(move |event| {
                events.lock().unwrap().push(event);
                true
            })
        };
        let (_keep, cancel) = oneshot::channel();
        let selection = Selection {
            only: None,
            exclude: HashSet::from(["assets/index.html".to_owned()]),
        };
        let item = items[0].clone();
        run(
            fs.clone(),
            DEPOT.to_owned(),
            item,
            ExistingPolicy::Skip,
            selection,
            cancel,
            sink,
        )
        .await;
        assert!(matches!(
            events.lock().unwrap().last(),
            Some(DropProgress::Done { sent: 3, .. })
        ));
        assert!(!fs.exists("/home/deploy/depot/assets/index.html"));
        assert!(fs.exists("/home/deploy/depot/assets/vide"));
    }

    #[tokio::test]
    async fn a_dropped_file_has_no_groups() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.mkdir_all(DEPOT);
        let notes = local.file("notes.md", b"n");
        let items = items(&fs, &[notes]).await;
        let events = send(&fs, items[0].clone(), ExistingPolicy::Skip, None).await;
        assert!(matches!(&events[0], DropProgress::Progress { groups, .. } if groups.is_empty()));
        assert_eq!(fs.content("/home/deploy/depot/notes.md").unwrap(), b"n");
    }
}
