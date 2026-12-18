//! Messages d'erreur renvoyés à Claude, en français.

pub const ATLAS_UNREACHABLE: &str =
    "Atlas n'est pas ouvert, ou l'accès pour Claude est désactivé (Réglages › Claude).";
pub const TIMEOUT: &str = "Atlas n'a pas répondu à temps.";
pub const PROTOCOL_MISMATCH: &str =
    "Versions différentes d'Atlas et d'atlas-mcp : redémarrez Claude après la mise à jour d'Atlas.";
pub const TOO_MANY_RELAYS: &str = "Trop de clients Claude sont reliés à Atlas.";
pub const UNEXPECTED_ARGUMENTS: &str = "Cet outil ne prend aucun argument.";

pub fn unknown_tool(name: &str) -> String {
    format!("Outil inconnu : {name}.")
}
