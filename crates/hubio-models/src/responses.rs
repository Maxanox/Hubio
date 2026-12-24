//! OpenAI, through its Responses API (`POST /v1/responses`).
//!
//! The current GPT models only call tools there: on `/v1/chat/completions`
//! they refuse them, or ask to turn reasoning off. The conversation stays
//! with Hubio (`store: false`): reasoning comes back encrypted, and goes
//! back unchanged to the same model ([`Part::Opaque`]).

use hyper::header::{AUTHORIZATION, HeaderMap};
use serde_json::{Value, json};

use crate::http::{self, Endpoint};
use crate::openai::{bearer, output_cap};
use crate::price::{Price, Tokens};
use crate::sse;
use crate::{
    BoxFuture, ChatReply, ChatRequest, ContextLimits, Deltas, Message, ModelError, ModelInfo,
    ModelProvider, Part, Role, StopReason, Usage,
};

/// Where the OpenAI API is.
pub const ENDPOINT: &str = "https://api.openai.com";

const PATH: &str = "/v1/responses";

pub struct OpenAiResponses {
    info: [ModelInfo; 1],
    endpoint: Endpoint,
    key: String,
    price: Price,
}

impl OpenAiResponses {
    pub fn new(info: ModelInfo, endpoint: &str, key: &str, price: Price) -> anyhow::Result<Self> {
        let endpoint = Endpoint::parse(endpoint)?;
        anyhow::ensure!(
            endpoint.is_private_channel(),
            "provider {}: an API key is only sent over HTTPS (or to this machine)",
            info.provider
        );
        Ok(Self {
            info: [info],
            endpoint,
            key: key.to_owned(),
            price,
        })
    }

    /// The body of the request, in the format of the Responses API.
    pub fn body(&self, request: &ChatRequest) -> Value {
        let model = &self.info[0].id;
        let system: Vec<String> = request
            .messages
            .iter()
            .filter(|m| m.role == Role::System)
            .map(Message::joined_text)
            .filter(|t| !t.is_empty())
            .collect();
        let mut body = json!({
            "model": model,
            "input": request
                .messages
                .iter()
                .flat_map(|m| items(m, model, request))
                .collect::<Vec<_>>(),
            "max_output_tokens": output_cap(
                request.max_output_tokens.saturating_add(crate::claude::THINKING_ROOM),
                self.info[0].context_window,
            ),
            "store": false,
            // Nothing is kept there: reasoning must come back whole.
            "include": ["reasoning.encrypted_content"],
        });
        if !system.is_empty() {
            body["instructions"] = json!(system.join("\n\n"));
        }
        if !request.tools.is_empty() {
            body["tools"] = request
                .tools
                .iter()
                .map(|t| {
                    // `strict` rewrites the schemas; Hubio checks the
                    // arguments itself.
                    json!({"type": "function", "name": t.name, "description": t.description,
                           "parameters": t.input_schema, "strict": false})
                })
                .collect();
        }
        body
    }

    async fn answer(&self, body: Value, deltas: Option<Deltas>) -> Result<ChatReply, ModelError> {
        let info = &self.info[0];
        let body = serde_json::to_vec(&body).map_err(|e| ModelError::before_send(e.to_string()))?;
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, bearer(&self.key)?);
        let mut events = sse::Lines::default();
        // The events of the end carry the whole reply; an `error` event
        // has the shape of one.
        let mut whole = None;
        let (status, _, bytes) = http::post_live(
            &self.endpoint,
            &info.provider,
            PATH,
            headers,
            body,
            &mut |data| {
                for mut event in events.push(data) {
                    match event["type"].as_str().unwrap_or_default() {
                        "response.output_text.delta" | "response.refusal.delta" => {
                            if let (Some(deltas), Some(text)) = (&deltas, event["delta"].as_str()) {
                                let _ = deltas.send(text.to_owned());
                            }
                        }
                        "response.completed" | "response.incomplete" | "response.failed" => {
                            whole = Some(event["response"].take());
                        }
                        "error" => {
                            let said = event["message"]
                                .as_str()
                                .or_else(|| event["error"]["message"].as_str());
                            let code = event["code"]
                                .as_str()
                                .or_else(|| event["error"]["code"].as_str());
                            whole = Some(json!({"status": "failed",
                                "error": {"message": said, "code": code}}));
                        }
                        _ => {}
                    }
                }
            },
        )
        .await?;
        let value: Value = match whole {
            Some(whole) => whole,
            None if events.streamed() => {
                return Err(ModelError {
                    retryable: true,
                    sent: true,
                    ..ModelError::before_send("the reply stopped before its end")
                });
            }
            None => serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        };
        if !status.is_success() {
            return Err(http::refusal(
                &info.provider,
                &info.id,
                status.as_u16(),
                &value,
                &bytes,
            ));
        }
        read_reply(&value, info, &self.price)
    }
}

