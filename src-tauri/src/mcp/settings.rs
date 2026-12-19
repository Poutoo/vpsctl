//! Réglages de l'accès pour Claude (`mcp.json`) : activation, profils
//! exposés et leur périmètre. Lecture tolérante comme `preferences.json` ;
//! écriture atomique, la valeur en mémoire ne change qu'après réussite.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::config::{has_control_chars, write_json_atomic};
use crate::error::AppError;

const FILE_NAME: &str = "mcp.json";
const FILE_VERSION: u32 = 1;
const PATH_MAX: usize = 4096;
pub const FOLDERS_MAX: usize = 32;
/// Toujours hors du périmètre, quel que soit le dossier accessible.
pub const EXCLUDED: &str = "~/.ssh";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ServiceFamilies {
    pub docker: bool,
    pub systemd: bool,
    pub compose: bool,
}

impl ServiceFamilies {
    pub const ALL: Self = Self {
        docker: true,
        systemd: true,
        compose: true,
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileAccess {
    pub exposed: bool,
    pub folders: Vec<String>,
    pub services: ServiceFamilies,
}

impl ProfileAccess {
    /// Périmètre donné à un profil exposé pour la première fois.
    fn first_exposure() -> Self {
        Self {
            exposed: true,
            folders: vec!["~".into()],
            services: ServiceFamilies::ALL,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct McpSettings {
    pub enabled: bool,
    pub profiles: BTreeMap<String, ProfileAccess>,
}

impl McpSettings {
    /// Périmètre du profil s'il est exposé.
    pub fn exposed(&self, profile_id: &str) -> Option<&ProfileAccess> {
        self.profiles
            .get(profile_id)
            .filter(|access| access.exposed)
    }
}

#[derive(Serialize)]
struct SettingsFile<'a> {
    version: u32,
    #[serde(flatten)]
    settings: &'a McpSettings,
}

fn parse(content: &str) -> McpSettings {
    let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(content) else {
        return McpSettings::default();
    };
    let enabled = fields
        .get("enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let profiles = fields
        .get("profiles")
        .and_then(Value::as_object)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(id, value)| {
                    let access = serde_json::from_value::<ProfileAccess>(value.clone()).ok()?;
                    let folders = access
                        .folders
                        .iter()
                        .map(|folder| normalize_folder(folder))
                        .collect::<Result<Vec<_>, _>>()
                        .ok()?;
                    Some((id.clone(), ProfileAccess { folders, ..access }))
                })
                .collect()
        })
        .unwrap_or_default();
    McpSettings { enabled, profiles }
}

/// Dossier accessible écrit comme `/…`, `~` ou `~/…`, normalisé (barres
/// répétées ou finale retirées). Refusé avec sa raison sinon.
pub fn normalize_folder(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("Indiquez un dossier.".into());
    }
    if raw.len() > PATH_MAX || has_control_chars(raw) {
        return Err("Chemin invalide.".into());
    }
    let (root, rest) = if raw == "~" {
        ("~", "")
    } else if let Some(rest) = raw.strip_prefix("~/") {
        ("~", rest)
    } else if let Some(rest) = raw.strip_prefix('/') {
        ("", rest)
    } else {
        return Err("Chemin absolu (/…) ou depuis le dossier personnel (~/…).".into());
    };
    let parts: Vec<&str> = rest.split('/').filter(|part| !part.is_empty()).collect();
    if parts.iter().any(|part| *part == "." || *part == "..") {
        return Err("Les composants . et .. ne sont pas acceptés.".into());
    }
    if parts.contains(&".ssh") {
        return Err(format!("{EXCLUDED} est toujours exclu."));
    }
    if root.is_empty() && parts.is_empty() {
        return Err("/ est trop large : choisissez un dossier.".into());
    }
    Ok(match (root, parts.is_empty()) {
        ("~", true) => "~".into(),
        _ => format!("{root}/{}", parts.join("/")),
    })
}

/// Liste complète des dossiers d'un profil : normalisée, sans doublon.
pub fn normalize_folders(raw: &[String]) -> Result<Vec<String>, String> {
    let mut folders: Vec<String> = Vec::new();
    for folder in raw {
        let clean =
            normalize_folder(folder).map_err(|reason| format!("{}{reason}", quoted(folder)))?;
        if !folders.contains(&clean) {
            folders.push(clean);
        }
    }
    if folders.len() > FOLDERS_MAX {
        return Err(format!("{FOLDERS_MAX} dossiers au plus."));
    }
    Ok(folders)
}

fn quoted(folder: &str) -> String {
    let folder = folder.trim();
    if folder.is_empty() {
        String::new()
    } else {
        format!("{folder} : ")
    }
}

pub struct SettingsStore {
    path: PathBuf,
    current: Mutex<McpSettings>,
}

impl SettingsStore {
    pub fn load(config_dir: &Path) -> Self {
        let path = config_dir.join(FILE_NAME);
        let current = fs::read_to_string(&path)
            .map(|content| parse(&content))
            .unwrap_or_default();
        Self {
            path,
            current: Mutex::new(current),
        }
    }

