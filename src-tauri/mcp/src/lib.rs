//! Bibliothèque partagée entre Atlas et son relais MCP `atlas-mcp` :
//! protocole par lignes JSON, canal local réservé au compte, définition des
//! outils et messages renvoyés à Claude.

pub mod channel;
pub mod messages;
pub mod protocol;
pub mod tools;
