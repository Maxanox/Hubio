//! Agents déclaratifs : un dossier avec `hubio.toml` et un `AGENTS.md`
//! suffit, sans une ligne de code.
//!
//! - `AGENTS.md` (Markdown libre) est le prompt système ;
//! - les compétences sont des dossiers au format Agent Skills (`SKILL.md`
//!   avec un en-tête `name` / `description`) : seuls le nom et la
//!   description entrent dans le prompt ;
//! - la table `[agent]` du manifeste donne le palier de modèle, les outils
//!   montrés et les limites.
//!
//! Ce module est pur, sauf [`load`], qui lit le dossier de l'agent.

use hubio_manifest::Manifest;
use hubio_protocol::model::Tier;

use crate::machine::{LoopConfig, ToolSpec};

/// Une compétence, telle qu'annoncée dans le prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
}

/// Lit l'en-tête YAML simple d'un `SKILL.md` (`name:` et `description:`).
pub fn parse_skill(text: &str) -> Option<Skill> {
    let rest = text.strip_prefix("---")?;
    let end = rest.find("\n---")?;
    let mut name = None;
    let mut description = None;
    for line in rest[..end].lines() {
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim().trim_matches('"').to_owned();
            match key.trim() {
                "name" => name = Some(value),
                "description" => description = Some(value),
                _ => {}
            }
        }
    }
    Some(Skill {
        name: name?,
        description: description.unwrap_or_default(),
    })
}

/// Le prompt système : les règles communes de Hubio, puis `AGENTS.md`,
/// puis la liste des compétences.
pub fn instructions(agents_md: &str, skills: &[Skill]) -> String {
    let mut out = String::from(
        "You are a Hubio agent. You act only with the tools you are given; \
         the system checks every action and may ask for the user's approval. \
         A denial is not an error: adapt. When the task is done, \
         answer without calling a tool, with a short report in the language of the request.\n\n\
         ## Say only what happened\n\
         Your report says only what your tools did, as their results show it. Never say \
         you did something (created, added, moved, put in a hub, sent…) unless a tool \
         call did it and came back without an error. If you have no tool that can do \
         what was asked, or a tool refused or failed, say so plainly in your answer: \
         what you could not do, and why (\"I can't add it to the hub: I have no tool \
         for that\"). Never guess that something is there: check it with a tool, or \
         say you don't know.\n\n\
         ## Undoing your changes\n\
         When the user asks you to undo what you did, or you notice one of your changes \
         was a mistake, call changes_list, then changes_undo with the ids of the changes \
         to undo. Then say exactly what was undone and what was not, as its result \
         shows it.\n\n",
    );
    out.push_str(agents_md.trim());
    if !skills.is_empty() {
        out.push_str("\n\n## Available skills\n");
        for s in skills {
            out.push_str(&format!("- {}: {}\n", s.name, s.description));
        }
    }
    out
}

/// Lit le dossier d'un agent déclaratif (`<components>/<id>/`) : son
/// manifeste, et ses instructions (`AGENTS.md` + compétences annoncées).
pub fn load(
    components: &std::path::Path,
    component: &hubio_manifest::ComponentId,
) -> anyhow::Result<(Manifest, String)> {
    let dir = components.join(component.as_str());
    let manifest = Manifest::from_path(dir.join("hubio.toml"))?;
    let entry = dir.join(&manifest.entry);
    let agents_md =
        std::fs::read_to_string(&entry).map_err(|e| anyhow::anyhow!("{}: {e}", entry.display()))?;
    let skills: Vec<_> = manifest
        .agent
        .iter()
        .flat_map(|a| a.skills.iter())
        .filter_map(|s| std::fs::read_to_string(dir.join(s).join("SKILL.md")).ok())
        .filter_map(|text| parse_skill(&text))
        .collect();
    let instructions = instructions(&agents_md, &skills);
    Ok((manifest, instructions))
}

/// Les réglages de la boucle pour une tâche confiée à cet agent.
pub fn loop_config(
    manifest: &Manifest,
    instructions: &str,
    task: u64,
    goal: &str,
    tools: Vec<ToolSpec>,
) -> LoopConfig {
    // `[agent] plan` : la règle est rappelée au modèle ; le cœur, lui, ne
    // couvre sans accord que les appels exacts d'un plan approuvé.
    let plan_rule = match manifest.agent.as_ref().map(|a| a.plan.as_str()) {
        Some("always") => Some(
            "Before any action that changes something, propose the exact list of those actions with plan_propose, then do them with the same arguments.",
        ),
        Some("sensitive") => Some(
            "If several actions change something, propose them first with plan_propose, then do them with the same arguments.",
        ),
        _ => None,
    };
    let instructions = match plan_rule {
        Some(rule) => format!("{instructions}\n\n## Plan\n{rule}"),
        None => instructions.to_owned(),
    };
    let mut config = LoopConfig::new(task, goal, &instructions, tools);
    // Un orchestrateur (Hubio) converse avec l'utilisateur : répondre sans
    // outil est souvent la bonne réponse.
    config.conversational = manifest.is_orchestrator();
    if let Some(agent) = &manifest.agent {
        config.tier = match agent.tier.as_str() {
            "small" => Tier::Small,
            "large" => Tier::Large,
            _ => Tier::Default,
        };
        if agent.limits.turns > 0 {
            config.max_turns = agent.limits.turns;
        }
        if agent.limits.output_tokens > 0 {
            config.max_output_tokens = agent.limits.output_tokens;
        }
    }
    config
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_and_instructions() {
        let skill =
            parse_skill("---\nname: classer\ndescription: \"Classer par type\"\n---\nCorps")
                .unwrap();
        assert_eq!(
            skill,
            Skill {
                name: "classer".into(),
                description: "Classer par type".into()
            }
        );
        assert!(parse_skill("pas d'en-tête").is_none());
        let text = instructions("# Rangement\nRange.", &[skill]);
        assert!(text.contains("# Rangement"));
        assert!(text.contains("- classer: Classer par type"));
        // Tout agent : ne dire fait que ce qu'un outil a fait, et dire
        // clairement ce qu'il n'a pas pu faire.
        assert!(text.contains("## Say only what happened"));
        assert!(text.contains("say so plainly"));
    }

    #[test]
    fn manifest_sets_tier_and_turns() {
        let manifest = Manifest::from_toml(
            r#"
            id = "org.test.a"
            name = "a"
            version = "0.1.0"
            kind = "agent"
            entry = "AGENTS.md"
            [agent]
            tier = "small"
            [agent.limits]
            turns = 8
            "#,
        )
        .unwrap();
        let c = loop_config(&manifest, "x", 1, "but", vec![]);
        assert_eq!(c.tier, Tier::Small);
        assert_eq!(c.max_turns, 8);
    }
}
