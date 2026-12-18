//! Protocole entre le relais et Atlas : une ligne JSON par message, 1 Mio au
//! plus. Voir `docs/04-contrat-commandes.md`, « Accès pour Claude (MCP) ».

use std::io;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};

/// Version du protocole : le relais et Atlas viennent du même installateur.
pub const PROTOCOL: u32 = 1;
pub const MAX_LINE: usize = 1024 * 1024;
const NAME_MAX: usize = 64;
const VERSION_MAX: usize = 32;

/// Client MCP déclaré par Claude à l'initialisation (`clientInfo`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
}

impl ClientInfo {
    /// Valeurs affichées dans Atlas : sans caractère de contrôle, bornées.
    pub fn sanitized(&self) -> Self {
        Self {
            name: clean(&self.name, NAME_MAX),
            version: clean(&self.version, VERSION_MAX),
        }
    }
}

fn clean(value: &str, max: usize) -> String {
    value
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToAtlas {
    /// Premier message. Le client n'est connu qu'après l'initialisation MCP.
    Hello {
        protocol: u32,
        client: Option<ClientInfo>,
    },
    /// Client connu après coup.
    Client { client: ClientInfo },
    Call {
        id: u64,
        tool: String,
        #[serde(default)]
        arguments: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToRelay {
    Welcome {
        atlas: String,
    },
    /// Suivi de la fermeture de la connexion.
    Refused {
        message: String,
    },
    Result {
        id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message: Option<String>,
    },
}

impl ToRelay {
    pub fn success(id: u64, content: Value) -> Self {
        Self::Result {
            id,
            ok: true,
            content: Some(content),
            message: None,
        }
    }

    pub fn failure(id: u64, message: impl Into<String>) -> Self {
        Self::Result {
            id,
            ok: false,
            content: None,
            message: Some(message.into()),
        }
    }
}

/// Message encodé, fin de ligne comprise.
pub fn encode<T: Serialize>(message: &T) -> Vec<u8> {
    let mut line = serde_json::to_vec(message).expect("message sérialisable");
    line.push(b'\n');
    line
}

/// Lecture des messages d'un flux, une ligne à la fois.
pub struct LineReader<R> {
    inner: BufReader<R>,
    line: Vec<u8>,
}

impl<R: AsyncRead + Unpin> LineReader<R> {
    pub fn new(reader: R) -> Self {
        Self {
            inner: BufReader::new(reader),
            line: Vec::new(),
        }
    }

    /// Message suivant, `None` en fin de flux. Une ligne trop longue ou
    /// illisible est une erreur : l'appelant ferme la connexion.
    pub async fn next<T: DeserializeOwned>(&mut self) -> io::Result<Option<T>> {
        self.line.clear();
        loop {
            let available = self.inner.fill_buf().await?;
            if available.is_empty() {
                return if self.line.is_empty() {
                    Ok(None)
                } else {
                    Err(io::Error::from(io::ErrorKind::UnexpectedEof))
                };
            }
            let (chunk, done) = match available.iter().position(|&b| b == b'\n') {
                Some(end) => (&available[..end], end + 1),
                None => (available, available.len()),
            };
            if self.line.len() + chunk.len() > MAX_LINE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "ligne trop longue",
                ));
            }
            self.line.extend_from_slice(chunk);
            let complete = done > chunk.len();
            self.inner.consume(done);
            if complete {
                return serde_json::from_slice(&self.line)
                    .map(Some)
                    .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    async fn read_all(bytes: &[u8]) -> Vec<io::Result<Option<ToAtlas>>> {
        let mut reader = LineReader::new(bytes);
        let mut out = Vec::new();
        loop {
            let next = reader.next::<ToAtlas>().await;
            let stop = !matches!(next, Ok(Some(_)));
            out.push(next);
            if stop {
                return out;
            }
        }
    }

    #[test]
    fn messages_have_the_documented_shape() {
        let hello = ToAtlas::Hello {
            protocol: PROTOCOL,
            client: Some(ClientInfo {
                name: "claude-code".into(),
                version: "2.4.0".into(),
            }),
        };
        assert_eq!(
            serde_json::to_value(&hello).unwrap(),
            json!({ "type": "hello", "protocol": 1, "client": { "name": "claude-code", "version": "2.4.0" } })
        );
        assert_eq!(
            serde_json::to_value(ToRelay::failure(3, "non")).unwrap(),
            json!({ "type": "result", "id": 3, "ok": false, "message": "non" })
        );
        assert_eq!(
            serde_json::to_value(ToRelay::success(4, json!({ "a": 1 }))).unwrap(),
            json!({ "type": "result", "id": 4, "ok": true, "content": { "a": 1 } })
        );
        let call: ToAtlas =
            serde_json::from_value(json!({ "type": "call", "id": 1, "tool": "atlas_status" }))
                .unwrap();
        assert_eq!(
            call,
            ToAtlas::Call {
                id: 1,
                tool: "atlas_status".into(),
                arguments: Value::Null
            }
        );
    }

    #[tokio::test]
    async fn lines_are_read_one_message_at_a_time() {
        let mut bytes = encode(&ToAtlas::Client {
            client: ClientInfo {
                name: "a".into(),
                version: "1".into(),
            },
        });
        bytes.extend(encode(&ToAtlas::Call {
            id: 2,
            tool: "atlas_status".into(),
            arguments: json!({}),
        }));
        let out = read_all(&bytes).await;
        assert_eq!(out.len(), 3);
        assert!(matches!(out[1], Ok(Some(ToAtlas::Call { id: 2, .. }))));
        assert!(matches!(out[2], Ok(None)));
    }

    #[tokio::test]
    async fn an_oversized_or_invalid_line_is_an_error() {
        let long = vec![b'x'; MAX_LINE + 1];
        assert!(read_all(&long).await[0].is_err());
        assert!(read_all(b"pas du json\n").await[0].is_err());
        assert!(read_all(b"{\"type\":\"hello\"").await[0].is_err());
    }

    #[test]
    fn client_info_is_cleaned_for_display() {
        let raw = ClientInfo {
            name: format!("claude\u{1b}[31m-code{}", "x".repeat(100)),
            version: " 2.4\n".into(),
        };
        let clean = raw.sanitized();
        assert!(clean.name.starts_with("claude[31m-code"));
        assert_eq!(clean.name.chars().count(), NAME_MAX);
        assert_eq!(clean.version, "2.4");
    }
}
