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
//!
//! [[reply]]
//! # Seulement pour une requête qui offre cet outil (un agent précis,
//! # quand plusieurs agents partagent le même modèle simulé).
//! for_tool = "task_delegate"
//! text = "Je lance un thread."
//!
//! [[reply]]
//! # Réponse « sans état » : choisie d'après la conversation elle-même,
//! # jamais consommée. `step` = nombre de réponses du modèle déjà dans la
//! # conversation ; `when` = un de ces mots dans la demande de départ
//! # (premier message utilisateur, sans tenir compte de la casse).
//! step = 0
//! when = ["range", "trie"]
//! text = "Je lance un thread."
//! ```
//!
//! Une requête reçoit d'abord la première réponse sans état qui lui
//! convient. Sinon, la première réponse de la file qui lui convient ; quand
//! il n'en reste plus, la dernière réponse servie qui convient est rejouée.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;

use serde::Deserialize;

use crate::{
    BoxFuture, ChatReply, ChatRequest, ContextLimits, Message, ModelError, ModelInfo,
    ModelProvider, Part, Role, StopReason, Usage,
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
    /// Avec `error` : un refus « contexte trop long ».
    #[serde(default)]
    context_exceeded: bool,
    #[serde(default)]
    for_tool: Option<String>,
    #[serde(default)]
    step: Option<u32>,
    #[serde(default)]
    when: Vec<String>,
}

/// Ce qu'une réponse sans état regarde dans la requête.
#[derive(Debug, Default)]
struct Context {
    tools: Vec<String>,
    /// Nombre de messages du modèle déjà dans la conversation.
    step: u32,
    /// Premier message utilisateur, en minuscules.
    goal: String,
}

impl Context {
    fn of(request: &ChatRequest) -> Self {
        Self {
            tools: request.tools.iter().map(|t| t.name.clone()).collect(),
            step: request
                .messages
                .iter()
                .filter(|m| m.role == Role::Assistant)
                .count() as u32,
            goal: request
                .messages
                .iter()
                .find(|m| m.role == Role::User)
                .map(|m| m.joined_text().to_lowercase())
                .unwrap_or_default(),
        }
    }
}

impl ScriptedReply {
    fn fits(&self, tools: &[String]) -> bool {
        self.for_tool
            .as_ref()
            .is_none_or(|t| tools.iter().any(|n| n == t))
    }

    fn stateless(&self) -> bool {
        self.step.is_some() || !self.when.is_empty()
    }

    fn fits_context(&self, cx: &Context) -> bool {
        self.fits(&cx.tools)
            && self.step.is_none_or(|s| s == cx.step)
            && (self.when.is_empty()
                || self
                    .when
                    .iter()
                    .any(|w| cx.goal.contains(&w.to_lowercase())))
    }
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
    /// Les réponses sans état (jamais consommées).
    stateless: Vec<ScriptedReply>,
    /// Les réponses à servir, celles déjà servies, et le nombre d'appels.
    replies: Mutex<(VecDeque<ScriptedReply>, Vec<ScriptedReply>, u32)>,
}

impl Scripted {
    pub fn from_toml(info: ModelInfo, text: &str) -> anyhow::Result<Self> {
        let script: Script = toml::from_str(text)?;
        anyhow::ensure!(!script.replies.is_empty(), "script vide");
        let (stateless, queue): (Vec<_>, Vec<_>) =
            script.replies.into_iter().partition(|r| r.stateless());
        Ok(Self {
            provider: info.provider.clone(),
            info: [info],
            stateless,
            replies: Mutex::new((queue.into(), Vec::new(), 0)),
        })
    }

    pub fn from_path(info: ModelInfo, path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| anyhow::anyhow!("{} : {e}", path.display()))?;
        Self::from_toml(info, &text)
    }

    fn next(&self, cx: &Context) -> (ScriptedReply, u32) {
        let tools = &cx.tools;
        let mut guard = self.replies.lock().unwrap_or_else(|e| e.into_inner());
        let (queue, served, count) = &mut *guard;
        *count += 1;
        if let Some(r) = self.stateless.iter().find(|r| r.fits_context(cx)) {
            return (r.clone(), *count);
        }
        let reply = match queue.iter().position(|r| r.fits(tools)) {
            Some(i) => {
                let r = queue.remove(i).expect("position valide");
                served.push(r.clone());
                r
            }
            None => served
                .iter()
                .rev()
                .find(|r| r.fits(tools))
                .cloned()
                .unwrap_or_default(),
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
            let (reply, n) = self.next(&Context::of(request));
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
                    context_exceeded: reply.context_exceeded,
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
                context: ContextLimits {
                    window: self.info[0].context_window,
                    compact_at: self.info[0].compact_at,
                },
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Location, Tier};

    #[test]
    fn chaque_agent_recoit_ses_reponses() {
        let info = ModelInfo {
            id: "m".into(),
            provider: "p".into(),
            tiers: vec![Tier::Small],
            location: Location::Local,
            context_window: 0,
            compact_at: 0,
            tools: true,
            price_in: 0,
            price_out: 0,
        };
        let script = r#"
[[reply]]
text = "rangeur 1"
[[reply]]
for_tool = "task_delegate"
text = "hubio 1"
[[reply]]
text = "rangeur 2"
"#;
        let s = Scripted::from_toml(info, script).unwrap();
        let cx = |tools: &[&str]| Context {
            tools: tools.iter().map(|t| (*t).to_owned()).collect(),
            ..Default::default()
        };
        let hubio = cx(&["agents_list", "task_delegate"]);
        let rangeur = cx(&["fs_list"]);
        // Hubio prend la première réponse qui lui convient (sans filtre).
        assert_eq!(s.next(&rangeur).0.text, "rangeur 1");
        assert_eq!(s.next(&hubio).0.text, "hubio 1");
        assert_eq!(s.next(&rangeur).0.text, "rangeur 2");
        // Script épuisé : la dernière réponse servie qui convient.
        assert_eq!(s.next(&hubio).0.text, "rangeur 2");
        assert_eq!(s.next(&rangeur).0.text, "rangeur 2");
    }

    fn info() -> ModelInfo {
        ModelInfo {
            id: "m".into(),
            provider: "p".into(),
            tiers: vec![Tier::Small],
            location: Location::Local,
            context_window: 0,
            compact_at: 0,
            tools: true,
            price_in: 0,
            price_out: 0,
        }
    }

    #[test]
    fn une_salutation_ne_lance_rien() {
        let script = r#"
[[reply]]
step = 0
when = ["range"]
text = "je délègue"
[[reply]]
step = 0
text = "bonjour"
"#;
        let s = Scripted::from_toml(info(), script).unwrap();
        let cx = |goal: &str| Context {
            goal: goal.to_lowercase(),
            ..Default::default()
        };
        assert_eq!(s.next(&cx("Salut")).0.text, "bonjour");
        assert_eq!(s.next(&cx("Range mes fichiers")).0.text, "je délègue");
        // Jamais consommées : la même demande reçoit la même réponse.
        assert_eq!(s.next(&cx("RANGE tout")).0.text, "je délègue");
        assert_eq!(s.next(&cx("Salut")).0.text, "bonjour");
    }
}
