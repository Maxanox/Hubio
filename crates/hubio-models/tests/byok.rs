//! The user's own keys: what leaves for each provider, and where a key may
//! go. A small server on this machine plays the provider.

use hubio_models::claude::{Claude, Tuning};
use hubio_models::cloud::{CUSTOM, Store};
use hubio_models::price::Price;
use hubio_models::responses::OpenAiResponses;
use hubio_models::{
    ChatRequest, CloudUpdate, CustomEndpoint, Location, Message, ModelInfo, ModelProvider, Role,
    Router, Tier,
};
use hubio_protocol::model::ApiKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Serves one request with this answer; gives back the request.
async fn provider(
    status: &'static str,
    answer: serde_json::Value,
) -> (String, tokio::task::JoinHandle<String>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let served = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        loop {
            let mut chunk = [0u8; 4096];
            let n = stream.read(&mut chunk).await.unwrap();
            request.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&request);
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let length: usize = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .map(|v| v.trim().parse().unwrap())
                })
                .unwrap_or(0);
            if body.len() >= length || n == 0 {
                break;
            }
        }
        let body = answer.to_string();
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(reply.as_bytes()).await.unwrap();
        String::from_utf8(request).unwrap()
    });
    (address, served)
}

fn info(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        provider: provider.into(),
        tiers: vec![Tier::Default],
        location: Location::Cloud,
        context_window: 200_000,
        compact_at: 0,
        tools: true,
        price_in: 0,
        price_out: 0,
    }
}

fn hello() -> ChatRequest {
    ChatRequest {
        call: "c".into(),
        tier: Tier::Default,
        location: Location::Cloud,
        messages: vec![Message::text(Role::User, "Hello")],
        tools: vec![],
        max_output_tokens: 8,
        timeout_ms: 10_000,
    }
}