/// A Hubio message as input items.
fn items(m: &Message, model: &str, request: &ChatRequest) -> Vec<Value> {
    if m.role == Role::System {
        return Vec::new();
    }
    let role = if m.role == Role::Assistant {
        "assistant"
    } else {
        "user"
    };
    let mut phase = Value::Null;
    let mut out = Vec::new();
    for part in &m.parts {
        match part {
            Part::Text { text } if !text.is_empty() => {
                let mut item = json!({"role": role, "content": text});
                if !phase.is_null() {
                    item["phase"] = phase.take();
                }
                out.push(item);
            }
            Part::ToolCall {
                id,
                name,
                arguments,
            } => out.push(json!({"type": "function_call", "call_id": id, "name": name,
                                 "arguments": arguments})),
            Part::ToolResult { id, content, .. } => {
                let mut output = json!(content);
                let pictures: Vec<Value> = request
                    .pictures_of(id)
                    .map(|jpeg| {
                        json!({"type": "input_image", "detail": "auto",
                               "image_url": format!("data:image/jpeg;base64,{jpeg}")})
                    })
                    .collect();
                if !pictures.is_empty() {
                    let mut parts = vec![json!({"type": "input_text", "text": content})];
                    parts.extend(pictures);
                    output = json!(parts);
                }
                out.push(json!({"type": "function_call_output", "call_id": id, "output": output}))
            }
            Part::Picture { data } => out.push(json!({"role": "user", "content": [
                {"type": "input_text", "text": crate::PICTURE_NOTE},
                {"type": "input_image", "image_url": format!("data:image/png;base64,{data}")},
            ]})),
            Part::Opaque { data } => {
                let Ok(mut kept) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                // Another model can't read this one's reasoning.
                if kept["openai_model"] != model {
                    continue;
                }
                if let Some(item) = kept.get_mut("openai_item") {
                    out.push(item.take());
                } else if let Some(p) = kept.get_mut("openai_phase") {
                    phase = p.take();
                }
            }
            Part::Text { .. } => {}
        }
    }
    // Reasoning must be followed by what it led to (a reply cut short has
    // nothing after it).
    while out.last().is_some_and(|i| i["type"] == "reasoning") {
        out.pop();
    }
    out
}

