//! Claude, through the official SDK and the Messages API.
//!
//! The SDK builds the headers and reads the errors; the request itself goes
//! through [`crate::http`], like every other provider: same TLS roots, no
//! redirect, no retry of its own (the agent loop decides).
//!
//! What this file adds to the translation:
//!
//! - thinking blocks go back unchanged in later requests ([`Part::Opaque`]).
//!   Hubio shortens long conversations, which makes the older ones invalid:
//!   `drop_block` tells the API to ignore those instead of refusing;
//! - the start of the conversation is cached, so the steps of one reply
//!   don't pay full price for it each time;
//! - a request that Claude's safety classifiers decline is served by the
//!   fallback model Anthropic picks, when the model supports it.

use std::collections::BTreeSet;

use anthropic::transport::{AttemptOptions, Body, HttpClient, TransportError};
use anthropic::types::beta::messages::{BetaMessageParam, MessageCreateParams};
use anthropic::{CallError, Client, StreamError};
use serde_json::{Value, json};

use crate::http::{self, Endpoint};
use crate::price::{Price, Tokens};
use crate::{
    BoxFuture, ChatReply, ChatRequest, ContextLimits, Deltas, Message, ModelError, ModelInfo,
    ModelProvider, Part, Role, StopReason, Usage,
};

/// Where the Claude API is.
pub const ENDPOINT: &str = "https://api.anthropic.com";

/// Thinking counts as output: room added to the tokens an agent asks for, so
/// that a short limit still leaves space for the reply itself.
pub(crate) const THINKING_ROOM: u32 = 8_192;

/// The SDK refuses to wait for a longer reply without streaming.
const MAX_OUTPUT: u32 = 21_333;

const DROP_STALE_THINKING: &str = "thinking-binding-controls-2026-08-01";
const FALLBACK: &str = "server-side-fallback-2026-07-01";

/// What Hubio knows of a Claude model. A model typed by hand has none of
/// it: its request keeps to what every model accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tuning {
    pub effort: &'static str,
    /// The API can hand a declined request to another model.
    pub fallback: bool,
}

pub struct Claude {
    info: [ModelInfo; 1],
    client: Client,
    tuning: Option<Tuning>,
    price: Price,
}

/// Our own HTTP client, as the SDK sees it.
struct Transport(Endpoint);

impl HttpClient for Transport {
    async fn send(
        &self,
        request: hyper::Request<Body>,
        _options: AttemptOptions,
    ) -> Result<hyper::Response<Body>, TransportError> {
        let (parts, body) = request.into_parts();
        let body = body
            .try_into_bytes()
            .map_err(|_| TransportError::other("streamed request bodies aren't supported"))?;
        let path = parts
            .uri
            .path_and_query()
            .map_or("/", |p| p.as_str())
            .to_owned();
        // Always to our endpoint, whatever address the request carries.
        let response = http::open(&self.0, "anthropic", &path, parts.headers, body.to_vec())
            .await
            .map_err(|e| {
                if e.sent {
                    TransportError::io(e)
                } else {
                    TransportError::connect(e)
                }
            })?;
        Ok(response.map(Body::new))
    }
}

impl Claude {
    pub fn new(
        info: ModelInfo,
        endpoint: &str,
        key: &str,
        tuning: Option<Tuning>,
        price: Price,
    ) -> anyhow::Result<Self> {
        let target = Endpoint::parse(endpoint)?;
        anyhow::ensure!(
            target.is_private_channel(),
            "provider {}: an API key is only sent over HTTPS (or to this machine)",
            info.provider
        );
        let client = Client::builder()
            .api_key(key)
            .base_url(endpoint)
            .http_client(Transport(target))
            .max_retries(0)
            .max_redirects(0)
            // The router has its own, chosen by the core.
            .timeout(None)
            .build()?;
        Ok(Self {
            info: [info],
            client,
            tuning,
            price,
        })
    }

