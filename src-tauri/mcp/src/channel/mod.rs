//! Canal local entre Atlas et ses relais, réservé au compte : tube nommé
//! sous Windows, socket Unix sous Linux. Aucun port réseau.
//!
//! - Windows : `\\.\pipe\atlas-vps-mcp-<SID>`, liste d'accès limitée au SID
//!   du compte (qui en est aussi le propriétaire), clients distants refusés,
//!   première instance exigée. Le relais vérifie le propriétaire du tube.
//! - Linux : `$XDG_RUNTIME_DIR/atlas-vps/mcp.sock`, dossier `0700`, socket
//!   `0600` ; chaque côté vérifie l'UID de l'autre (`SO_PEERCRED`).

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
