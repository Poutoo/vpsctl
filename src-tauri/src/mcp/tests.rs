use std::sync::Mutex as SyncMutex;

use atlas_mcp::protocol::{ClientInfo, LineReader, ToAtlas, ToRelay, PROTOCOL};
use serde_json::json;
use tokio::io::{AsyncWriteExt, DuplexStream};

use super::tools::{LinkSnapshot, LinkState, ProfileRef};
use super::*;

struct FakeLink(LinkSnapshot);

impl LinkSource for FakeLink {
    fn snapshot(&self) -> BoxFuture<'_, LinkSnapshot> {
        Box::pin(async move { self.0.clone() })
    }
}

struct Harness {
    hub: McpHub,
    dir: PathBuf,
    statuses: Arc<SyncMutex<Vec<McpStatus>>>,
    entries: Arc<SyncMutex<Vec<JournalEntry>>>,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn harness(name: &str) -> Harness {
    let dir = std::env::temp_dir().join(format!("vpsctl-hub-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let statuses: Arc<SyncMutex<Vec<McpStatus>>> = Arc::default();
    let entries: Arc<SyncMutex<Vec<JournalEntry>>> = Arc::default();
    let link = FakeLink(LinkSnapshot {
        link: LinkState::Connected,
        profile: Some(ProfileRef {
            id: "p1".into(),
            name: "vps-prod-01".into(),
            user: "deploy".into(),
            host: "51.178.42.17".into(),
        }),
    });
    let (s, e) = (statuses.clone(), entries.clone());
    let hub = McpHub::new(
        &dir,
        "1.6.0",
        Arc::new(link),
        Arc::new(move |status| s.lock().unwrap().push(status)),
        Arc::new(move |entry| e.lock().unwrap().push(entry)),
    );
    hub.shared.settings.set_enabled(true).unwrap();
    hub.shared.settings.set_exposed("p1", true).unwrap();
    Harness {
        hub,
        dir,
        statuses,
        entries,
    }
}

struct Peer {
    reader: LineReader<tokio::io::ReadHalf<DuplexStream>>,
    writer: tokio::io::WriteHalf<DuplexStream>,
}

impl Peer {
    async fn send(&mut self, message: &ToAtlas) {
        self.writer.write_all(&encode(message)).await.unwrap();
    }

    async fn next(&mut self) -> Option<ToRelay> {
        self.reader.next::<ToRelay>().await.unwrap()
    }
}

fn connect(harness: &Harness) -> (Peer, JoinHandle<()>) {
    let (ours, theirs) = tokio::io::duplex(64 * 1024);
    let task = tokio::spawn(relay(theirs, harness.hub.shared.clone()));
    let (read, writer) = tokio::io::split(ours);
    (
        Peer {
            reader: LineReader::new(read),
            writer,
        },
        task,
    )
}

fn hello(name: &str) -> ToAtlas {
    ToAtlas::Hello {
        protocol: PROTOCOL,
        client: Some(ClientInfo {
            name: name.into(),
            version: "2.4.0".into(),
        }),
    }
}

#[tokio::test]
async fn a_relay_is_welcomed_listed_journaled_then_removed() {
    let harness = harness("flux");
    let (mut peer, task) = connect(&harness);
    peer.send(&hello("claude-code")).await;
    assert_eq!(
        peer.next().await,
        Some(ToRelay::Welcome {
            atlas: "1.6.0".into()
        })
    );
    let status = harness.hub.status();
    assert_eq!(status.state, McpState::Connected);
    assert_eq!(status.clients[0].name, "claude-code");

    peer.send(&ToAtlas::Call {
        id: 7,
        tool: "atlas_status".into(),
        arguments: json!({}),
    })
    .await;
    let Some(ToRelay::Result {
        id: 7,
        ok: true,
        content: Some(content),
        ..
    }) = peer.next().await
    else {
        panic!("réponse attendue");
    };
    assert_eq!(content["profile"]["name"], "vps-prod-01");

    peer.send(&ToAtlas::Call {
        id: 8,
        tool: "atlas_lire".into(),
        arguments: json!({ "chemin": "/etc" }),
    })
    .await;
    assert_eq!(
        peer.next().await,
        Some(ToRelay::failure(8, "Outil inconnu : atlas_lire."))
    );

    let journal = harness.hub.journal();
    assert_eq!(journal.len(), 2);
    assert_eq!(journal[0].outcome, JournalOutcome::Refused);
    assert_eq!(journal[0].arguments, r#"{"chemin":"/etc"}"#);
    assert_eq!(journal[1].outcome, JournalOutcome::Ok);
    assert_eq!(journal[1].client, "claude-code");
    assert_eq!(journal[1].profile_name.as_deref(), Some("vps-prod-01"));
    assert_eq!(journal[1].detail, None);
    // Le contenu renvoyé à Claude n'est pas enregistré.
    let file = std::fs::read_to_string(harness.dir.join("mcp-journal.jsonl")).unwrap();
    assert!(!file.contains("51.178.42.17"));
    assert_eq!(harness.entries.lock().unwrap().len(), 2);

    drop(peer);
    task.await.unwrap();
    assert_eq!(harness.hub.status().state, McpState::Waiting);
}

#[tokio::test]
async fn the_client_is_named_after_initialization() {
    let harness = harness("client");
    let (mut peer, _task) = connect(&harness);
    peer.send(&ToAtlas::Hello {
        protocol: PROTOCOL,
        client: None,
    })
    .await;
    peer.next().await;
    assert_eq!(harness.hub.status().clients[0].name, "Client inconnu");
    peer.send(&ToAtlas::Client {
        client: ClientInfo {
            name: "claude-ai".into(),
            version: "1.9".into(),
        },
    })
    .await;
    peer.send(&ToAtlas::Call {
        id: 1,
        tool: "atlas_status".into(),
        arguments: Value::Null,
    })
    .await;
    peer.next().await;
    let status = harness.hub.status();
    assert_eq!(
        (
            status.clients[0].name.as_str(),
            status.clients[0].version.as_str()
        ),
        ("claude-ai", "1.9")
    );
    assert!(harness.statuses.lock().unwrap().len() >= 2);
}

#[tokio::test]
async fn another_protocol_and_too_many_relays_are_refused() {
    let harness = harness("refus");
    let (mut peer, task) = connect(&harness);
    peer.send(&ToAtlas::Hello {
        protocol: PROTOCOL + 1,
        client: None,
    })
    .await;
    assert_eq!(
        peer.next().await,
        Some(ToRelay::Refused {
            message: messages::PROTOCOL_MISMATCH.into()
        })
    );
    task.await.unwrap();
    assert!(harness.hub.status().clients.is_empty());

    let mut peers = Vec::new();
    for _ in 0..MAX_RELAYS {
        let (mut peer, task) = connect(&harness);
        peer.send(&hello("claude-code")).await;
        assert!(matches!(peer.next().await, Some(ToRelay::Welcome { .. })));
        peers.push((peer, task));
    }
    let (mut extra, _task) = connect(&harness);
    extra.send(&hello("claude-code")).await;
    assert_eq!(
        extra.next().await,
        Some(ToRelay::Refused {
            message: messages::TOO_MANY_RELAYS.into()
        })
    );
    assert_eq!(harness.hub.status().clients.len(), MAX_RELAYS);
}

#[tokio::test]
async fn a_relay_that_never_says_hello_is_not_listed() {
    let harness = harness("muet");
    let (peer, task) = connect(&harness);
    drop(peer);
    task.await.unwrap();
    assert!(harness.hub.status().clients.is_empty());
}

#[test]
fn status_follows_the_settings_and_the_channel() {
    let harness = harness("etat");
    assert_eq!(harness.hub.status().state, McpState::Waiting);
    *locked(&harness.hub.shared.unavailable) = Some(channel::IN_USE.into());
    let status = harness.hub.status();
    assert_eq!(status.state, McpState::Unavailable);
    assert_eq!(status.message.as_deref(), Some(channel::IN_USE));
    harness.hub.shared.settings.set_enabled(false).unwrap();
    assert_eq!(harness.hub.status().state, McpState::Disabled);
}

#[test]
fn install_snippets_quote_the_program() {
    let info = install_info(
        Some(Path::new(
            r"C:\Users\deploy\AppData\Local\Atlas\atlas-mcp.exe",
        )),
        false,
    );
    assert_eq!(
        info.claude_code.as_deref(),
        Some(
            r#"claude mcp add --scope user atlas -- "C:\Users\deploy\AppData\Local\Atlas\atlas-mcp.exe""#
        )
    );
    let desktop: Value = serde_json::from_str(info.claude_desktop.as_deref().unwrap()).unwrap();
    assert_eq!(
        desktop["mcpServers"]["atlas"]["command"],
        r"C:\Users\deploy\AppData\Local\Atlas\atlas-mcp.exe"
    );
    let missing = install_info(None, true);
    assert_eq!(
        (missing.program, missing.claude_code, missing.app_image),
        (None, None, true)
    );
}
