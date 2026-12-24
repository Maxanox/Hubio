//! A streamed reply of an OpenAI-compatible provider (server-sent events):
//! the text comes out as it arrives, and [`StreamedReply::finish`] gives the
//! whole reply in the same shape as an answer that was not streamed, so
//! that [`crate::openai::from_openai`] stays the only translation.

use serde_json::{Value, json};

/// The JSON of the `data:` lines of a stream.
#[derive(Default)]
pub struct Lines {
    /// The bytes of a line not finished yet.
    pending: Vec<u8>,
    /// At least one `data:` line: this is a stream.
    streamed: bool,
    /// The `[DONE]` that ends a stream was read.
    done: bool,
}

impl Lines {
    /// Reads the next bytes; returns the events they complete.
    pub fn push(&mut self, data: &[u8]) -> Vec<Value> {
        self.pending.extend_from_slice(data);
        let Some(end) = self.pending.iter().rposition(|b| *b == b'\n') else {
            return Vec::new();
        };
        let rest = self.pending.split_off(end + 1);
        let whole = std::mem::replace(&mut self.pending, rest);
        whole
            .split(|b| *b == b'\n')
            .filter_map(|line| self.line(line))
            .collect()
    }

    /// The last line, when nothing ended it.
    fn rest(&mut self) -> Option<Value> {
        let line = std::mem::take(&mut self.pending);
        self.line(&line)
    }

    fn line(&mut self, line: &[u8]) -> Option<Value> {
        let line = String::from_utf8_lossy(line);
        let data = line.trim().strip_prefix("data:")?;
        self.streamed = true;
        self.done |= data.trim() == "[DONE]";
        // `[DONE]`, or a line that is not JSON: nothing to read.
        serde_json::from_str(data.trim()).ok()
    }

    pub fn streamed(&self) -> bool {
        self.streamed
    }
}

#[derive(Default)]
pub struct StreamedReply {
    lines: Lines,
    text: String,
    reasoning: String,
    calls: Vec<Value>,
    /// OpenRouter's thinking, which goes back unchanged.
    details: Vec<Value>,
    finish_reason: Option<String>,
    model: String,
    usage: Value,
    error: Option<Value>,
}

impl StreamedReply {
    /// Reads the next bytes; returns the text they add.
    pub fn push(&mut self, data: &[u8]) -> String {
        let mut added = String::new();
        for chunk in self.lines.push(data) {
            self.chunk(&chunk, &mut added);
        }
        added
    }

    fn chunk(&mut self, chunk: &Value, added: &mut String) {
        if let Some(e) = chunk.get("error").filter(|e| !e.is_null()) {
            self.error = Some(e.clone());
        }
        if let Some(model) = chunk["model"].as_str().filter(|m| !m.is_empty()) {
            self.model = model.to_owned();
        }
        if chunk["usage"].is_object() {
            self.usage = chunk["usage"].clone();
        }
        let Some(choice) = chunk["choices"].get(0) else {
            return;
        };
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_owned());
        }
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str() {
            self.text.push_str(text);
            added.push_str(text);
        }
        if let Some(text) = delta["reasoning_content"].as_str() {
            self.reasoning.push_str(text);
        }
        for piece in delta["reasoning_details"].as_array().into_iter().flatten() {
            self.detail(piece);
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            self.call(call);
        }
    }

    /// A piece of thinking: its text goes on with the block of the same
    /// index and type, the rest of it is said once.
    fn detail(&mut self, piece: &Value) {
        let same = self
            .details
            .last_mut()
            .filter(|d| d["index"] == piece["index"] && d["type"] == piece["type"]);
        let (Some(known), Some(fields)) = (same, piece.as_object()) else {
            self.details.push(piece.clone());
            return;
        };
        for (key, value) in fields.iter().filter(|(_, v)| !v.is_null()) {
            match (key.as_str(), known[key].as_str(), value.as_str()) {
                ("text" | "summary" | "data", Some(before), Some(more)) => {
                    known[key] = json!(format!("{before}{more}"));
                }
                _ => known[key] = value.clone(),
            }
        }
    }

    /// A piece of a tool call: `index` says which one. Gemini gives the same
    /// index to every call of a reply, or none: a new id (or a new name
    /// without id) then starts a new call.
    fn call(&mut self, piece: &Value) {
        let id = piece["id"].as_str().filter(|s| !s.is_empty());
        let name = piece["function"]["name"].as_str().filter(|s| !s.is_empty());
        let index = piece["index"].as_u64();
        let known = self.calls.iter().rposition(|c| match index {
            Some(i) => c["index"].as_u64() == Some(i),
            None => true,
        });
        let same = known.filter(|&k| {
            let c = &self.calls[k];
            match (id, name) {
                (Some(id), _) => c["id"].as_str() == Some(id) || c["id"].is_null(),
                (None, Some(name)) => {
                    c["function"]["name"].as_str() == Some(name)
                        && !complete(c["function"]["arguments"].as_str().unwrap_or(""))
                }
                (None, None) => true,
            }
        });
        let at = same.unwrap_or_else(|| {
            self.calls.push(
                json!({"index": index, "id": null, "function": {"name": "", "arguments": ""}}),
            );
            self.calls.len() - 1
        });
        let call = &mut self.calls[at];
        if let Some(id) = id {
            call["id"] = json!(id);
        }
        if let Some(name) = name {
            call["function"]["name"] = json!(name);
        }
        let more = match &piece["function"]["arguments"] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        if !more.is_empty() {
            let all = format!(
                "{}{more}",
                call["function"]["arguments"].as_str().unwrap_or("")
            );
            call["function"]["arguments"] = json!(all);
        }
        if let Some(extra) = piece.get("extra_content").filter(|e| !e.is_null()) {
            call["extra_content"] = extra.clone();
        }
    }

    /// The whole reply, as if it had come at once; `None` when what came was
    /// not a stream.
    pub fn finish(mut self) -> Option<Value> {
        if let Some(chunk) = self.lines.rest() {
            self.chunk(&chunk, &mut String::new());
        }
        if !self.lines.streamed() {
            return None;
        }
        if let Some(error) = self.error {
            return Some(json!({"error": error}));
        }
        // Cut before the end (the connection closed cleanly mid-reply).
        // The usage says nothing: some send it with every piece.
        if self.finish_reason.is_none() && !self.lines.done {
            return Some(json!({"error": {
                "message": "the reply stopped before its end", "code": 502
            }}));
        }
        let mut whole = json!({
            "model": self.model,
            "usage": self.usage,
            "choices": [{
                "finish_reason": self.finish_reason,
                "message": {
                    "content": self.text,
                    "reasoning_content": self.reasoning,
                    "tool_calls": self.calls,
                },
            }],
        });
        if !self.details.is_empty() {
            whole["choices"][0]["message"]["reasoning_details"] = json!(self.details);
        }
        Some(whole)
    }
}

