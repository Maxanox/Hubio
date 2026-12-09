//! Le démon de bout en bout : un fournisseur simulé et un faux
//! `llama-server`, appelés par le client synchrone du cœur.

use std::sync::Arc;

use hubio_models::openai::OpenAiCompatible;
use hubio_models::scripted::Scripted;
use hubio_models::server::{self, Peers};
use hubio_models::{
    ChatRequest, Location, Message, ModelInfo, ModelProvider, Part, Role, Router, StopReason, Tier,
};
use hubio_protocol::model::ModeldClient;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn info(provider: &str) -> ModelInfo {
    ModelInfo {
        id: format!("{provider}-model"),
        provider: provider.into(),
        tiers: vec![Tier::Small, Tier::Default],
        location: Location::Local,
        context_window: 8192,
        tools: true,
        price_in: 0,
        price_out: 0,
    }
}

fn request(text: &str) -> ChatRequest {
    ChatRequest {
        call: "t1".into(),
        tier: Tier::Default,
        location: Location::Local,
        messages: vec![Message::text(Role::User, text)],
        tools: vec![],
        max_output_tokens: 64,
        timeout_ms: 5_000,
    }
}

async fn start(router: Router, peers: Peers) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("modeld.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    tokio::spawn(server::serve(listener, Arc::new(router), peers));
    (dir, socket)
}

#[tokio::test(flavor = "multi_thread")]
async fn scripted_replies_come_back_in_order() {
    let script = r#"
        [[reply]]
        text = "Je regarde."
        [[reply.tool_call]]
        name = "fs_list"
        arguments = '{"path": "~/Downloads"}'

        [[reply]]
        expect = "a.pdf"
        text = "Fini."
    "#;
    let provider: Arc<dyn ModelProvider> =
        Arc::new(Scripted::from_toml(info("simulé"), script).unwrap());
    let me = rustix_uid();
    let (_dir, socket) = start(Router::new(vec![provider]), Peers::Uid(me)).await;

    let s = socket.clone();
    let first = tokio::task::spawn_blocking(move || ModeldClient::chat(&s, &request("range")))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.stop, StopReason::ToolCalls);
    assert!(matches!(&first.message.parts[1], Part::ToolCall { name, .. } if name == "fs_list"));
    assert!(first.usage.input_tokens > 0);

    // La réponse 2 attend « a.pdf » dans le dernier message.
    let s = socket.clone();
    let wrong = tokio::task::spawn_blocking(move || ModeldClient::chat(&s, &request("rien")))
        .await
        .unwrap();
    assert!(wrong.is_err());
}

fn rustix_uid() -> u32 {
    // L'uid du processus de test, lu sans unsafe.
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|l| l.split_whitespace().next())
        .and_then(|u| u.parse().ok())
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn another_account_is_refused() {
    let provider: Arc<dyn ModelProvider> =
        Arc::new(Scripted::from_toml(info("simulé"), "[[reply]]\ntext = \"x\"").unwrap());
    let (_dir, socket) = start(Router::new(vec![provider]), Peers::Uid(rustix_uid() + 1)).await;
    let error = tokio::task::spawn_blocking(move || ModeldClient::chat(&socket, &request("x")))
        .await
        .unwrap()
        .unwrap_err();
    assert!(error.detail.contains("seul le cœur"), "{}", error.detail);
}

/// Un faux `llama-server` : lit une requête HTTP, vérifie le corps, répond.
async fn fake_llama(listener: tokio::net::TcpListener) -> String {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = stream.read(&mut chunk).await.unwrap();
        buf.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&buf);
        if let Some(end) = text.find("\r\n\r\n") {
            let length: usize = text
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap())
                })
                .unwrap_or(0);
            if buf.len() >= end + 4 + length {
                break;
            }
        }
        if n == 0 {
            break;
        }
    }
    let body = r#"{"model":"qwen3","choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"Bonjour !"}}],"usage":{"prompt_tokens":12,"completion_tokens":3}}"#;
    let response = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await.unwrap();
    String::from_utf8_lossy(&buf).into_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn openai_compatible_over_http() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = tokio::spawn(fake_llama(listener));
    let provider: Arc<dyn ModelProvider> = Arc::new(
        OpenAiCompatible::new(
            info("llama"),
            &format!("http://{addr}"),
            Some("secret".into()),
        )
        .unwrap(),
    );
    let (_dir, socket) = start(Router::new(vec![provider]), Peers::Any).await;
    let reply = tokio::task::spawn_blocking(move || ModeldClient::chat(&socket, &request("salut")))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.message.joined_text(), "Bonjour !");
    assert_eq!(reply.usage.total(), 15);
    let seen = seen.await.unwrap();
    assert!(seen.starts_with("POST /v1/chat/completions HTTP/1.1"));
    assert!(seen.contains("authorization: Bearer secret"));
    assert!(seen.contains("\"content\":\"salut\""));
}
