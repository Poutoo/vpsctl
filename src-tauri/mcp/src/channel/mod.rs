//! Canal local entre Atlas et ses relais, réservé au compte : tube nommé
//! sous Windows, socket Unix sous Linux. Aucun port réseau.
//!
//! - Windows : `\\.\pipe\atlas-vps-mcp-<SID>`, liste d'accès limitée au SID
//!   du compte (qui en est aussi le propriétaire), clients distants refusés,
//!   première instance exigée. Le relais vérifie le propriétaire du tube.
//! - Linux : `$XDG_RUNTIME_DIR/atlas-vps/mcp.sock`, dossier `0700`, socket
//!   `0600` ; chaque côté vérifie l'UID de l'autre (`SO_PEERCRED`).
//!
//! `ATLAS_MCP_INSTANCE` (tests E2E) sépare le canal d'une instance : le nom
//! reçoit un suffixe, les règles d'accès restent les mêmes.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
pub use unix::{connect, ClientStream, Listener, ServerStream};
#[cfg(windows)]
pub use windows::{connect, ClientStream, Listener, ServerStream};

/// Canal déjà ouvert par une autre instance d'Atlas.
pub const IN_USE: &str =
    "Le canal local est déjà utilisé, probablement par une autre fenêtre d'Atlas.";

/// Variable d'environnement qui sépare le canal d'une instance de test.
pub const INSTANCE_VAR: &str = "ATLAS_MCP_INSTANCE";

/// Suffixe du nom du canal : `-<instance>` pour une valeur de 1 à 32
/// caractères `[a-z0-9-]`, rien sinon.
fn instance_suffix(value: Option<String>) -> String {
    match value {
        Some(value)
            if (1..=32).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') =>
        {
            format!("-{value}")
        }
        _ => String::new(),
    }
}

fn instance() -> String {
    instance_suffix(std::env::var(INSTANCE_VAR).ok())
}

#[cfg(test)]
mod tests {
    use super::instance_suffix;

    #[test]
    fn only_a_short_plain_instance_names_the_channel() {
        assert_eq!(instance_suffix(Some("e2e".into())), "-e2e");
        assert_eq!(instance_suffix(None), "");
        assert_eq!(instance_suffix(Some(String::new())), "");
        assert_eq!(instance_suffix(Some("E2E".into())), "");
        assert_eq!(instance_suffix(Some("../x".into())), "");
        assert_eq!(instance_suffix(Some("a".repeat(33))), "");
    }
}