    fn lock(&self) -> MutexGuard<'_, McpSettings> {
        self.current
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn get(&self) -> McpSettings {
        self.lock().clone()
    }

    /// Applique `change` à une copie, l'écrit, puis la garde en mémoire.
    fn update(&self, change: impl FnOnce(&mut McpSettings)) -> Result<McpSettings, AppError> {
        let mut current = self.lock();
        let mut next = current.clone();
        change(&mut next);
        if next != *current {
            write_json_atomic(
                &self.path,
                &SettingsFile {
                    version: FILE_VERSION,
                    settings: &next,
                },
                "des réglages de l'accès pour Claude",
            )?;
            *current = next.clone();
        }
        Ok(next)
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<McpSettings, AppError> {
        self.update(|settings| settings.enabled = enabled)
    }

    pub fn set_exposed(&self, profile_id: &str, exposed: bool) -> Result<McpSettings, AppError> {
        self.update(|settings| match settings.profiles.get_mut(profile_id) {
            Some(access) => access.exposed = exposed,
            None if exposed => {
                settings
                    .profiles
                    .insert(profile_id.to_string(), ProfileAccess::first_exposure());
            }
            None => {}
        })
    }

    pub fn set_folders(
        &self,
        profile_id: &str,
        folders: &[String],
    ) -> Result<McpSettings, AppError> {
        let folders = normalize_folders(folders).map_err(AppError::invalid_input)?;
        let access = self.exposed_entry(profile_id)?;
        self.update(|settings| {
            settings
                .profiles
                .insert(profile_id.to_string(), ProfileAccess { folders, ..access });
        })
    }

    pub fn set_services(
        &self,
        profile_id: &str,
        services: ServiceFamilies,
    ) -> Result<McpSettings, AppError> {
        let access = self.exposed_entry(profile_id)?;
        self.update(|settings| {
            settings
                .profiles
                .insert(profile_id.to_string(), ProfileAccess { services, ..access });
        })
    }

    /// Le périmètre ne se règle que sur un profil exposé.
    fn exposed_entry(&self, profile_id: &str) -> Result<ProfileAccess, AppError> {
        self.lock()
            .exposed(profile_id)
            .cloned()
            .ok_or_else(|| AppError::invalid_input("Exposez le profil pour régler son périmètre."))
    }

    pub fn forget_profile(&self, profile_id: &str) -> Result<McpSettings, AppError> {
        self.update(|settings| {
            settings.profiles.remove(profile_id);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vpsctl-mcp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_are_normalized() {
        assert_eq!(normalize_folder("~").unwrap(), "~");
        assert_eq!(normalize_folder("~/").unwrap(), "~");
        assert_eq!(normalize_folder(" ~/app/ ").unwrap(), "~/app");
        assert_eq!(normalize_folder("/srv//www/").unwrap(), "/srv/www");
    }

    #[test]
    fn folders_are_refused_with_their_reason() {
        let reason = |raw| normalize_folder(raw).unwrap_err();
        assert_eq!(reason("/"), "/ est trop large : choisissez un dossier.");
        assert_eq!(reason("//"), "/ est trop large : choisissez un dossier.");
        assert_eq!(reason("~/.ssh"), "~/.ssh est toujours exclu.");
        assert_eq!(reason("~/.ssh/deploy"), "~/.ssh est toujours exclu.");
        assert_eq!(reason("/home/deploy/.ssh"), "~/.ssh est toujours exclu.");
        assert_eq!(
            reason("relatif"),
            "Chemin absolu (/…) ou depuis le dossier personnel (~/…)."
        );
        assert_eq!(
            reason("~user/app"),
            "Chemin absolu (/…) ou depuis le dossier personnel (~/…)."
        );
        assert_eq!(
            reason("~/app/../etc"),
            "Les composants . et .. ne sont pas acceptés."
        );
        assert_eq!(
            reason("/srv/./www"),
            "Les composants . et .. ne sont pas acceptés."
        );
        assert_eq!(reason(""), "Indiquez un dossier.");
        assert_eq!(reason("/srv/\u{7}"), "Chemin invalide.");
        assert_eq!(
            reason(&format!("/{}", "a".repeat(PATH_MAX))),
            "Chemin invalide."
        );
    }

    #[test]
    fn a_folder_list_is_deduplicated_bounded_and_names_the_refused_folder() {
        let list = |items: &[&str]| {
            normalize_folders(&items.iter().map(|s| s.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(
            list(&["~/app", "~/app/", "/srv/www"]).unwrap(),
            ["~/app", "/srv/www"]
        );
        assert_eq!(
            list(&["~/app", "/"]).unwrap_err(),
            "/ : / est trop large : choisissez un dossier."
        );
        let many: Vec<String> = (0..=FOLDERS_MAX).map(|i| format!("/d{i}")).collect();
        assert_eq!(
            normalize_folders(&many).unwrap_err(),
            "32 dossiers au plus."
        );
    }

    #[test]
    fn reading_is_tolerant() {
        assert_eq!(parse("pas du json"), McpSettings::default());
        let settings = parse(
            r#"{ "version": 1, "enabled": true, "profiles": {
                "a": { "exposed": true, "folders": ["~/app/"], "services": { "docker": true, "systemd": false, "compose": true } },
                "b": { "exposed": "oui" },
                "c": { "exposed": true, "folders": ["/"], "services": { "docker": true, "systemd": true, "compose": true } }
            } }"#,
        );
        assert!(settings.enabled);
        assert_eq!(settings.profiles.len(), 1);
        assert_eq!(settings.profiles["a"].folders, ["~/app"]);
        assert!(!settings.profiles["a"].services.systemd);
    }

    #[test]
    fn exposure_perimeter_and_persistence() {
        let dir = temp_dir("reglages");
        let store = SettingsStore::load(&dir);
        assert_eq!(store.get(), McpSettings::default());
        assert!(store.set_folders("p", &["~/app".into()]).is_err());

        store.set_enabled(true).unwrap();
        let settings = store.set_exposed("p", true).unwrap();
        assert_eq!(settings.profiles["p"], ProfileAccess::first_exposure());

        store
            .set_folders("p", &["~/app".into(), "/srv/www/".into()])
            .unwrap();
        store
            .set_services(
                "p",
                ServiceFamilies {
                    compose: false,
                    ..ServiceFamilies::ALL
                },
            )
            .unwrap();
        let hidden = store.set_exposed("p", false).unwrap();
        assert!(hidden.exposed("p").is_none());
        let shown = store.set_exposed("p", true).unwrap();
        assert_eq!(shown.profiles["p"].folders, ["~/app", "/srv/www"]);

        let reloaded = SettingsStore::load(&dir).get();
        assert_eq!(reloaded, shown);
        let written = fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        assert!(written.contains("\"version\": 1") || written.contains("\"version\":1"));

        store.forget_profile("p").unwrap();
        assert!(SettingsStore::load(&dir).get().profiles.is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
