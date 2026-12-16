//! Vérification sur le serveur des éléments déposés : ce qui sera créé,
//! fusionné, remplacé ou refusé. Lecture seule, par SFTP, sans suivre de
//! lien : seuls les dossiers présents des deux côtés sont lus.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use super::local::{LocalFile, LocalItem, LocalScan};
use super::{
    rel_within, split_rel, DropItem, DropPlan, Existing, FileStamp, ItemKind, RefuseReason,
    Refused, LARGE_FILES,
};
use crate::error::AppError;
use crate::sftp::fs::{for_each_limited, Meta, RemoteFs, PARALLEL_REQUESTS};
use crate::sftp::transfer::PROGRESS_INTERVAL;
use crate::sftp::{path, EntryKind};

/// Fichier à envoyer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub rel: String,
    pub path: std::path::PathBuf,
    pub size: u64,
    /// Présent sur le serveur à l'analyse.
    pub exists: bool,
}

/// Envoi prévu d'un élément déposé.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemPlan {
    pub name: String,
    pub kind: ItemKind,
    /// Dossiers à créer ou réutiliser, parents d'abord.
    pub dirs: Vec<String>,
    pub files: Vec<PlannedFile>,
}

/// Destination : chemin affiché, chemin résolu et dossier personnel résolu.
pub struct Place {
    pub target: String,
    pub resolved: String,
    pub home: String,
}

impl Place {
    fn authorized_keys(&self) -> String {
        path::join(&path::join(&self.home, ".ssh"), "authorized_keys")
    }

    /// Chemin résolu d'un élément (ses parents n'étant jamais des liens).
    fn resolved(&self, rel: &str) -> String {
        path::join(&self.resolved, rel)
    }

    fn remote(&self, rel: &str) -> String {
        path::join(&self.target, rel)
    }
}

fn stamp_remote(meta: &Meta) -> FileStamp {
    FileStamp {
        size: meta.size,
        modified: meta.modified.map(|s| s.saturating_mul(1000)),
    }
}

fn stamp_local(file: &LocalFile) -> FileStamp {
    FileStamp {
        size: file.size,
        modified: file.modified,
    }
}

/// Contenu local d'un dossier déposé, rangé par dossier parent.
struct Children<'a> {
    dirs: HashMap<&'a str, Vec<&'a str>>,
    files: HashMap<&'a str, Vec<&'a LocalFile>>,
}

impl<'a> Children<'a> {
    fn of(item: &'a LocalItem) -> Self {
        let mut dirs: HashMap<&str, Vec<&str>> = HashMap::new();
        for dir in item.dirs.iter().skip(1) {
            dirs.entry(split_rel(dir).0).or_default().push(dir);
        }
        let mut files: HashMap<&str, Vec<&LocalFile>> = HashMap::new();
        for file in &item.files {
            files.entry(split_rel(&file.rel).0).or_default().push(file);
        }
        Self { dirs, files }
    }
}

/// Construction du plan d'un élément.
struct Builder<'a> {
    place: &'a Place,
    authorized_keys: String,
    plan: ItemPlan,
    refused: Vec<Refused>,
    existing: Vec<Existing>,
    checked: u64,
}

impl Builder<'_> {
    fn add_file(&mut self, file: &LocalFile, remote: Option<&Meta>) {
        self.checked += 1;
        if self.place.resolved(&file.rel) == self.authorized_keys {
            self.refuse(&file.rel, false, RefuseReason::AuthorizedKeys);
            return;
        }
        let exists = match remote.map(|meta| meta.kind) {
            None => false,
            Some(EntryKind::File) => true,
            Some(EntryKind::Symlink) => {
                self.refuse(&file.rel, false, RefuseReason::SymlinkOnServer);
                return;
            }
            Some(_) => {
                self.refuse(&file.rel, false, RefuseReason::TypeConflict);
                return;
            }
        };
        if let (true, Some(meta)) = (exists, remote) {
            self.existing.push(Existing {
                path: file.rel.clone(),
                local: stamp_local(file),
                remote: stamp_remote(meta),
            });
        }
        self.plan.files.push(PlannedFile {
            rel: file.rel.clone(),
            path: file.path.clone(),
            size: file.size,
            exists,
        });
    }

    fn refuse(&mut self, rel: &str, dir: bool, reason: RefuseReason) {
        self.refused.push(Refused {
            path: rel.to_owned(),
            dir,
            reason,
        });
    }

    /// Dossier absent du serveur : tout son contenu est nouveau.
    fn add_new_tree(&mut self, dir: &str, children: &Children<'_>) {
        self.plan.dirs.push(dir.to_owned());
        for file in children.files.get(dir).into_iter().flatten() {
            self.add_file(file, None);
        }
        for sub in children.dirs.get(dir).into_iter().flatten() {
            self.add_new_tree(sub, children);
        }
    }

    /// Fichiers d'un sous-arbre refusé : ils ne seront pas envoyés.
    fn skip_tree(&mut self, dir: &str, children: &Children<'_>) {
        self.checked += children
            .files
            .iter()
            .filter(|(parent, _)| rel_within(parent, dir))
            .map(|(_, files)| files.len() as u64)
            .sum::<u64>();
    }
}

