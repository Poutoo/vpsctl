//! Exécution des outils appelés par Claude, à partir d'un instantané de la
//! liaison et des réglages : fonctions pures, sans canal ni SSH.

use atlas_mcp::{messages, tools};
use serde_json::{json, Value};

use super::settings::{McpSettings, EXCLUDED};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkState {
    None,
    Connected,
    /// `since` : millisecondes depuis l'epoch Unix.
    Lost {
        since: u64,
    },
}

/// Profil de la liaison en cours ou perdue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRef {
    pub id: String,
    pub name: String,
    pub user: String,
    pub host: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkSnapshot {
    pub link: LinkState,
    pub profile: Option<ProfileRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok(Value),
    Refused(String),
    Error(String),
}

pub fn execute(
    tool: &str,
    arguments: &Value,
    snapshot: &LinkSnapshot,
    settings: &McpSettings,
    version: &str,
) -> Outcome {
    if !tools::is_known(tool) {
        return Outcome::Refused(messages::unknown_tool(tool));
    }
    if !tools::has_no_arguments(arguments) {
        return Outcome::Refused(messages::UNEXPECTED_ARGUMENTS.into());
    }
    Outcome::Ok(atlas_status(snapshot, settings, version))
}

/// Un profil non exposé ne révèle ni nom, ni hôte, ni périmètre.
fn atlas_status(snapshot: &LinkSnapshot, settings: &McpSettings, version: &str) -> Value {
    let profile = snapshot.profile.as_ref();
    let access = profile.and_then(|p| settings.exposed(&p.id));
    let (link, lost_since) = match snapshot.link {
        LinkState::None => ("none", None),
        LinkState::Connected => ("connected", None),
        LinkState::Lost { since } => ("lost", Some(iso_utc(since))),
    };
    json!({
        "atlas": version,
        "link": link,
        "lostSince": lost_since,
        "exposed": access.is_some(),
        "profile": access.and(profile).map(|p| json!({
            "name": p.name,
            "user": p.user,
            "host": p.host,
        })),
        "folders": access.map(|a| a.folders.clone()).unwrap_or_default(),
        "excluded": [EXCLUDED],
        "services": access.map(|a| a.services),
    })
}

/// Date et heure UTC au format ISO 8601 (`2026-12-18T21:42:10Z`).
pub fn iso_utc(ms: u64) -> String {
    let secs = ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Jours depuis 1970-01-01 vers date civile (algorithme de H. Hinnant).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::settings::{ProfileAccess, ServiceFamilies};

    fn vps() -> ProfileRef {
        ProfileRef {
            id: "p1".into(),
            name: "vps-prod-01".into(),
            user: "deploy".into(),
            host: "51.178.42.17".into(),
        }
    }

    fn exposed() -> McpSettings {
        let mut settings = McpSettings {
            enabled: true,
            ..Default::default()
        };
        settings.profiles.insert(
            "p1".into(),
            ProfileAccess {
                exposed: true,
                folders: vec!["~/app".into(), "/srv/www".into()],
                services: ServiceFamilies {
                    compose: false,
                    ..ServiceFamilies::ALL
                },
            },
        );
        settings
    }

    fn status(snapshot: &LinkSnapshot, settings: &McpSettings) -> Value {
        match execute("atlas_status", &json!({}), snapshot, settings, "1.6.0") {
            Outcome::Ok(value) => value,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_exposed_profile_gives_its_perimeter() {
        let snapshot = LinkSnapshot {
            link: LinkState::Connected,
            profile: Some(vps()),
        };
        assert_eq!(
            status(&snapshot, &exposed()),
            json!({
                "atlas": "1.6.0",
                "link": "connected",
                "lostSince": null,
                "exposed": true,
                "profile": { "name": "vps-prod-01", "user": "deploy", "host": "51.178.42.17" },
                "folders": ["~/app", "/srv/www"],
                "excluded": ["~/.ssh"],
                "services": { "docker": true, "systemd": true, "compose": false },
            })
        );
    }

    #[test]
    fn a_profile_not_exposed_reveals_nothing() {
        let snapshot = LinkSnapshot {
            link: LinkState::Connected,
            profile: Some(vps()),
        };
        let mut settings = exposed();
        settings.profiles.get_mut("p1").unwrap().exposed = false;
        let value = status(&snapshot, &settings);
        assert_eq!(value["exposed"], false);
        assert_eq!(value["profile"], Value::Null);
        assert_eq!(value["folders"], json!([]));
        assert_eq!(value["services"], Value::Null);
        let text = value.to_string();
        assert!(!text.contains("vps-prod-01") && !text.contains("51.178"));
    }

    #[test]
    fn no_link_and_lost_link() {
        let none = LinkSnapshot {
            link: LinkState::None,
            profile: None,
        };
        assert_eq!(status(&none, &exposed())["link"], "none");
        let lost = LinkSnapshot {
            link: LinkState::Lost {
                since: 1_797_627_730_000,
            },
            profile: Some(vps()),
        };
        let value = status(&lost, &exposed());
        assert_eq!(value["link"], "lost");
        assert_eq!(value["lostSince"], "2026-12-18T21:02:10Z");
        assert_eq!(value["exposed"], true);
    }

    #[test]
    fn unknown_tools_and_arguments_are_refused() {
        let none = LinkSnapshot {
            link: LinkState::None,
            profile: None,
        };
        let settings = McpSettings::default();
        assert_eq!(
            execute("atlas_lire", &Value::Null, &none, &settings, "1"),
            Outcome::Refused("Outil inconnu : atlas_lire.".into())
        );
        assert_eq!(
            execute("atlas_status", &json!({ "x": 1 }), &none, &settings, "1"),
            Outcome::Refused("Cet outil ne prend aucun argument.".into())
        );
    }

    #[test]
    fn dates_are_iso_utc() {
        assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_utc(951_782_400_000), "2000-02-29T00:00:00Z");
        assert_eq!(iso_utc(1_797_627_730_999), "2026-12-18T21:02:10Z");
    }
}