#[tokio::test]
async fn claude_through_the_sdk() {
    let answer = serde_json::json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn",
        "stop_sequence": null, "usage": {"input_tokens": 1000, "output_tokens": 100}
    });
    let (address, served) = provider("200 OK", answer).await;
    let tuning = Tuning {
        effort: "medium",
        fallback: true,
    };
    let price = Price::flat(4_000_000, 20_000_000);
    let claude = Claude::new(
        info("anthropic", "claude-opus-5-6"),
        &address,
        "sk-ant-test",
        Some(tuning),
        price,
    )
    .unwrap();
    let reply = claude.chat(&hello()).await.unwrap();
    assert_eq!(reply.message.joined_text(), "ok");
    assert_eq!(reply.usage.cost_micro, 4_000 + 2_000);
    let request = served.await.unwrap();
    assert!(request.starts_with("POST /v1/messages"), "{request}");
    assert!(
        request.contains("authorization: Bearer sk-ant-test"),
        "{request}"
    );
    assert!(request.contains("anthropic-version: "), "{request}");
    for beta in [
        "thinking-binding-controls-2026-08-01",
        "server-side-fallback-2026-07-01",
    ] {
        assert!(request.contains(beta), "{request}");
    }
    assert!(request.contains(r#""content":[{"type":"text","text":"Hello"}]"#));
}

#[tokio::test]
async fn refusals_say_why_and_never_show_the_key() {
    let answer = serde_json::json!({"type": "error",
        "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
    let (address, _served) = provider("401 Unauthorized", answer.clone()).await;
    let claude = Claude::new(
        info("anthropic", "claude-opus-5-6"),
        &address,
        "sk-ant-test",
        None,
        Price::default(),
    )
    .unwrap();
    let error = claude.chat(&hello()).await.unwrap_err();
    assert!(error.detail.contains("answered 401: invalid x-api-key"));
    assert!(!error.detail.contains("sk-ant-test") && !error.retryable);

    let (address, _served) = provider("429 Too Many Requests", answer).await;
    let openai = OpenAiResponses::new(
        info("openai", "gpt-6.2-sol"),
        &address,
        "sk",
        Price::default(),
    )
    .unwrap();
    let error = openai.chat(&hello()).await.unwrap_err();
    assert!(error.quota && error.retryable && error.sent);

    // Nobody there: nothing was sent, nothing can have been billed.
    let claude = Claude::new(
        info("anthropic", "claude-opus-5-6"),
        "http://127.0.0.1:1",
        "sk-ant-test",
        None,
        Price::default(),
    )
    .unwrap();
    let error = claude.chat(&hello()).await.unwrap_err();
    assert!(!error.sent && error.retryable, "{error:?}");
}

#[tokio::test]
async fn a_custom_key_stays_with_its_address() {
    let dir = tempfile::tempdir().unwrap();
    let router = Router::new(vec![]).with_store(Store::open(dir.path()).unwrap());
    let update = |url: Option<&str>, key: Option<&str>| CloudUpdate {
        provider: CUSTOM.into(),
        model: "some-model".into(),
        api_key: key.map(|k| ApiKey(k.into())),
        forget_key: false,
        endpoint: url.map(|url| CustomEndpoint {
            url: url.into(),
            price_in: 1_000_000,
            price_out: 2_000_000,
            context_window: 64_000,
        }),
    };
    // No address yet: refused, and nothing is written.
    assert!(router.set_cloud(&update(None, Some("sk-custom"))).is_err());
    assert!(router.cloud_status().unwrap().keys.is_empty());

    let answer = serde_json::json!({"choices": [{"message": {"content": "ok"}}],
        "usage": {"prompt_tokens": 1000, "completion_tokens": 100}});
    let (address, served) = provider("200 OK", answer).await;
    let status = router
        .set_cloud(&update(
            Some(&format!("{address}/api/v1")),
            Some("sk-custom"),
        ))
        .unwrap();
    assert!(status.ready && status.key_set);
    let reply = router.chat(&hello()).await.unwrap();
    // The price the user gave feeds the daily limit.
    assert_eq!(reply.usage.cost_micro, 1_000 + 200);
    assert_eq!(reply.context.window, 64_000);
    let request = served.await.unwrap();
    assert!(request.starts_with("POST /api/v1/chat/completions"));
    assert!(request.contains("authorization: Bearer sk-custom"));

    // Another path on the same service keeps the key.
    let status = router
        .set_cloud(&update(Some(&format!("{address}/v2")), None))
        .unwrap();
    assert!(status.key_set);
    // A refused address loses nothing.
    assert!(
        router
            .set_cloud(&update(Some("http://10.0.0.1/v1"), None))
            .is_err()
    );
    assert!(router.cloud_status().unwrap().key_set);
    // Another service doesn't get it.
    let status = router
        .set_cloud(&update(Some("https://elsewhere.example/v1"), None))
        .unwrap();
    assert!(!status.key_set && status.ready);
    assert!(status.keys.is_empty());

    // The address stays there while another provider is in use.
    let status = router
        .set_cloud(&CloudUpdate {
            provider: "anthropic".into(),
            model: String::new(),
            api_key: Some(ApiKey("sk-ant-api-1234".into())),
            forget_key: false,
            endpoint: None,
        })
        .unwrap();
    assert_eq!(status.model, "claude-opus-5-6");
    assert_eq!(status.endpoint.unwrap().url, "https://elsewhere.example/v1");
    assert_eq!(status.keys[0].hint, "…1234");
}

#[test]
fn forgetting_an_unused_key_keeps_the_provider_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let router = Router::new(vec![]).with_store(Store::open(dir.path()).unwrap());
    let set = |provider: &str, key: Option<&str>, forget_key| {
        router
            .set_cloud(&CloudUpdate {
                provider: provider.into(),
                model: String::new(),
                api_key: key.map(|k| ApiKey(k.into())),
                forget_key,
                endpoint: None,
            })
            .unwrap()
    };
    set("openai", Some("sk-openai-1111"), false);
    let status = set("openrouter", Some("sk-or-2222"), false);
    assert_eq!(status.keys.len(), 2);
    let status = set("openai", None, true);
    assert_eq!(status.provider, "openrouter");
    assert!(status.ready);
    assert_eq!(status.keys.len(), 1);
    let status = set("openrouter", None, true);
    assert!(!status.ready && status.keys.is_empty());
}
