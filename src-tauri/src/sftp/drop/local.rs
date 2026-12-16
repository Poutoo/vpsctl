//! Parcours des éléments déposés sur le poste, sans jamais suivre un lien
//! symbolique (`symlink_metadata`, métadonnées des entrées de dossier).
//! Bloquant : lancé hors du moteur asynchrone.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

use super::{IgnoreReason, IgnoredGroup, ItemKind, SCAN_LIMIT};
use crate::error::AppError;
use crate::sftp::transfer::PROGRESS_INTERVAL;

/// Fichier du poste. `rel` : chemin relatif au dossier de destination
/// (`urbanflow-assets/css/main.css`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalFile {
    pub rel: String,
    pub path: PathBuf,
    pub size: u64,
    /// Millisecondes depuis l'epoch Unix.
    pub modified: Option<u64>,
}

/// Élément déposé : ses dossiers (lui-même compris, parents d'abord) et ses
/// fichiers, ignorés exclus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalItem {
    pub name: String,
    pub kind: ItemKind,
    pub dirs: Vec<String>,
    pub files: Vec<LocalFile>,
}

#[derive(Debug, Default)]
pub struct LocalScan {
    pub dropped: u32,
    pub items: Vec<LocalItem>,
    pub ignored: Vec<IgnoredGroup>,
}

/// Comptes du parcours et éléments ignorés, regroupés par raison.
struct Walker<'a> {
    limit: u64,
    found: u64,
    ignored: Vec<IgnoredGroup>,
    ignored_count: u64,
    reported: Instant,
    progress: &'a mut dyn FnMut(u64, u64),
}

impl Walker<'_> {
    fn count(&mut self) -> Result<(), AppError> {
        self.found += 1;
        if self.found > self.limit {
            return Err(AppError::invalid_input(
                "Plus de 100 000 éléments : déposez un dossier plus petit ou une archive",
            ));
        }
        if self.reported.elapsed() >= PROGRESS_INTERVAL {
            self.reported = Instant::now();
            (self.progress)(self.found, self.ignored_count);
        }
        Ok(())
    }

    fn ignore(&mut self, reason: IgnoreReason, rel: &str) {
        self.ignored_count += 1;
        match self.ignored.iter_mut().find(|group| group.reason == reason) {
            Some(group) => group.count += 1,
            None => self.ignored.push(IgnoredGroup {
                reason,
                count: 1,
                example: rel.to_owned(),
            }),
        }
    }
}

