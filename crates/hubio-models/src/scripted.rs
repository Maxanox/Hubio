//! Fournisseur simulé : des réponses écrites à l'avance, servies dans
//! l'ordre. Pour les tests et la CI : aucun modèle, aucun réseau, résultat
//! déterministe.
//!
//! ```toml
//! [[reply]]
//! text = "Je regarde le dossier."
//! [[reply.tool_call]]
//! name = "fs_list"
//! arguments = '{"path": "~/Downloads"}'
//!
//! [[reply]]
//! # Vérifie que le dernier message reçu contient ce texte.
//! expect = "a.pdf"
//! text = "Fini."
//!
//! [[reply]]
//! error = "surcharge"
//! retryable = true
//! ```
//!
//! Quand le script est épuisé, la dernière réponse est rejouée.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use serde::Deserialize;

use crate::{
    BoxFuture, ChatReply, ChatRequest, Message, ModelError, ModelInfo, ModelProvider, Part, Role,
    StopReason, Usage,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptedCall {
    name: String,
    arguments: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptedReply {
    #[serde(default)]
    text: String,
    #[serde(default, rename = "tool_call")]
    tool_calls: Vec<ScriptedCall>,
    #[serde(default)]
    expect: Option<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    retryable: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Script {
    #[serde(default, rename = "reply")]
    replies: Vec<ScriptedReply>,
}

pub struct Scripted {
    /// Nom du fournisseur dans la configuration.
    provider: String,
    info: [ModelInfo; 1],
    replies: Mutex<(VecDeque<ScriptedReply>, Option<ScriptedReply>, u32)>,
}

impl Scripted {
    pub fn from_toml(info: ModelInfo, text: &str) -> anyhow::Result<Self> {
        let script: Script = toml::from_str(text)?;
        anyhow::ensure!(!script.replies.is_empty(), "script vide");
        Ok(Self {
            provider: info.provider.clone(),
            info: [info],
            replies: Mutex::new((script.replies.into(), None, 0)),
        })
    }

    pub fn from_path(info: ModelInfo, path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("{} : {e}", path.display()))?;
        Self::from_toml(info, &text)
    }

    fn next(&self) -> (ScriptedReply, u32) {
        let mut guard = self.replies.lock().unwrap_or_else(|e| e.into_inner());
        let (queue, last, count) = &mut *guard;
        *count += 1;
        let reply = match queue.pop_front() {
            Some(r) => {
                *last = Some(r.clone());
                r
            }
            None => last.clone().unwrap_or_default(),
        };
        (reply, *count)
    }
}

impl ModelProvider for Scripted {
    fn id(&self) -> &str {
        &self.provider
    }

    fn models(&self) -> &[ModelInfo] {
        &self.info
    }

    fn chat<'a>(
        &'a self,
        request: &'a ChatRequest,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let (reply, n) = self.next();
            let input = request.estimated_input();
            if let Some(expected) = &reply.expect {
                let last = request.messages.last().map(|m| {
                    m.parts
                        .iter()
                        .map(|p| match p {
                            Part::Text { text } => text.clone(),
                            Part::ToolResult { content, .. } => content.clone(),
                            Part::ToolCall { arguments, .. } => arguments.clone(),
                            Part::Opaque { .. } => String::new(),
                        })
                        .collect::<String>()
                });
                if !last.unwrap_or_default().contains(expected.as_str()) {
                    return Err(ModelError::before_send(format!(
                        "script : la réponse {n} attendait « {expected} » dans le dernier message"
                    )));
                }
            }
            if let Some(error) = reply.error {
                return Err(ModelError {
                    retryable: reply.retryable,
                    detail: error,
                    sent: true,
                    usage: Some(Usage {
                        input_tokens: input,
                        output_tokens: 0,
                        cost_micro: 0,
                    }),
                });
            }
            let mut parts = Vec::new();
            if !reply.text.is_empty() {
                parts.push(Part::Text {
                    text: reply.text.clone(),
                });
            }
            for (i, call) in reply.tool_calls.iter().enumerate() {
                parts.push(Part::ToolCall {
                    id: format!("call_{n}_{i}"),
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                });
            }
            let output = Message {
                role: Role::Assistant,
                parts,
            };
            let usage = Usage {
                input_tokens: input,
                output_tokens: (output.chars() as u64).div_ceil(3),
                cost_micro: 0,
            };
            Ok(ChatReply {
                stop: if reply.tool_calls.is_empty() {
                    StopReason::End
                } else {
                    StopReason::ToolCalls
                },
                message: output,
                usage,
                model: self.info[0].id.clone(),
                location: self.info[0].location,
            })
        })
    }
}
