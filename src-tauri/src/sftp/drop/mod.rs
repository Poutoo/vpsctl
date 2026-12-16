//! Dépôt de fichiers et de dossiers du poste sur le serveur (jalon 14,
//! `docs/04-contrat-commandes.md`, « Dépôt de fichiers et de dossiers »).
//!
//! - `local` : parcours du poste, sans jamais suivre un lien ;
//! - `plan` : vérification sur le serveur (fusion, conflits, liens,
//!   `authorized_keys`) ;
//! - `send` : envoi d'un élément déposé, quatre fichiers à la fois.
//!
//! L'analyse ne modifie rien. Son plan reste dans `DropStore` jusqu'à son
//! oubli, la déconnexion ou la perte de la liaison.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::fs::RemoteFs;
use super::{path, EntryKind};
use crate::editor::{self, access, Ownership};
use crate::error::{AppError, FileSide};

pub mod local;
pub mod plan;
pub mod send;

/// Au-delà de ce nombre de fichiers, l'envoi demande une case à cocher.
pub const LARGE_FILES: u64 = 5_000;
/// Au-delà de ce nombre d'éléments sur le poste, l'analyse est refusée.
pub const SCAN_LIMIT: u64 = 100_000;
/// Fichiers envoyés en même temps pour un élément déposé.
pub const PARALLEL_FILES: usize = 4;

/// Dossier visé par un dépôt, examiné au survol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DropTarget {
    pub path: String,
    /// Règle des dossiers de l'éditeur ; `null` si le compte est inconnu.
    pub writable: Option<bool>,
    pub owner: Ownership,
    /// Format de `ls -l`.
    pub permissions: String,
    /// Sous `~/.ssh` (chemin résolu).
    pub ssh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "DropItemKind")]
pub enum ItemKind {
    Dir,
    File,
}

/// Élément déposé qui sera envoyé (refusés et ignorés exclus des nombres).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DropItem {
    pub name: String,
    pub kind: ItemKind,
    #[ts(type = "number")]
    pub files: u64,
    /// Sous-dossiers, l'élément lui-même exclu.
    #[ts(type = "number")]
    pub dirs: u64,
    #[ts(type = "number")]
    pub bytes: u64,
    /// Dossier déjà présent sur le serveur : les contenus sont fusionnés.
    pub merge: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum IgnoreReason {
    Symlink,
    Unreadable,
    Special,
}

/// Éléments du poste non envoyés, par raison, avec un exemple.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IgnoredGroup {
    pub reason: IgnoreReason,
    #[ts(type = "number")]
    pub count: u64,
    pub example: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RefuseReason {
    TypeConflict,
    SymlinkOnServer,
    AuthorizedKeys,
}

/// Élément non envoyé à cause de ce qui existe sur le serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Refused {
    pub path: String,
    /// Dossier sur le poste (sinon fichier).
    pub dir: bool,
    pub reason: RefuseReason,
}

/// Taille et date d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileStamp {
    #[ts(type = "number")]
    pub size: u64,
    /// Millisecondes depuis l'epoch Unix.
    #[ts(type = "number | null")]
    pub modified: Option<u64>,
}

/// Fichier déjà présent sur le serveur.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "DropExisting")]
pub struct Existing {
    pub path: String,
    pub local: FileStamp,
    pub remote: FileStamp,
}

/// Synthèse d'une analyse. Chemins relatifs au dossier de destination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DropPlan {
    pub scan_id: String,
    pub target: String,
    /// Éléments déposés, envoyés ou non.
    pub dropped: u32,
    /// Éléments envoyés, dans l'ordre du dépôt.
    pub items: Vec<DropItem>,
    #[ts(type = "number")]
    pub files: u64,
    #[ts(type = "number")]
    pub dirs: u64,
    #[ts(type = "number")]
    pub bytes: u64,
    pub ignored: Vec<IgnoredGroup>,
    pub refused: Vec<Refused>,
    pub existing: Vec<Existing>,
    #[ts(type = "number | null")]
    pub free_bytes: Option<u64>,
    /// Plus de `LARGE_FILES` fichiers.
    pub large: bool,
    /// Destination sous `~/.ssh`.
    pub ssh: bool,
}

#[derive(Debug, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum ScanProgress {
    /// Parcours du poste.
    Local {
        #[ts(type = "number")]
        found: u64,
        #[ts(type = "number")]
        ignored: u64,
    },
    /// Vérification sur le serveur : fichiers dont la situation est connue.
    Remote {
        #[ts(type = "number")]
        checked: u64,
        #[ts(type = "number")]
        total: u64,
    },
    Done {
        plan: DropPlan,
    },
    Cancelled,
    Error {
        error: AppError,
    },
}

/// Destination des événements de l'analyse.
pub type ScanSink = Arc<dyn Fn(ScanProgress) -> bool + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ExistingPolicy {
    Skip,
    Replace,
}