fn millis(meta: &std::fs::Metadata) -> Option<u64> {
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

fn join_rel(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

/// Un fichier ordinaire peut-il être ouvert en lecture ?
fn readable(file: &Path) -> bool {
    std::fs::File::open(file).is_ok()
}

/// Parcourt les éléments déposés (chemins absolus). `progress` reçoit les
/// éléments trouvés et ignorés, au plus toutes les 200 ms. `None` : annulé.
pub fn walk(
    paths: &[PathBuf],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Option<LocalScan>, AppError> {
    walk_within(paths, SCAN_LIMIT, cancel, progress)
}

fn walk_within(
    paths: &[PathBuf],
    limit: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Option<LocalScan>, AppError> {
    let mut walker = Walker {
        limit,
        found: 0,
        ignored: Vec::new(),
        ignored_count: 0,
        reported: Instant::now() - Duration::from_secs(1),
        progress,
    };
    let mut scan = LocalScan {
        dropped: u32::try_from(paths.len()).unwrap_or(u32::MAX),
        ..LocalScan::default()
    };
    let mut names = HashSet::new();
    for path in paths {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if !path.is_absolute() {
            return Err(AppError::invalid_input(format!(
                "chemin local non absolu : {}",
                path.display()
            )));
        }
        let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            return Err(AppError::invalid_input(format!(
                "élément sans nom : {}",
                path.display()
            )));
        };
        if !names.insert(name.clone()) {
            return Err(AppError::invalid_input(format!(
                "deux éléments déposés portent le même nom : {name}"
            )));
        }
        walker.count()?;
        let meta = match std::fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(_) => {
                walker.ignore(IgnoreReason::Unreadable, &name);
                continue;
            }
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            walker.ignore(IgnoreReason::Symlink, &name);
        } else if kind.is_file() {
            if path.file_name().and_then(|n| n.to_str()).is_none() || !readable(path) {
                walker.ignore(IgnoreReason::Unreadable, &name);
                continue;
            }
            scan.items.push(LocalItem {
                files: vec![LocalFile {
                    rel: name.clone(),
                    path: path.clone(),
                    size: meta.len(),
                    modified: millis(&meta),
                }],
                name,
                kind: ItemKind::File,
                dirs: Vec::new(),
            });
        } else if kind.is_dir() {
            match walk_dir(path, &name, cancel, &mut walker)? {
                None => return Ok(None),
                Some(None) => {}
                Some(Some(item)) => scan.items.push(item),
            }
        } else {
            walker.ignore(IgnoreReason::Special, &name);
        }
    }
    (walker.progress)(walker.found, walker.ignored_count);
    scan.ignored = walker.ignored;
    Ok(Some(scan))
}

/// Parcourt un dossier déposé, niveau par niveau. `None` : annulé ;
/// `Some(None)` : dossier illisible, ignoré.
fn walk_dir(
    root: &Path,
    name: &str,
    cancel: &AtomicBool,
    walker: &mut Walker<'_>,
) -> Result<Option<Option<LocalItem>>, AppError> {
    let mut item = LocalItem {
        name: name.to_owned(),
        kind: ItemKind::Dir,
        dirs: Vec::new(),
        files: Vec::new(),
    };
    let mut queue = VecDeque::from([(root.to_path_buf(), name.to_owned())]);
    while let Some((dir, rel)) = queue.pop_front() {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => {
                walker.ignore(IgnoreReason::Unreadable, &rel);
                if rel == name {
                    return Ok(Some(None));
                }
                continue;
            }
        };
        item.dirs.push(rel.clone());
        for entry in entries {
            let Ok(entry) = entry else {
                walker.ignore(IgnoreReason::Unreadable, &rel);
                continue;
            };
            walker.count()?;
            let child_name = entry.file_name();
            let child_rel = join_rel(&rel, &child_name.to_string_lossy());
            // Nom qui n'est pas de l'UTF-8 (Linux) : impossible à reproduire
            // fidèlement sur le serveur.
            if child_name.to_str().is_none() {
                walker.ignore(IgnoreReason::Unreadable, &child_rel);
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                walker.ignore(IgnoreReason::Unreadable, &child_rel);
                continue;
            };
            let kind = meta.file_type();
            let child = entry.path();
            if kind.is_symlink() {
                walker.ignore(IgnoreReason::Symlink, &child_rel);
            } else if kind.is_dir() {
                queue.push_back((child, child_rel));
            } else if kind.is_file() {
                if readable(&child) {
                    item.files.push(LocalFile {
                        rel: child_rel,
                        path: child,
                        size: meta.len(),
                        modified: millis(&meta),
                    });
                } else {
                    walker.ignore(IgnoreReason::Unreadable, &child_rel);
                }
            } else {
                walker.ignore(IgnoreReason::Special, &child_rel);
            }
        }
    }
    Ok(Some(Some(item)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Dossier local temporaire, supprimé à la fin du test.
    pub(crate) struct LocalDir(pub PathBuf);

    impl LocalDir {
        pub(crate) fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("vpsctl-drop-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        pub(crate) fn file(&self, rel: &str, content: &[u8]) -> PathBuf {
            let file = self.0.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, content).unwrap();
            file
        }

        pub(crate) fn dir(&self, rel: &str) -> PathBuf {
            let dir = self.0.join(rel);
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }
    }

    impl Drop for LocalDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn run(paths: &[PathBuf]) -> Result<Option<LocalScan>, AppError> {
        walk(paths, &AtomicBool::new(false), &mut |_, _| {})
    }

    fn rels(item: &LocalItem) -> Vec<&str> {
        let mut rels: Vec<&str> = item.files.iter().map(|f| f.rel.as_str()).collect();
        rels.sort_unstable();
        rels
    }

    #[test]
    fn walks_files_and_folders_parents_first() {
        let local = LocalDir::new();
        local.file("assets/index.html", b"<html>");
        local.file("assets/css/main.css", b"body{}");
        local.dir("assets/vide");
        let notes = local.file("notes.md", b"# notes");

        let scan = run(&[local.0.join("assets"), notes]).unwrap().unwrap();
        assert_eq!(scan.dropped, 2);
        let assets = &scan.items[0];
        assert_eq!(assets.kind, ItemKind::Dir);
        assert_eq!(assets.dirs[0], "assets");
        let mut dirs = assets.dirs.clone();
        dirs.sort();
        assert_eq!(dirs, ["assets", "assets/css", "assets/vide"]);
        assert_eq!(rels(assets), ["assets/css/main.css", "assets/index.html"]);
        let notes = &scan.items[1];
        assert_eq!(notes.kind, ItemKind::File);
        assert_eq!(notes.files[0].rel, "notes.md");
        assert_eq!(notes.files[0].size, 7);
        assert!(notes.files[0].modified.is_some());
        assert!(scan.ignored.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn links_and_special_files_are_ignored_never_followed() {
        let local = LocalDir::new();
        local.file("assets/img/a.png", b"png");
        std::os::unix::fs::symlink(local.0.join("assets/img"), local.0.join("assets/current"))
            .unwrap();
        std::os::unix::fs::symlink(local.0.join("assets"), local.0.join("lien")).unwrap();

        let scan = run(&[local.0.join("assets"), local.0.join("lien")])
            .unwrap()
            .unwrap();
        assert_eq!(scan.items.len(), 1);
        assert_eq!(rels(&scan.items[0]), ["assets/img/a.png"]);
        assert_eq!(scan.ignored.len(), 1);
        assert_eq!(scan.ignored[0].reason, IgnoreReason::Symlink);
        assert_eq!(scan.ignored[0].count, 2);
        assert_eq!(scan.ignored[0].example, "assets/current");
    }

    #[test]
    fn missing_paths_are_ignored_and_relative_paths_refused() {
        let local = LocalDir::new();
        let scan = run(&[local.0.join("absent")]).unwrap().unwrap();
        assert!(scan.items.is_empty());
        assert_eq!(scan.ignored[0].reason, IgnoreReason::Unreadable);
        assert!(run(&[PathBuf::from("relatif")]).is_err());
    }

    #[test]
    fn duplicate_names_are_refused() {
        let local = LocalDir::new();
        let a = local.file("a/notes.md", b"a");
        let b = local.file("b/notes.md", b"b");
        assert!(matches!(run(&[a, b]), Err(AppError::InvalidInput { .. })));
    }

    #[test]
    fn too_many_entries_are_refused() {
        let local = LocalDir::new();
        local.file("assets/a.txt", b"a");
        local.file("assets/b.txt", b"b");
        let paths = [local.0.join("assets")];
        let cancel = AtomicBool::new(false);
        assert!(walk_within(&paths, 3, &cancel, &mut |_, _| {}).is_ok());
        let refused = walk_within(&paths, 2, &cancel, &mut |_, _| {});
        assert!(
            matches!(refused, Err(AppError::InvalidInput { message }) if message.starts_with("Plus de 100 000 éléments"))
        );
    }

    #[test]
    fn cancelled_walk_returns_nothing() {
        let local = LocalDir::new();
        local.file("assets/a.txt", b"a");
        let cancel = AtomicBool::new(true);
        let scan = walk(&[local.0.join("assets")], &cancel, &mut |_, _| {}).unwrap();
        assert!(scan.is_none());
    }
}