    /// The body of the request, in the format of the Messages API.
    pub fn body(&self, request: &ChatRequest) -> Value {
        let system: Vec<String> = request
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(Message::joined_text)
            .filter(|t| !t.trim().is_empty())
            .collect();
        let mut messages: Vec<(&str, Vec<Value>)> = Vec::new();
        for m in &request.messages {
            let (role, blocks) = match m.role {
                Role::System => continue,
                Role::User | Role::Tool => ("user", user_blocks(m, request)),
                Role::Assistant => ("assistant", assistant_blocks(m, self.tuning.is_some())),
            };
            if blocks.is_empty() {
                continue;
            }
            // Roles alternate, and the results of parallel calls belong in a
            // single message.
            match messages.last_mut() {
                Some((last, before)) if *last == role => before.extend(blocks),
                _ => messages.push((role, blocks)),
            }
        }
        for (role, blocks) in &mut messages {
            // The API wants the results of the calls before anything else.
            if *role == "user" {
                blocks.sort_by_key(|b| b["type"] != "tool_result");
            }
        }
        let called: BTreeSet<String> = messages
            .iter()
            .flat_map(|(_, blocks)| blocks)
            .filter(|b| b["type"] == "tool_use")
            .filter_map(|b| b["name"].as_str().map(str::to_owned))
            .collect();
        let mut body = json!({
            "model": self.info[0].id,
            "max_tokens": crate::openai::output_cap(
                request.max_output_tokens.saturating_add(THINKING_ROOM).min(MAX_OUTPUT),
                self.info[0].context_window,
            ),
            "messages": messages
                .into_iter()
                .map(|(role, content)| json!({"role": role, "content": content}))
                .collect::<Vec<_>>(),
            "cache_control": {"type": "ephemeral"},
        });
        if !system.is_empty() {
            body["system"] = json!(system.join("\n\n"));
        }
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| {
                    json!({"name": t.name, "description": t.description, "input_schema": t.input_schema})
                })
                .collect();
        } else if !called.is_empty() {
            // The last turn has no tools, but a conversation with calls must
            // still declare them.
            body["tools"] = called
                .iter()
                .map(|name| json!({"name": name, "input_schema": {"type": "object"}}))
                .collect();
            body["tool_choice"] = json!({"type": "none"});
        }
        if let Some(tuning) = self.tuning {
            body["thinking"] = json!({
                "type": "adaptive",
                "block_binding": {"prefix_mismatch_behavior": "drop_block"},
            });
            body["output_config"] = json!({"effort": tuning.effort});
            if tuning.fallback {
                body["fallbacks"] = json!("default");
            }
        }
        body
    }

    /// The typed parameters carry the beta headers; the body is ours.
    fn params(&self, request: &ChatRequest) -> MessageCreateParams {
        let info = &self.info[0];
        let mut params = MessageCreateParams::new(
            info.id.as_str(),
            Vec::<BetaMessageParam>::new(),
            i64::from(request.max_output_tokens),
        );
        if let Some(tuning) = self.tuning {
            params = params.add_beta(DROP_STALE_THINKING);
            if tuning.fallback {
                params = params.add_beta(FALLBACK);
            }
        }
        params
    }

    async fn send(&self, request: &ChatRequest) -> Result<Value, ModelError> {
        let reply = self
            .client
            .beta()
            .messages()
            .create(self.params(request))
            .json_body(&self.body(request))
            .unvalidated()
            .await
            .map_err(|e| self.error(&e))?;
        serde_json::from_str(reply.as_json_str()).map_err(|e| ModelError {
            sent: true,
            ..ModelError::before_send(format!("unreadable provider reply: {e}"))
        })
    }

    /// The same, its text sent to `deltas` as it arrives.
    async fn stream(&self, request: &ChatRequest, deltas: &Deltas) -> Result<Value, ModelError> {
        let mut body = self.body(request);
        body["stream"] = json!(true);
        let mut events = self
            .client
            .beta()
            .messages()
            .create_stream(self.params(request))
            .json_body(&body)
            .accumulate()
            .await
            .map_err(|e| self.error(&e))?;
        while let Some(event) = events.try_next().await.map_err(|e| self.cut(&e))? {
            if let Some(text) = event.text_delta() {
                let _ = deltas.send(text.to_owned());
            }
        }
        let message = events.final_message().await.map_err(|e| self.cut(&e))?;
        serde_json::to_value(&message).map_err(|e| ModelError {
            sent: true,
            ..ModelError::before_send(format!("unreadable provider reply: {e}"))
        })
    }

    /// What ended a reply that had started well.
    fn cut(&self, error: &StreamError) -> ModelError {
        let info = &self.info[0];
        match error {
            StreamError::Event(e) => {
                let raw = e.raw_body();
                // The status an overloaded API answers with at once.
                let status = if e.is_client_error() { 400 } else { 529 };
                let mut error = http::refusal(
                    &info.provider,
                    &info.id,
                    status,
                    &serde_json::from_str(raw).unwrap_or(Value::Null),
                    raw.as_bytes(),
                );
                error.retryable = e.is_retryable();
                error
            }
            other => ModelError {
                retryable: other.is_retryable(),
                sent: true,
                ..ModelError::before_send(format!("exchange interrupted: {other}"))
            },
        }
    }

    fn error(&self, error: &CallError) -> ModelError {
        let info = &self.info[0];
        match error {
            CallError::Api(e) => {
                let raw = e.raw_body();
                http::refusal(
                    &info.provider,
                    &info.id,
                    e.status().as_u16(),
                    &serde_json::from_str(raw).unwrap_or(Value::Null),
                    raw.as_bytes(),
                )
            }
            CallError::Connection(e) => ModelError {
                retryable: true,
                sent: !e.is_connect(),
                ..ModelError::before_send(e.to_string())
            },
            CallError::Timeout(e) => ModelError {
                retryable: true,
                sent: !e.is_connect(),
                ..ModelError::before_send(e.to_string())
            },
            CallError::Decode(e) => ModelError {
                sent: true,
                ..ModelError::before_send(format!("unreadable provider reply: {e}"))
            },
            other => ModelError::before_send(other.to_string()),
        }
    }
}