/// Avancement d'un sous-dossier de premier niveau (`""` : fichiers à la
/// racine de l'élément).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DropGroup {
    pub name: String,
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number")]
    pub total: u64,
    #[ts(type = "number")]
    pub failed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FailureReason {
    PermissionDenied,
    Changed,
    LocalUnreadable,
    TypeConflict,
    SymlinkOnServer,
    Network,
    Other,
}

/// Fichier non envoyé.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DropFailure {
    pub path: String,
    pub reason: FailureReason,
    pub message: Option<String>,
}

#[derive(Debug, Serialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum DropProgress {
    Progress {
        #[ts(type = "number")]
        files_done: u64,
        #[ts(type = "number")]
        files_total: u64,
        #[ts(type = "number")]
        bytes_done: u64,
        #[ts(type = "number")]
        bytes_total: u64,
        groups: Vec<DropGroup>,
        /// Fichiers confirmés sur le serveur depuis l'événement précédent
        /// (envoyés, ou déjà présents et ignorés).
        confirmed: Vec<String>,
    },
    Done {
        #[ts(type = "number")]
        sent: u64,
        #[ts(type = "number")]
        skipped: u64,
        failures: Vec<DropFailure>,
    },
    Cancelled {
        #[ts(type = "number")]
        sent: u64,
        failures: Vec<DropFailure>,
    },
    Error {
        error: AppError,
        #[ts(type = "number")]
        sent: u64,
        failures: Vec<DropFailure>,
    },
}

/// Destination des événements d'un envoi. `false` : l'interface ne les
/// reçoit plus, l'envoi est annulé.
pub type DropSink = Arc<dyn Fn(DropProgress) -> bool + Send + Sync>;

/// Examine le dossier visé par un dépôt.
pub async fn target(fs: &impl RemoteFs, dir: &str, user: &str) -> Result<DropTarget, AppError> {
    path::validate_path(dir)?;
    let meta = fs
        .lstat(dir)
        .await?
        .ok_or_else(|| AppError::not_found(dir, FileSide::Remote))?;
    if meta.kind != EntryKind::Dir {
        return Err(AppError::invalid_input(format!(
            "{dir} n'est pas un dossier"
        )));
    }
    let (resolved, home) = tokio::join!(fs.real_path(dir), fs.real_path("."));
    let (resolved, home) = (resolved?, home?);
    let identity = editor::identity(fs, user, &home).await?;
    let writable = (identity.account.uid != u32::MAX)
        .then(|| access::dir_writable(&editor::owned(Some(&meta)), &identity.account));
    Ok(DropTarget {
        path: dir.to_owned(),
        writable,
        owner: identity.ownership(Some(&meta)),
        permissions: path::permissions_string(meta.mode),
        ssh: path::is_within(&resolved, &path::join(&home, ".ssh")),
    })
}

/// Analyse complète : parcours du poste, puis vérification sur le serveur
/// et espace libre. `None` : annulée.
pub async fn scan<F: RemoteFs>(
    fs: &Arc<F>,
    local_paths: Vec<String>,
    target: &str,
    cancel: Arc<AtomicBool>,
    sink: ScanSink,
) -> Result<Option<(DropPlan, Vec<plan::ItemPlan>)>, AppError> {
    path::validate_path(target)?;
    let paths: Vec<PathBuf> = local_paths.iter().map(PathBuf::from).collect();
    let walked = {
        let cancel = cancel.clone();
        let sink = sink.clone();
        tokio::task::spawn_blocking(move || {
            local::walk(&paths, &cancel, &mut |found, ignored| {
                sink(ScanProgress::Local { found, ignored });
            })
        })
        .await
        .map_err(|_| AppError::io("parcours du poste interrompu"))??
    };
    let Some(walked) = walked else {
        return Ok(None);
    };
    match fs.lstat(target).await? {
        Some(meta) if meta.kind == EntryKind::Dir => {}
        _ => {
            return Err(AppError::invalid_input(format!(
                "le dossier de destination {target} n'existe plus"
            )))
        }
    }
    let (resolved, home) = tokio::join!(fs.real_path(target), fs.real_path("."));
    let place = plan::Place {
        target: target.to_owned(),
        resolved: resolved?,
        home: home?,
    };
    let progress = |checked, total| {
        sink(ScanProgress::Remote { checked, total });
    };
    let Some((mut summary, items)) = plan::check(fs, &place, walked, &cancel, &progress).await?
    else {
        return Ok(None);
    };
    summary.free_bytes = fs.available_space(target).await.ok().flatten();
    if let Some(free) = summary.free_bytes {
        if free < summary.bytes {
            return Err(AppError::InsufficientSpace {
                path: target.to_owned(),
                side: FileSide::Remote,
                needed: Some(summary.bytes),
                available: Some(free),
            });
        }
    }
    Ok(Some((summary, items)))
}

/// Plan d'un dépôt analysé, gardé pour ses envois.
pub struct StoredPlan {
    pub target: String,
    pub items: Vec<Arc<plan::ItemPlan>>,
}

impl StoredPlan {
    pub fn item(&self, name: &str) -> Option<Arc<plan::ItemPlan>> {
        self.items.iter().find(|item| item.name == name).cloned()
    }
}

