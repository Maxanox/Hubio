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
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Serves one request with this answer; gives back the request.
async fn provider(
    status: &'static str,
    answer: serde_json::Value,
) -> (String, tokio::task::JoinHandle<String>) {
    serve(status, "application/json", answer.to_string()).await
}

/// Serves one request with these events, one after the other.
async fn stream(events: &[serde_json::Value]) -> (String, tokio::task::JoinHandle<String>) {
    let body = events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect();
    serve("200 OK", "text/event-stream", body).await
}

async fn serve(
    status: &'static str,
    kind: &'static str,
    body: String,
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
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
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
        pictures: vec![],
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

/// The text as it arrived, and the whole reply.
async fn live(
    provider: &dyn ModelProvider,
) -> (
    Vec<String>,
    Result<hubio_models::ChatReply, hubio_models::ModelError>,
) {
    let (deltas, mut arrived) = tokio::sync::mpsc::unbounded_channel();
    let reply = provider.chat_stream(&hello(), deltas).await;
    let mut texts = Vec::new();
    while let Some(text) = arrived.recv().await {
        texts.push(text);
    }
    (texts, reply)
}

#[tokio::test]
async fn claude_writes_live() {
    let start = json!({"type": "message_start", "message": {
        "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6",
        "content": [], "stop_reason": null, "stop_sequence": null,
        "usage": {"input_tokens": 10, "output_tokens": 1}}});
    let block = |i: u8, b: serde_json::Value| json!({"type": "content_block_start", "index": i, "content_block": b});
    let delta = |i: u8, d: serde_json::Value| json!({"type": "content_block_delta", "index": i, "delta": d});
    let stop = |i: u8| json!({"type": "content_block_stop", "index": i});
    let tuning = Tuning {
        effort: "medium",
        fallback: true,
    };
    let claude = |address: &str| {
        Claude::new(
            info("anthropic", "claude-opus-5-6"),
            address,
            "sk-ant-secret",
            Some(tuning),
            Price::flat(4_000_000, 20_000_000),
        )
        .unwrap()
    };
    let (address, served) = stream(&[
        start.clone(),
        block(
            0,
            json!({"type": "thinking", "thinking": "", "signature": ""}),
        ),
        delta(0, json!({"type": "signature_delta", "signature": "SIG"})),
        stop(0),
        block(1, json!({"type": "text", "text": ""})),
        json!({"type": "ping"}),
        delta(1, json!({"type": "text_delta", "text": "Look"})),
        delta(1, json!({"type": "text_delta", "text": "ing."})),
        stop(1),
        block(
            2,
            json!({"type": "tool_use", "id": "toolu_1", "name": "fs_list", "input": {}}),
        ),
        delta(
            2,
            json!({"type": "input_json_delta", "partial_json": "{\"dir\":"}),
        ),
        delta(
            2,
            json!({"type": "input_json_delta", "partial_json": " \"~\"}"}),
        ),
        stop(2),
        json!({"type": "message_delta", "delta": {"stop_reason": "tool_use", "stop_sequence": null},
               "usage": {"output_tokens": 100}}),
        json!({"type": "message_stop"}),
    ])
    .await;
    let (texts, reply) = live(&claude(&address)).await;
    let reply = reply.unwrap();
    assert_eq!(texts, ["Look", "ing."]);
    assert_eq!(reply.message.joined_text(), "Looking.");
    assert_eq!(reply.stop, hubio_models::StopReason::ToolCalls);
    assert_eq!(reply.usage.input_tokens, 10);
    assert_eq!(reply.usage.output_tokens, 100);
    let parts = format!("{:?}", reply.message.parts);
    assert!(
        parts.contains("SIG") && parts.contains("toolu_1"),
        "{parts}"
    );
    assert!(
        reply.message.parts.iter().any(|p| matches!(p,
            hubio_models::Part::ToolCall { arguments, .. } if arguments == r#"{"dir":"~"}"#)),
        "{parts}"
    );
    let sent = served.await.unwrap();
    assert!(sent.contains(r#""stream":true"#) && sent.contains(r#""fallbacks":"default""#));
    assert!(
        sent.to_lowercase().contains("server-side-fallback"),
        "{sent}"
    );

    // Overloaded in the middle, then a line cut before the end.
    let half = [
        start,
        block(0, json!({"type": "text", "text": ""})),
        delta(0, json!({"type": "text_delta", "text": "Hel"})),
    ];
    let mut overloaded = half.to_vec();
    overloaded.push(
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    );
    let (address, _served) = stream(&overloaded).await;
    let (texts, reply) = live(&claude(&address)).await;
    let error = reply.unwrap_err();
    assert_eq!(texts, ["Hel"]);
    assert!(
        error.retryable && error.sent && error.detail.contains("Overloaded"),
        "{error}"
    );
    let (address, _served) = stream(&half).await;
    let error = live(&claude(&address)).await.1.unwrap_err();
    assert!(error.retryable && error.sent, "{error}");
}

#[tokio::test]
async fn openai_writes_live() {
    let openai = |address: &str| {
        OpenAiResponses::new(
            info("openai", "gpt-x"),
            address,
            "sk-secret",
            Price::flat(0, 0),
        )
        .unwrap()
    };
    let delta = |t: &str| json!({"type": "response.output_text.delta", "delta": t});
    let (address, served) = stream(&[
        json!({"type": "response.created", "response": {"status": "in_progress"}}),
        delta("Hel"),
        delta("lo"),
        json!({"type": "response.completed", "response": {
            "status": "completed", "model": "gpt-x",
            "output": [{"type": "message", "content": [{"type": "output_text", "text": "Hello"}]}],
            "usage": {"input_tokens": 5, "output_tokens": 2}}}),
    ])
    .await;
    let (texts, reply) = live(&openai(&address)).await;
    let reply = reply.unwrap();
    assert_eq!(texts, ["Hel", "lo"]);
    assert_eq!(reply.message.joined_text(), "Hello");
    assert_eq!(reply.usage.output_tokens, 2);
    assert!(served.await.unwrap().contains(r#""stream":true"#));

    let (address, _served) = stream(&[delta("Hel")]).await;
    let error = live(&openai(&address)).await.1.unwrap_err();
    assert!(error.retryable && error.sent, "{error}");
    let (address, _served) =
        stream(&[json!({"type": "error", "code": "server_error", "message": "Try again"})]).await;
    let error = live(&openai(&address)).await.1.unwrap_err();
    assert!(error.detail.contains("Try again"), "{error}");
}