/// Vérifie chaque élément déposé dans la destination. `progress` reçoit les
/// fichiers dont la situation est connue et leur total. `None` : annulé.
pub async fn check<F: RemoteFs>(
    fs: &Arc<F>,
    place: &Place,
    scan: LocalScan,
    cancel: &AtomicBool,
    progress: &(dyn Fn(u64, u64) + Sync),
) -> Result<Option<(DropPlan, Vec<ItemPlan>)>, AppError> {
    let total: u64 = scan.items.iter().map(|item| item.files.len() as u64).sum();
    let mut reported = Instant::now();
    let mut checked_before = 0;
    let mut summary = DropPlan {
        scan_id: String::new(),
        target: place.target.clone(),
        dropped: scan.dropped,
        items: Vec::new(),
        files: 0,
        dirs: 0,
        bytes: 0,
        ignored: scan.ignored,
        refused: Vec::new(),
        existing: Vec::new(),
        free_bytes: None,
        large: false,
        ssh: false,
    };
    let mut plans = Vec::new();
    progress(0, total);
    for item in &scan.items {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let mut builder = Builder {
            place,
            authorized_keys: place.authorized_keys(),
            plan: ItemPlan {
                name: item.name.clone(),
                kind: item.kind,
                dirs: Vec::new(),
                files: Vec::new(),
            },
            refused: Vec::new(),
            existing: Vec::new(),
            checked: checked_before,
        };
        let remote = fs.lstat(&place.remote(&item.name)).await?;
        let merge = match (item.kind, remote.as_ref().map(|meta| meta.kind)) {
            (ItemKind::File, _) => {
                builder.add_file(&item.files[0], remote.as_ref());
                false
            }
            (ItemKind::Dir, None) => {
                builder.add_new_tree(&item.name, &Children::of(item));
                false
            }
            (ItemKind::Dir, Some(EntryKind::Dir)) => {
                let merged = merge_tree(fs, &mut builder, item, cancel, &mut |checked| {
                    if reported.elapsed() >= PROGRESS_INTERVAL {
                        reported = Instant::now();
                        progress(checked, total);
                    }
                })
                .await?;
                if !merged {
                    return Ok(None);
                }
                true
            }
            (ItemKind::Dir, Some(EntryKind::Symlink)) => {
                builder.refuse(&item.name, true, RefuseReason::SymlinkOnServer);
                builder.checked += item.files.len() as u64;
                false
            }
            (ItemKind::Dir, Some(_)) => {
                builder.refuse(&item.name, true, RefuseReason::TypeConflict);
                builder.checked += item.files.len() as u64;
                false
            }
        };
        checked_before = builder.checked;
        progress(checked_before, total);
        summary.refused.append(&mut builder.refused);
        summary.existing.append(&mut builder.existing);
        let plan = builder.plan;
        let sent = item.kind == ItemKind::File && !plan.files.is_empty()
            || item.kind == ItemKind::Dir && !plan.dirs.is_empty();
        if !sent {
            continue;
        }
        let files = plan.files.len() as u64;
        let bytes = plan.files.iter().map(|f| f.size).sum::<u64>();
        let dirs = (plan.dirs.len() as u64).saturating_sub(1);
        summary.files += files;
        summary.bytes = summary.bytes.saturating_add(bytes);
        summary.dirs += plan.dirs.len() as u64;
        let ssh_dir = path::join(&place.home, ".ssh");
        summary.ssh |= plan
            .dirs
            .iter()
            .chain(plan.files.iter().map(|f| &f.rel))
            .any(|rel| path::is_within(&place.resolved(rel), &ssh_dir));
        summary.items.push(DropItem {
            name: plan.name.clone(),
            kind: plan.kind,
            files,
            dirs,
            bytes,
            merge,
        });
        plans.push(plan);
    }
    summary.ssh |= path::is_within(&place.resolved, &path::join(&place.home, ".ssh"));
    summary.large = summary.files > LARGE_FILES;
    Ok(Some((summary, plans)))
}

