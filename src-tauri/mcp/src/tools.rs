//! Outils exposés à Claude. La liste est servie par le relais, même quand
//! Atlas est fermé ; l'exécution a lieu dans Atlas.

use serde_json::{json, Map, Value};

pub const ATLAS_STATUS: &str = "atlas_status";

pub struct ToolDef {
    pub name: &'static str,
    pub title: &'static str,
    pub description: &'static str,
}

pub const TOOLS: &[ToolDef] = &[ToolDef {
    name: ATLAS_STATUS,
    title: "État d'Atlas",
    description: "État de la liaison SSH d'Atlas et périmètre d'accès du profil connecté : \
                  nom, utilisateur et hôte s'il est exposé, dossiers accessibles (~/.ssh \
                  toujours exclu) et familles de services visibles. Lecture seule.",
}];

/// Schéma d'entrée commun : aucun argument.
pub fn input_schema() -> Map<String, Value> {
    match json!({ "type": "object", "properties": {}, "additionalProperties": false }) {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

pub fn is_known(name: &str) -> bool {
    TOOLS.iter().any(|tool| tool.name == name)
}

/// Arguments d'un outil sans paramètre : rien, `null` ou un objet vide.
pub fn has_no_arguments(arguments: &Value) -> bool {
    match arguments {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_atlas_status_is_known() {
        assert!(is_known("atlas_status"));
        assert!(!is_known("atlas_lire"));
    }

    #[test]
    fn arguments_must_be_empty() {
        assert!(has_no_arguments(&Value::Null));
        assert!(has_no_arguments(&json!({})));
        assert!(!has_no_arguments(&json!({ "x": 1 })));
        assert!(!has_no_arguments(&json!([])));
    }
}