enum Slot {
    Scanning(Arc<AtomicBool>),
    Ready(Arc<StoredPlan>),
}

/// Analyses en cours et plans gardés, par identifiant.
#[derive(Default)]
pub struct DropStore {
    slots: Mutex<HashMap<String, Slot>>,
}

impl DropStore {
    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Slot>> {
        self.slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Enregistre une analyse qui commence ; renvoie son signal d'arrêt.
    pub fn start(&self, id: &str) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        self.slots()
            .insert(id.to_owned(), Slot::Scanning(cancel.clone()));
        cancel
    }

    /// Range le plan d'une analyse terminée. `false` : analyse annulée ou
    /// oubliée entre-temps.
    pub fn finish(&self, id: &str, target: String, items: Vec<plan::ItemPlan>) -> bool {
        let mut slots = self.slots();
        match slots.get(id) {
            Some(Slot::Scanning(cancel)) if !cancel.load(Ordering::SeqCst) => {
                let plan = StoredPlan {
                    target,
                    items: items.into_iter().map(Arc::new).collect(),
                };
                slots.insert(id.to_owned(), Slot::Ready(Arc::new(plan)));
                true
            }
            _ => {
                slots.remove(id);
                false
            }
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(Slot::Scanning(cancel)) = self.slots().get(id) {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    pub fn plan(&self, id: &str) -> Option<Arc<StoredPlan>> {
        match self.slots().get(id) {
            Some(Slot::Ready(plan)) => Some(plan.clone()),
            _ => None,
        }
    }

    /// Oublie un plan, ou arrête l'analyse en cours.
    pub fn forget(&self, id: &str) {
        if let Some(Slot::Scanning(cancel)) = self.slots().remove(id) {
            cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Déconnexion ou perte de la liaison : analyses arrêtées, plans oubliés.
    pub fn clear(&self) {
        for (_, slot) in self.slots().drain() {
            if let Slot::Scanning(cancel) = slot {
                cancel.store(true, Ordering::SeqCst);
            }
        }
    }
}

/// Chemin relatif (`a/b/c`) découpé en parent et nom.
fn split_rel(rel: &str) -> (&str, &str) {
    rel.rsplit_once('/').unwrap_or(("", rel))
}

/// `rel` est `ancestor` ou se trouve dessous.
fn rel_within(rel: &str, ancestor: &str) -> bool {
    rel == ancestor
        || rel
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sftp::fs::mem::MemFs;

    #[tokio::test]
    async fn target_reports_writability_owner_and_ssh() {
        let fs = MemFs::new("/home/deploy");
        fs.add_file(
            "/etc/passwd",
            b"root:x:0:0::/root:/bin/sh\ndeploy:x:1000:1000::/home/deploy:/bin/sh\n",
        );
        fs.add_file("/etc/group", b"root:x:0:\ndeploy:x:1000:\n");
        fs.mkdir_all("/home/deploy/app/releases");
        fs.set_owner("/home/deploy/app/releases", 0, 0);
        fs.mkdir_all("/home/deploy/.ssh");

        let app = target(&*fs, "/home/deploy/app", "deploy").await.unwrap();
        assert_eq!(app.writable, Some(true));
        assert!(!app.ssh);

        let releases = target(&*fs, "/home/deploy/app/releases", "deploy")
            .await
            .unwrap();
        assert_eq!(releases.writable, Some(false));
        assert_eq!(releases.owner.user.as_deref(), Some("root"));
        assert_eq!(releases.permissions, "drwxr-xr-x");

        let ssh = target(&*fs, "/home/deploy/.ssh", "deploy").await.unwrap();
        assert!(ssh.ssh);

        fs.add_file("/home/deploy/notes.md", b"x");
        assert!(target(&*fs, "/home/deploy/notes.md", "deploy")
            .await
            .is_err());
    }

    #[test]
    fn store_keeps_plans_until_forgotten_or_cleared() {
        let store = DropStore::default();
        let cancel = store.start("a");
        assert!(store.plan("a").is_none());
        assert!(store.finish("a", "/t".into(), Vec::new()));
        assert!(store.plan("a").is_some());
        assert!(!cancel.load(Ordering::SeqCst));
        store.forget("a");
        assert!(store.plan("a").is_none());

        let cancel = store.start("b");
        store.cancel("b");
        assert!(cancel.load(Ordering::SeqCst));
        assert!(!store.finish("b", "/t".into(), Vec::new()));
        assert!(store.plan("b").is_none());

        let cancel = store.start("c");
        store.start("d");
        store.finish("d", "/t".into(), Vec::new());
        store.clear();
        assert!(cancel.load(Ordering::SeqCst));
        assert!(store.plan("d").is_none());
    }

    #[test]
    fn relative_paths() {
        assert_eq!(split_rel("a/b/c"), ("a/b", "c"));
        assert_eq!(split_rel("a"), ("", "a"));
        assert!(rel_within("a/b", "a"));
        assert!(rel_within("a", "a"));
        assert!(!rel_within("ab", "a"));
    }
}