/// The Responses API reply as a Hubio reply.
fn read_reply(body: &Value, info: &ModelInfo, price: &Price) -> Result<ChatReply, ModelError> {
    let failed = |detail: String| ModelError {
        sent: true,
        ..ModelError::before_send(detail)
    };
    if body["status"] == "failed" {
        let code = http::code_said(&body["error"]);
        return Err(http::refusal(
            &info.provider,
            &info.id,
            code,
            body,
            b"no reason given",
        ));
    }
    let usage = &body["usage"];
    let count = |v: &Value| v.as_u64().unwrap_or(0);
    let all = count(&usage["input_tokens"]);
    let cache_read = count(&usage["input_tokens_details"]["cached_tokens"]).min(all);
    let cache_write =
        count(&usage["input_tokens_details"]["cache_write_tokens"]).min(all - cache_read);
    let tokens = Tokens {
        input: all - cache_read - cache_write,
        cache_read,
        cache_write,
        output: count(&usage["output_tokens"]),
    };
    let usage = Usage {
        input_tokens: all,
        output_tokens: tokens.output,
        cost_micro: price.cost(&tokens),
    };
    let output = body["output"]
        .as_array()
        .ok_or_else(|| failed("unreadable provider reply: no output".into()))?;
    let keep = |name: &str, value: &Value| Part::Opaque {
        data: json!({"openai_model": info.id, name: value}).to_string(),
    };
    let mut parts = Vec::new();
    let mut refused = false;
    for item in output {
        match item["type"].as_str().unwrap_or_default() {
            // Without its content, OpenAI would look for it by id, in vain.
            "reasoning" if item["encrypted_content"].is_string() => {
                parts.push(keep("openai_item", item))
            }
            "message" => {
                if let Some(phase) = item.get("phase").filter(|p| p.is_string()) {
                    parts.push(keep("openai_phase", phase));
                }
                for c in item["content"].as_array().into_iter().flatten() {
                    refused |= c["type"] == "refusal";
                    let text = c["text"].as_str().or_else(|| c["refusal"].as_str());
                    if let Some(text) = text.filter(|t| !t.is_empty()) {
                        parts.push(Part::Text { text: text.into() });
                    }
                }
            }
            "function_call" => parts.push(Part::ToolCall {
                id: item["call_id"].as_str().unwrap_or_default().to_owned(),
                name: item["name"].as_str().unwrap_or_default().to_owned(),
                arguments: item["arguments"].as_str().unwrap_or("{}").to_owned(),
            }),
            _ => {}
        }
    }
    let incomplete = body["status"] == "incomplete";
    if incomplete {
        // A call cut in the middle must not run.
        parts.retain(|p| !matches!(p, Part::ToolCall { .. }));
    }
    let stop = if refused || body["incomplete_details"]["reason"] == "content_filter" {
        StopReason::Refused
    } else if incomplete {
        StopReason::MaxTokens
    } else if parts.iter().any(|p| matches!(p, Part::ToolCall { .. })) {
        StopReason::ToolCalls
    } else {
        StopReason::End
    };
    if stop == StopReason::Refused && !parts.iter().any(|p| matches!(p, Part::Text { .. })) {
        // Without this, the reply would end empty, as if all was done.
        return Err(ModelError {
            sent: true,
            usage: Some(usage),
            ..ModelError::before_send(format!(
                "{} declined this request{}",
                info.id,
                body["incomplete_details"]["reason"]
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

impl ModelProvider for OpenAiResponses {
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
        Box::pin(self.answer(self.body(request), None))
    }

    fn chat_stream<'a>(
        &'a self,
        request: &'a ChatRequest,
        deltas: Deltas,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        let mut body = self.body(request);
        body["stream"] = json!(true);
        Box::pin(self.answer(body, Some(deltas)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, Tier, ToolDef};

    fn info(id: &str) -> ModelInfo {
        ModelInfo {
            id: id.into(),
            provider: "openai".into(),
            tiers: vec![Tier::Default],
            location: Location::Cloud,
            context_window: 200_000,
            compact_at: 0,
            tools: true,
            price_in: 0,
            price_out: 0,
        }
    }

    #[test]
    fn a_reply_with_tools_goes_back_unchanged() {
        let reasoning = json!({"type": "reasoning", "id": "rs_1", "summary": [],
                               "encrypted_content": "ENC"});
        let body = json!({
            "status": "completed", "model": "gpt-6.2-sol",
            "output": [
                reasoning,
                {"type": "message", "role": "assistant", "phase": "commentary",
                 "content": [{"type": "output_text", "text": "Looking."}]},
                {"type": "function_call", "id": "fc_1", "call_id": "call_1",
                 "name": "fs_list", "arguments": "{}"}
            ],
            "usage": {"input_tokens": 1000, "input_tokens_details": {"cached_tokens": 800},
                      "output_tokens": 10}
        });
        let price = Price {
            input: 2_000_000,
            output: 10_000_000,
            cache_read: 100_000,
            cache_write: 2_500_000,
        };
        let reply = read_reply(&body, &info("gpt-6.2-sol"), &price).unwrap();
        assert_eq!(reply.stop, StopReason::ToolCalls);
        assert_eq!(reply.usage.cost_micro, 400 + 80 + 100);
        let request = ChatRequest {
            call: "c".into(),
            tier: Tier::Default,
            location: Location::Cloud,
            messages: vec![
                Message::text(Role::System, "Be brief."),
                Message::text(Role::User, "List"),
                reply.message,
                Message {
                    role: Role::Tool,
                    parts: vec![
                        Part::ToolResult {
                            id: "call_1".into(),
                            content: "ok".into(),
                            is_error: false,
                        },
                        Part::Picture {
                            data: "UE5H".into(),
                        },
                    ],
                },
            ],
            tools: vec![ToolDef {
                name: "fs_list".into(),
                description: "list".into(),
                input_schema: json!({"type": "object"}),
            }],
            max_output_tokens: 8,
            timeout_ms: 1000,
            pictures: vec![],
        };
        let same = OpenAiResponses::new(info("gpt-6.2-sol"), ENDPOINT, "k", price).unwrap();
        let out = same.body(&request);
        assert_eq!(out["instructions"], "Be brief.");
        assert_eq!(out["store"], false);
        assert_eq!(out["tools"][0]["strict"], false);
        assert_eq!(out["input"][1], reasoning);
        assert_eq!(out["input"][2]["phase"], "commentary");
        assert_eq!(out["input"][3]["call_id"], "call_1");
        assert_eq!(out["input"][4]["type"], "function_call_output");
        // A picture goes with the result that opened it.
        let mut seeing = request.clone();
        seeing.pictures.push(hubio_protocol::model::Picture {
            result: "call_1".into(),
            jpeg: "QUJD".into(),
        });
        let output = &same.body(&seeing)["input"][4]["output"];
        assert_eq!(output[0]["text"], "ok");
        assert_eq!(output[1]["image_url"], "data:image/jpeg;base64,QUJD");
        assert_eq!(
            out["input"][5]["content"][1]["image_url"],
            "data:image/png;base64,UE5H"
        );
        // Another model doesn't get this one's reasoning.
        let other = OpenAiResponses::new(info("gpt-6-luna"), ENDPOINT, "k", price).unwrap();
        assert_eq!(other.body(&request)["input"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn a_reply_cut_short_runs_nothing() {
        let body = json!({
            "status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"},
            "output": [{"type": "reasoning", "id": "r"},
                       {"type": "function_call", "call_id": "c", "name": "n", "arguments": "{\"a"}]
        });
        let reply = read_reply(&body, &info("m"), &Price::default()).unwrap();
        assert_eq!(reply.stop, StopReason::MaxTokens);
        let request: ChatRequest = serde_json::from_value(json!({
            "call": "c", "tier": "default", "location": "cloud", "messages": [],
            "max_output_tokens": 8
        }))
        .unwrap();
        assert!(items(&reply.message, "m", &request).is_empty());
    }
}
