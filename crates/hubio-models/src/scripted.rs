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
//! # jamais consommée. `step` = nombre de réponses du modèle depuis la
//! # demande en cours ; `when` = un de ces mots dans la demande en cours
//! # (le dernier message de l'utilisateur, hors relances de la boucle :
//! # la conversation rappelée avant elle ne compte pas ; sans tenir
//! # compte de la casse).
//! step = 0
//! when = ["range", "trie"]
//! text = "Je lance un thread."
//!
//! [[reply]]
//! # Sans état aussi : un de ces mots dans le DERNIER message de la
//! # conversation (message de l'utilisateur ou résultat d'un outil).
//! last = ["horloge"]
//! # `{thread:Nom de l'agent}` est remplacé, dans le texte et les
//! # arguments, par le numéro du thread de cet agent que cite la demande
//! # en cours (« thread 3 “…” (Nom de l'agent, …) »), comme dans le message
//! # d'un réveil par un renvoi.
//! text = "Confié au <Thread id={{thread:Folder summaries}}>thread</Thread>."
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
    /// Simule un refus pour quota (HTTP 429).
    #[serde(default)]
    quota: bool,
    #[serde(default)]
    for_tool: Option<String>,
    #[serde(default)]
    step: Option<u32>,
    #[serde(default)]
    when: Vec<String>,
    #[serde(default)]
    last: Vec<String>,
}

/// Ce qu'une réponse sans état regarde dans la requête.
#[derive(Debug, Default)]
struct Context {
    tools: Vec<String>,
    /// Nombre de réponses du modèle depuis la demande en cours.
    step: u32,
    /// La demande en cours, en minuscules.
    goal: String,
    /// Le même, tel quel (pour `{thread:…}`).
    goal_raw: String,
    /// Dernier message de la conversation, en minuscules.
    last: String,
}

/// Les messages que la boucle de l'agent ajoute elle-même au milieu d'une
/// tâche : ce ne sont pas des demandes.
const LOOP_NOTES: [&str; 4] = ["[Reminder]", "[Format]", "[Last turn]", "[Repetition]"];