/// The arguments of a call are a whole JSON value already.
fn complete(arguments: &str) -> bool {
    serde_json::from_str::<Value>(arguments).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(chunks: &[Value]) -> (String, Value) {
        let mut reply = StreamedReply::default();
        let mut wire = String::new();
        for c in chunks {
            wire.push_str(&format!("data: {c}\r\n\r\n"));
        }
        wire.push_str("data: [DONE]\n\n");
        // Cut anywhere, even inside a character.
        let mut text = String::new();
        for piece in wire.as_bytes().chunks(7) {
            text.push_str(&reply.push(piece));
        }
        (text, reply.finish().unwrap())
    }

    #[test]
    fn the_text_comes_in_pieces_then_whole() {
        let (text, whole) = feed(&[
            json!({"model": "m", "choices": [{"delta": {"content": "Été "}}]}),
            json!({"choices": [{"delta": {"content": "à Lisbonne"}, "finish_reason": "stop"}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 5, "completion_tokens": 3}}),
        ]);
        assert_eq!(text, "Été à Lisbonne");
        assert_eq!(whole["choices"][0]["message"]["content"], "Été à Lisbonne");
        assert_eq!(whole["choices"][0]["finish_reason"], "stop");
        assert_eq!(whole["usage"]["prompt_tokens"], 5);
        assert_eq!(whole["model"], "m");
    }

    #[test]
    fn tool_calls_are_put_back_together() {
        let (_, whole) = feed(&[
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "a", "function": {"name": "one", "arguments": "{\"x\""}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": ": 1}"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 1, "id": "b", "function": {"name": "two", "arguments": "{}"}}]}, "finish_reason": "tool_calls"}]}),
        ]);
        let calls = &whole["choices"][0]["message"]["tool_calls"];
        assert_eq!(calls[0]["function"]["arguments"], "{\"x\": 1}");
        assert_eq!(calls[1]["id"], "b");
        assert_eq!(calls.as_array().unwrap().len(), 2);
    }

    #[test]
    fn gemini_gives_every_call_the_same_index() {
        let (_, whole) = feed(&[
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "a", "extra_content": {"google": {"thought_signature": "s"}}, "function": {"name": "one", "arguments": "{}"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "b", "function": {"name": "one", "arguments": "{}"}}]}, "finish_reason": "stop"}]}),
        ]);
        let calls = &whole["choices"][0]["message"]["tool_calls"];
        assert_eq!(calls.as_array().unwrap().len(), 2);
        assert_eq!(
            calls[0]["extra_content"]["google"]["thought_signature"],
            "s"
        );
        assert_eq!(calls[1]["id"], "b");
    }

    #[test]
    fn thinking_is_put_back_together() {
        let piece = |d: Value| json!({"choices": [{"delta": {"reasoning_details": [d]}}]});
        let (_, whole) = feed(&[
            piece(json!({"type": "reasoning.text", "index": 0, "text": "Let", "signature": null})),
            piece(json!({"type": "reasoning.text", "index": 0, "text": " me", "signature": "s"})),
            piece(json!({"type": "reasoning.encrypted", "index": 1, "data": "x"})),
            json!({"choices": [{"delta": {"content": "ok"}, "finish_reason": "stop"}]}),
        ]);
        let details = &whole["choices"][0]["message"]["reasoning_details"];
        assert_eq!(details[0]["text"], "Let me");
        assert_eq!(details[0]["signature"], "s");
        assert_eq!(details[1]["data"], "x");
    }

    #[test]
    fn not_a_stream_or_cut_short() {
        let mut plain = StreamedReply::default();
        assert_eq!(plain.push(b"{\"choices\": []}"), "");
        assert!(plain.finish().is_none());
        let mut cut = StreamedReply::default();
        cut.push(b"data: {\"choices\": [{\"delta\": {\"content\": \"Hel\"}}], \"usage\": {\"prompt_tokens\": 1}}\n");
        assert_eq!(cut.finish().unwrap()["error"]["code"], 502);
    }
}