/// A tool call id the API accepts (`[a-zA-Z0-9_-]`): a conversation can
/// have started with another provider. The same id always gives the same.
fn call_id(id: &str) -> String {
    let ok = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    if !id.is_empty() && id.bytes().all(ok) {
        id.to_owned()
    } else {
        crate::openai::mistral_call_id(id)
    }
}

fn user_blocks(m: &Message, request: &ChatRequest) -> Vec<Value> {
    m.parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if !text.trim().is_empty() => {
                Some(json!({"type": "text", "text": text}))
            }
            Part::ToolResult {
                id,
                content,
                is_error,
            } => {
                // An error without a text is refused.
                let text = if content.trim().is_empty() {
                    "(no output)"
                } else {
                    content
                };
                let pictures: Vec<Value> = request
                    .pictures_of(id)
                    .map(|jpeg| {
                        json!({"type": "image", "source": {
                            "type": "base64", "media_type": "image/jpeg", "data": jpeg}})
                    })
                    .collect();
                let content = if pictures.is_empty() {
                    json!(text)
                } else {
                    let mut blocks = vec![json!({"type": "text", "text": text})];
                    blocks.extend(pictures);
                    json!(blocks)
                };
                Some(json!({
                    "type": "tool_result",
                    "tool_use_id": call_id(id),
                    "content": content,
                    "is_error": is_error,
                }))
            }
            // After the results of its turn, as the API wants.
            Part::Picture { data } => Some(json!({
                "type": "image",
                "source": {"type": "base64", "media_type": "image/png", "data": data},
            })),
            _ => None,
        })
        .collect()
}

/// `replay`: send back the blocks only Claude reads.
fn assistant_blocks(m: &Message, replay: bool) -> Vec<Value> {
    let blocks: Vec<Value> = m
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } if !text.trim().is_empty() => {
                Some(json!({"type": "text", "text": text}))
            }
            Part::ToolCall {
                id,
                name,
                arguments,
            } => {
                // The API wants an object; the model's own mistake, if any,
                // was already reported in the tool's result.
                let input = serde_json::from_str::<Value>(arguments)
                    .ok()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| json!({}));
                Some(json!({"type": "tool_use", "id": call_id(id), "name": name, "input": input}))
            }
            Part::Opaque { data } if replay => serde_json::from_str::<Value>(data)
                .ok()?
                .get_mut("claude_block")
                .map(Value::take),
            _ => None,
        })
        .collect();
    // Thinking alone (a reply cut short) isn't a message.
    if blocks
        .iter()
        .any(|b| b["type"] == "text" || b["type"] == "tool_use")
    {
        blocks
    } else {
        Vec::new()
    }
}