/// Dossier présent des deux côtés : lit, niveau par niveau, les dossiers
/// du serveur qui existent aussi sur le poste, et compare leur contenu.
/// `false` : annulé.
async fn merge_tree<F: RemoteFs>(
    fs: &Arc<F>,
    builder: &mut Builder<'_>,
    item: &LocalItem,
    cancel: &AtomicBool,
    progress: &mut (dyn FnMut(u64) + Send),
) -> Result<bool, AppError> {
    let children = Children::of(item);
    let mut level = vec![item.name.clone()];
    while !level.is_empty() {
        if cancel.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let listed = for_each_limited(level, PARALLEL_REQUESTS, |rel| {
            let fs = fs.clone();
            let dir = builder.place.remote(&rel);
            async move {
                // Dossier illisible : son contenu est vérifié fichier par
                // fichier à l'envoi.
                match fs.read_dir(&dir).await {
                    Ok(entries) => Ok((rel, entries)),
                    Err(AppError::PermissionDenied { .. }) => Ok((rel, Vec::new())),
                    Err(error) => Err(error),
                }
            }
        })
        .await?;
        let mut next = Vec::new();
        for (dir, entries) in listed {
            builder.plan.dirs.push(dir.clone());
            let remote: HashMap<String, Meta> = entries.into_iter().collect();
            for file in children.files.get(dir.as_str()).into_iter().flatten() {
                builder.add_file(file, remote.get(split_rel(&file.rel).1));
            }
            for sub in children.dirs.get(dir.as_str()).into_iter().flatten() {
                match remote.get(split_rel(sub).1).map(|meta| meta.kind) {
                    None => builder.add_new_tree(sub, &children),
                    Some(EntryKind::Dir) => next.push((*sub).to_owned()),
                    Some(EntryKind::Symlink) => {
                        builder.refuse(sub, true, RefuseReason::SymlinkOnServer);
                        builder.skip_tree(sub, &children);
                    }
                    Some(_) => {
                        builder.refuse(sub, true, RefuseReason::TypeConflict);
                        builder.skip_tree(sub, &children);
                    }
                }
            }
            progress(builder.checked);
        }
        level = next;
    }
    // Ordre des dossiers à créer : parents d'abord.
    builder
        .plan
        .dirs
        .sort_by_key(|dir| dir.matches('/').count());
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::super::local::{tests::LocalDir, walk};
    use super::*;
    use crate::sftp::fs::mem::MemFs;

    const HOME: &str = "/home/deploy";

    fn place(target: &str) -> Place {
        Place {
            target: target.to_owned(),
            resolved: target.to_owned(),
            home: HOME.to_owned(),
        }
    }

    async fn plan(
        fs: &Arc<MemFs>,
        target: &str,
        paths: &[std::path::PathBuf],
    ) -> (DropPlan, Vec<ItemPlan>) {
        let scan = walk(paths, &AtomicBool::new(false), &mut |_, _| {})
            .unwrap()
            .unwrap();
        check(
            fs,
            &place(target),
            scan,
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .await
        .unwrap()
        .unwrap()
    }

    fn assets(local: &LocalDir) -> std::path::PathBuf {
        local.file("assets/index.html", b"<html>");
        local.file("assets/css/main.css", b"body{}");
        local.file("assets/fonts/a.woff", b"font");
        local.file("assets/vendor/lib.js", b"js");
        local.dir("assets/vide");
        local.0.join("assets")
    }

    #[tokio::test]
    async fn new_tree_is_created_entirely() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        let notes = local.file("notes.md", b"# notes");
        let (summary, items) = plan(&fs, "/home/deploy/app", &[assets(&local), notes]).await;

        assert_eq!(summary.dropped, 2);
        assert_eq!(summary.files, 5);
        assert_eq!(summary.dirs, 5);
        assert_eq!(summary.bytes, 6 + 6 + 4 + 2 + 7);
        assert!(summary.refused.is_empty() && summary.existing.is_empty());
        assert!(!summary.large && !summary.ssh);
        assert_eq!(summary.items[0].dirs, 4);
        assert!(!summary.items[0].merge);
        assert_eq!(items[0].dirs[0], "assets");
        assert!(items[0].dirs.contains(&"assets/vide".to_owned()));
        assert_eq!(items[1].files[0].rel, "notes.md");
    }

    #[tokio::test]
    async fn merge_reports_existing_files_and_refuses_conflicts() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.add_file("/home/deploy/depot/assets/css/main.css", b"ancien");
        fs.add_file("/home/deploy/depot/assets/fonts", b"x");
        fs.add_link("/home/deploy/depot/assets/vendor", "/tmp");
        fs.mkdir_all("/home/deploy/depot/assets/index.html");
        let (summary, items) = plan(&fs, "/home/deploy/depot", &[assets(&local)]).await;

        assert!(summary.items[0].merge);
        let refused: Vec<(&str, RefuseReason)> = summary
            .refused
            .iter()
            .map(|r| (r.path.as_str(), r.reason))
            .collect();
        assert!(refused.contains(&("assets/fonts", RefuseReason::TypeConflict)));
        assert!(refused.contains(&("assets/vendor", RefuseReason::SymlinkOnServer)));
        assert!(refused.contains(&("assets/index.html", RefuseReason::TypeConflict)));
        assert_eq!(summary.existing.len(), 1);
        assert_eq!(summary.existing[0].path, "assets/css/main.css");
        assert_eq!(summary.existing[0].remote.size, 6);
        assert_eq!(summary.existing[0].remote.modified, Some(1_760_000_000_000));
        let rels: Vec<&str> = items[0].files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, ["assets/css/main.css"]);
        assert!(items[0].files[0].exists);
        assert_eq!(summary.files, 1);
        assert!(items[0].dirs.contains(&"assets/vide".to_owned()));
        assert!(!items[0].dirs.contains(&"assets/fonts".to_owned()));
    }

    #[tokio::test]
    async fn dropped_items_in_conflict_with_the_server_are_refused() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.add_file("/home/deploy/depot/assets", b"x");
        fs.mkdir_all("/home/deploy/depot/notes.md");
        fs.add_link("/home/deploy/depot/lien.txt", "/etc/passwd");
        let notes = local.file("notes.md", b"n");
        let lien = local.file("lien.txt", b"l");
        let (summary, items) =
            plan(&fs, "/home/deploy/depot", &[assets(&local), notes, lien]).await;

        assert!(items.is_empty() && summary.items.is_empty());
        assert_eq!(summary.dropped, 3);
        let reasons: Vec<RefuseReason> = summary.refused.iter().map(|r| r.reason).collect();
        assert_eq!(
            reasons,
            [
                RefuseReason::TypeConflict,
                RefuseReason::TypeConflict,
                RefuseReason::SymlinkOnServer
            ]
        );
    }

    #[tokio::test]
    async fn authorized_keys_is_never_part_of_a_drop() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        fs.add_file("/home/deploy/.ssh/authorized_keys", b"ssh-ed25519 AAAA");
        let key = local.file("id_deploy.pub", b"ssh-ed25519 BBBB");
        let keys = local.file("authorized_keys", b"ssh-ed25519 CCCC");
        let (summary, items) = plan(&fs, "/home/deploy/.ssh", &[key, keys]).await;

        assert!(summary.ssh);
        assert_eq!(summary.refused[0].path, "authorized_keys");
        assert_eq!(summary.refused[0].reason, RefuseReason::AuthorizedKeys);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "id_deploy.pub");

        // Dossier .ssh déposé dans le dossier personnel : même refus.
        let local = LocalDir::new();
        local.file(".ssh/authorized_keys", b"x");
        local.file(".ssh/config", b"Host *");
        let (summary, items) = plan(&fs, HOME, &[local.0.join(".ssh")]).await;
        assert!(summary.ssh);
        assert_eq!(summary.refused[0].path, ".ssh/authorized_keys");
        assert_eq!(items[0].files.len(), 1);
    }

    #[tokio::test]
    async fn cancelled_check_returns_nothing() {
        let local = LocalDir::new();
        let fs = MemFs::new(HOME);
        let scan = walk(&[assets(&local)], &AtomicBool::new(false), &mut |_, _| {})
            .unwrap()
            .unwrap();
        let outcome = check(&fs, &place(HOME), scan, &AtomicBool::new(true), &|_, _| {})
            .await
            .unwrap();
        assert!(outcome.is_none());
    }
}