impl Context {
    fn of(request: &ChatRequest) -> Self {
        // La demande en cours : le dernier message de l'utilisateur qui n'est
        // pas une relance de la boucle. Avant elle, la conversation
        // rappelée (hub, thread) ne compte pas.
        let at = request
            .messages
            .iter()
            .rposition(|m| {
                m.role == Role::User && {
                    let text = m.joined_text();
                    !LOOP_NOTES.iter().any(|n| text.starts_with(n))
                }
            })
            .unwrap_or(0);
        let goal = request
            .messages
            .get(at)
            .filter(|m| m.role == Role::User)
            .map(Message::joined_text)
            .unwrap_or_default();
        Self {
            tools: request.tools.iter().map(|t| t.name.clone()).collect(),
            step: request.messages[at.min(request.messages.len())..]
                .iter()
                .filter(|m| m.role == Role::Assistant)
                .count() as u32,
            goal: goal.to_lowercase(),
            goal_raw: goal,
            last: request
                .messages
                .last()
                .map(|m| content_of(m).to_lowercase())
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
        self.step.is_some() || !self.when.is_empty() || !self.last.is_empty()
    }

    fn fits_context(&self, cx: &Context) -> bool {
        self.fits(&cx.tools)
            && self.step.is_none_or(|s| s == cx.step)
            && (self.when.is_empty()
                || self
                    .when
                    .iter()
                    .any(|w| cx.goal.contains(&w.to_lowercase())))
            && (self.last.is_empty()
                || self
                    .last
                    .iter()
                    .any(|w| cx.last.contains(&w.to_lowercase())))
    }
}

/// Tout le contenu d'un message : texte, résultats et appels d'outils.
fn content_of(m: &Message) -> String {
    m.parts
        .iter()
        .map(|p| match p {
            Part::Text { text } => text.clone(),
            Part::ToolResult { content, .. } => content.clone(),
            Part::ToolCall { arguments, .. } => arguments.clone(),
            Part::Picture { .. } | Part::Opaque { .. } => String::new(),
        })
        .collect()
}

/// Remplace `{thread:Nom}` par le numéro du thread de l'agent `Nom` que
/// cite `goal` (« thread 3 “…” (Nom, … »). Laissé tel quel sinon.
fn fill_threads(text: &str, goal: &str) -> String {
    let mut out = text.to_owned();
    while let Some(start) = out.find("{thread:") {
        let Some(len) = out[start..].find('}') else {
            break;
        };
        let name = &out[start + 8..start + len];
        let number = goal.match_indices("thread ").find_map(|(i, _)| {
            let rest = &goal[i + 7..];
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let after = rest.get(digits.len()..)?;
            let close = after.find("” (")?;
            (!digits.is_empty() && after[close + "” (".len()..].starts_with(name)).then_some(digits)
        });
        let Some(number) = number else { break };
        out.replace_range(start..start + len + 1, &number);
    }
    out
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
        anyhow::ensure!(!script.replies.is_empty(), "empty script");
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

/// Between two pieces of a simulated reply: about the pace of a small model.
const PIECE_PAUSE: std::time::Duration = std::time::Duration::from_millis(15);
/// Characters in one piece.
const PIECE: usize = 12;

impl ModelProvider for Scripted {
    /// The simulated reply, piece by piece.
    fn chat_stream<'a>(
        &'a self,
        request: &'a ChatRequest,
        deltas: crate::Deltas,
    ) -> BoxFuture<'a, Result<ChatReply, ModelError>> {
        Box::pin(async move {
            let reply = self.chat(request).await?;
            let text: Vec<char> = reply.message.joined_text().chars().collect();
            for piece in text.chunks(PIECE) {
                let _ = deltas.send(piece.iter().collect());
                tokio::time::sleep(PIECE_PAUSE).await;
            }
            Ok(reply)
        })
    }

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
            let cx = Context::of(request);
            let (mut reply, n) = self.next(&cx);
            reply.text = fill_threads(&reply.text, &cx.goal_raw);
            for call in &mut reply.tool_calls {
                call.arguments = fill_threads(&call.arguments, &cx.goal_raw);
            }
            let input = request.estimated_input();
            if let Some(expected) = &reply.expect {
                let last = request.messages.last().map(|m| {
                    m.parts
                        .iter()
                        .map(|p| match p {
                            Part::Text { text } => text.clone(),
                            Part::ToolResult { content, .. } => content.clone(),
                            Part::ToolCall { arguments, .. } => arguments.clone(),
                            Part::Picture { .. } | Part::Opaque { .. } => String::new(),
                        })
                        .collect::<String>()
                });
                if !last.unwrap_or_default().contains(expected.as_str()) {
                    return Err(ModelError::before_send(format!(
                        "script: reply {n} expected “{expected}” in the last message"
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
                    quota: reply.quota,
                    fallback: false,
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

    /// La conversation rappelée avant la demande ne compte ni pour `when`
    /// ni pour `step` ; une relance de la boucle n'est pas une demande.
    #[test]
    fn the_current_request_counts() {
        let msg = |role, text: &str| Message {
            role,
            parts: vec![Part::Text { text: text.into() }],
        };
        let request = ChatRequest {
            call: "c".into(),
            tier: crate::Tier::Small,
            location: crate::Location::Local,
            messages: vec![
                msg(Role::System, "Hubio"),
                msg(Role::User, "Tidy up my downloads"),
                msg(Role::Assistant, "Started a thread."),
                msg(Role::User, "Make a note of my projects"),
                msg(Role::Assistant, "Let me see."),
                msg(Role::User, "[Reminder] You have not called any tool yet"),
            ],
            tools: Vec::new(),
            max_output_tokens: 100,
            timeout_ms: 1000,
            pictures: vec![],
        };
        let cx = Context::of(&request);
        assert_eq!(cx.goal, "make a note of my projects");
        assert_eq!(cx.step, 1);
        assert!(cx.last.starts_with("[reminder]"));
    }

    #[test]
    fn last_message_and_thread_number() {
        let goal = "Here are threads:\n- thread 4 “Tidy” (File sorter, done)\n- thread 7 “Doc” (Folder summaries, running)";
        assert_eq!(
            fill_threads(r#"{"thread": {thread:Folder summaries}}"#, goal),
            r#"{"thread": 7}"#
        );
        assert_eq!(fill_threads("t{thread:File sorter}", goal), "t4");
        assert_eq!(fill_threads("{thread:Nobody}", goal), "{thread:Nobody}");
        let r = ScriptedReply {
            last: vec!["Clock".into()],
            ..Default::default()
        };
        assert!(r.stateless());
        let cx = |last: &str| Context {
            last: last.into(),
            ..Default::default()
        };
        assert!(r.fits_context(&cx("put the clock on top")));
        assert!(!r.fits_context(&cx("tidy up")));
    }

    #[test]
    fn each_agent_gets_its_own_replies() {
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
    fn a_greeting_starts_nothing() {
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