fn read_tokens(usage: &Value) -> Tokens {
    let count = |name: &str| usage[name].as_u64().unwrap_or(0);
    Tokens {
        input: count("input_tokens"),
        cache_read: count("cache_read_input_tokens"),
        cache_write: count("cache_creation_input_tokens"),
        output: count("output_tokens"),
    }
}

/// When another model took over a declined request, each attempt counts, at
/// the price of the model that ran it.
fn read_cost(usage: &Value, tokens: &Tokens, price: &Price) -> u64 {
    let attempts = usage["iterations"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    if !attempts.iter().any(|a| a["type"] == "fallback_message") {
        return price.cost(tokens);
    }
    attempts
        .iter()
        .map(|a| {
            let price = match a["model"].as_str() {
                Some(model) if a["type"] == "fallback_message" => {
                    crate::cloud::price_of("anthropic", model)
                }
                _ => *price,
            };
            price.cost(&read_tokens(a))
        })
        .fold(0, u64::saturating_add)
}

/// The Messages API reply as a Hubio reply.
fn read_reply(body: &Value, info: &ModelInfo, price: &Price) -> Result<ChatReply, ModelError> {
    let content = body["content"].as_array().ok_or_else(|| ModelError {
        sent: true,
        ..ModelError::before_send("unreadable provider reply: no content")
    })?;
    // After a fallback, the thinking and calls of the model that declined
    // must be neither run nor sent back.
    let resumed = content.iter().rposition(|b| b["type"] == "fallback");
    let mut parts = Vec::new();
    for (i, block) in content.iter().enumerate() {
        let declined = resumed.is_some_and(|at| i < at);
        match block["type"].as_str().unwrap_or_default() {
            "text" => {
                if let Some(text) = block["text"].as_str().filter(|t| !t.is_empty()) {
                    parts.push(Part::Text { text: text.into() });
                }
            }
            "tool_use" if !declined => parts.push(Part::ToolCall {
                id: block["id"].as_str().unwrap_or_default().to_owned(),
                name: block["name"].as_str().unwrap_or_default().to_owned(),
                arguments: block["input"].to_string(),
            }),
            "thinking" | "redacted_thinking" if !declined => parts.push(opaque(block)),
            "fallback" => parts.push(opaque(block)),
            _ => {}
        }
    }
    let stop = match body["stop_reason"].as_str() {
        Some("tool_use") => StopReason::ToolCalls,
        Some("max_tokens" | "model_context_window_exceeded") => StopReason::MaxTokens,
        Some("refusal") => StopReason::Refused,
        _ => StopReason::End,
    };
    // A call is only whole when the model stopped to make it.
    if stop != StopReason::ToolCalls {
        parts.retain(|p| !matches!(p, Part::ToolCall { .. }));
    }
    let tokens = read_tokens(&body["usage"]);
    let usage = Usage {
        input_tokens: tokens.all_input(),
        output_tokens: tokens.output,
        cost_micro: read_cost(&body["usage"], &tokens, price),
    };
    if stop == StopReason::Refused && !parts.iter().any(|p| matches!(p, Part::Text { .. })) {
        // Without this, the reply would end empty, as if all was done.
        return Err(ModelError {
            sent: true,
            usage: Some(usage),
            ..ModelError::before_send(format!(
                "{} declined this request{}",
                info.id,
                body["stop_details"]["explanation"]
                    .as_str()
                    .map(|why| format!(": {why}"))
                    .unwrap_or_default()
            ))
        });
    }
    Ok(ChatReply {
        message: Message {
            role: Role::Assistant,
            parts,
        },
        stop,
        usage,
        model: body["model"].as_str().unwrap_or(&info.id).to_owned(),
        location: info.location,
        context: ContextLimits {
            window: info.context_window,
            compact_at: info.compact_at,
        },
    })
}

fn opaque(block: &Value) -> Part {
    Part::Opaque {
        data: json!({"claude_block": block}).to_string(),
    }
}

impl ModelProvider for Claude {
    fn id(&self) -> &str {
        self.info[0].provider.as_str()
    }

    fn models(&self) -> &[ModelInfo] {
        &self.info
    }

    fn chat<'a>(
        &'a self,
        request: &'a ChatRequest,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let body = self.send(request).await?;
            read_reply(&body, &self.info[0], &self.price)
        })
    }

    fn chat_stream<'a>(
        &'a self,
        request: &'a ChatRequest,
        deltas: Deltas,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let body = self.stream(request, &deltas).await?;
            read_reply(&body, &self.info[0], &self.price)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, Tier, ToolDef};

    fn info() -> ModelInfo {
        ModelInfo {
            id: "claude-opus-5-6".into(),
            provider: "anthropic".into(),
            tiers: vec![Tier::Default],
            location: Location::Cloud,
            context_window: 200_000,
            compact_at: 0,
            tools: true,
            price_in: 0,
            price_out: 0,
        }
    }

    fn claude(tuning: Option<Tuning>) -> Claude {
        Claude::new(info(), ENDPOINT, "k", tuning, Price::flat(0, 0)).unwrap()
    }

    fn request(messages: Vec<Message>) -> ChatRequest {
        ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages,
            tools: vec![ToolDef {
                name: "fs_list".into(),
                description: "list".into(),
                input_schema: json!({"type": "object"}),
            }],
            max_output_tokens: 1024,
            timeout_ms: 1000,
            pictures: vec![],
        }
    }

    #[test]
    fn results_come_first_and_the_last_turn_declares_the_tools() {
        let mut request = request(vec![
            Message::text(Role::User, "List"),
            Message {
                role: Role::Assistant,
                parts: vec![Part::ToolCall {
                    id: "t1".into(),
                    name: "fs_list".into(),
                    arguments: "{}".into(),
                }],
            },
            Message::text(Role::User, "[Repetition]"),
            Message {
                role: Role::Tool,
                parts: vec![
                    Part::ToolResult {
                        id: "t1".into(),
                        content: String::new(),
                        is_error: true,
                    },
                    Part::Picture {
                        data: "UE5H".into(),
                    },
                ],
            },
        ]);
        request.tools.clear();
        request.max_output_tokens = 100_000;
        let body = claude(None).body(&request);
        let last = &body["messages"][2]["content"];
        assert_eq!(last[0]["type"], "tool_result");
        assert_eq!(last[0]["content"], "(no output)");
        assert_eq!(
            last[2]["source"],
            json!({"type": "base64", "media_type": "image/png", "data": "UE5H"})
        );
        assert_eq!(last[1]["text"], "[Repetition]");
        assert_eq!(body["tools"][0]["name"], "fs_list");
        assert_eq!(body["tool_choice"]["type"], "none");
        assert_eq!(body["max_tokens"], MAX_OUTPUT);
    }

    #[test]
    fn a_picture_goes_with_its_result() {
        let mut request = request(vec![Message {
            role: Role::Tool,
            parts: ["t1", "t2"]
                .map(|id| Part::ToolResult {
                    id: id.into(),
                    content: "ok".into(),
                    is_error: false,
                })
                .into(),
        }]);
        request.pictures.push(hubio_protocol::model::Picture {
            result: "t2".into(),
            jpeg: "QUJD".into(),
        });
        let body = claude(None).body(&request);
        let results = &body["messages"][0]["content"];
        assert_eq!(results[0]["content"], "ok");
        assert_eq!(results[1]["content"][0]["text"], "ok");
        assert_eq!(results[1]["content"][1]["source"]["data"], "QUJD");
    }

    #[test]
    fn declined_attempts_are_counted() {
        let price = Price::flat(4_000_000, 20_000_000);
        let mut body = json!({
            "content": [], "stop_reason": "refusal",
            "usage": {"input_tokens": 100, "output_tokens": 0}
        });
        let refused = read_reply(&body, &info(), &price).unwrap_err();
        assert_eq!(refused.usage.unwrap().cost_micro, 400);
        // Fable's price (8 and 40) for a model Hubio doesn't know.
        body["usage"]["iterations"] = json!([
            {"type": "message", "input_tokens": 100, "output_tokens": 10},
            {"type": "fallback_message", "model": "claude-x", "input_tokens": 100, "output_tokens": 10}
        ]);
        let refused = read_reply(&body, &info(), &price).unwrap_err();
        assert_eq!(refused.usage.unwrap().cost_micro, 600 + 1200);
    }

    #[test]
    fn a_reply_with_tools_goes_back_unchanged() {
        let tuning = Tuning {
            effort: "medium",
            fallback: true,
        };
        let thinking = json!({"type": "thinking", "thinking": "", "signature": "SIG"});
        let reply = read_reply(
            &json!({
                "model": "claude-opus-5-6", "stop_reason": "tool_use",
                "content": [
                    thinking,
                    {"type": "text", "text": "Looking."},
                    {"type": "tool_use", "id": "toolu_1", "name": "fs_list", "input": {"dir": "~"}},
                    {"type": "tool_use", "id": "toolu_2", "name": "fs_list", "input": {}}
                ],
                "usage": {"input_tokens": 10, "cache_read_input_tokens": 1000,
                          "cache_creation_input_tokens": 100, "output_tokens": 50}
            }),
            &info(),
            &Price {
                input: 4_000_000,
                output: 20_000_000,
                cache_read: 200_000,
                cache_write: 5_000_000,
            },
        )
        .unwrap();
        assert_eq!(reply.stop, StopReason::ToolCalls);
        assert_eq!(reply.usage.input_tokens, 1110);
        assert_eq!(reply.usage.cost_micro, 40 + 200 + 500 + 1000);
        let result = |id: &str| Message {
            role: Role::Tool,
            parts: vec![Part::ToolResult {
                id: id.into(),
                content: "ok".into(),
                is_error: false,
            }],
        };
        let conversation = request(vec![
            Message::text(Role::System, "Be brief."),
            Message::text(Role::User, "List"),
            reply.message,
            result("toolu_1"),
            result("toolu_2"),
        ]);
        let body = claude(Some(tuning)).body(&conversation);
        assert_eq!(body["system"], "Be brief.");
        assert_eq!(body["max_tokens"], 1024 + THINKING_ROOM);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(body["messages"][1]["content"][0], thinking);
        assert_eq!(body["messages"][1]["content"][2]["input"]["dir"], "~");
        assert_eq!(body["messages"][2]["content"].as_array().unwrap().len(), 2);
        // A model typed by hand gets a plain request.
        let body = claude(None).body(&conversation);
        assert!(body.get("thinking").is_none() && body.get("output_config").is_none());
        assert_eq!(body["messages"][1]["content"][0]["type"], "text");
    }

    #[test]
    fn what_a_declining_model_started_is_dropped() {
        let reply = read_reply(
            &json!({
                "model": "claude-opus-4-8", "stop_reason": "end_turn",
                "content": [
                    {"type": "thinking", "thinking": "", "signature": "A"},
                    {"type": "tool_use", "id": "a", "name": "fs_list", "input": {}},
                    {"type": "fallback"},
                    {"type": "text", "text": "Hello"}
                ],
                "usage": {}
            }),
            &info(),
            &Price::default(),
        )
        .unwrap();
        assert_eq!(reply.message.parts.len(), 2);
        assert!(
            matches!(&reply.message.parts[0], Part::Opaque { data } if data.contains("fallback"))
        );
    }

    #[test]
    fn conversations_started_elsewhere_are_accepted() {
        let messages = vec![
            Message::text(Role::User, "x"),
            Message {
                role: Role::Assistant,
                parts: vec![
                    Part::Opaque {
                        data: r#"{"openai_item":{"type":"reasoning"}}"#.into(),
                    },
                    Part::ToolCall {
                        id: "fs:1.2".into(),
                        name: "fs_list".into(),
                        arguments: "not json".into(),
                    },
                ],
            },
            Message {
                role: Role::Tool,
                parts: vec![Part::ToolResult {
                    id: "fs:1.2".into(),
                    content: String::new(),
                    is_error: true,
                }],
            },
        ];
        let body = claude(None).body(&request(messages));
        let call = &body["messages"][1]["content"][0];
        assert_eq!(call["input"], json!({}));
        assert_eq!(call["id"], body["messages"][2]["content"][0]["tool_use_id"]);
        assert!(!call["id"].as_str().unwrap().contains(':'));
    }
}
