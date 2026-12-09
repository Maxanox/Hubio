//! Outils de texte, premier composant WASM de Hubio.
//!
//! Le composant ne fait que du calcul : il lit et écrit par les fonctions
//! que le cœur lui importe (`hubio:component/fs`), qui vérifient chacune les
//! droits accordés pour l'appel en cours.

use serde::Deserialize;

wit_bindgen::generate!({
    world: "tool-provider",
    path: "../../../wit/component.wit",
});

use exports::hubio::component::tools::{Guest, Tool, ToolError};
use hubio::component::fs;
use hubio::component::types::Effect;

struct TextTools;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StatsArgs {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OutlineArgs {
    path: String,
    to: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SlugArgs {
    text: String,
}

fn parse<T: for<'de> Deserialize<'de>>(arguments: &str) -> Result<T, ToolError> {
    serde_json::from_str(arguments).map_err(|e| ToolError::Invalid(e.to_string()))
}

/// Lit tout un fichier texte (1 Mio au plus).
fn read_text(path: &str) -> Result<String, ToolError> {
    let bytes = fs::read_file(path, 0, 1024 * 1024).map_err(ToolError::Failed)?;
    String::from_utf8(bytes).map_err(|_| ToolError::Failed(format!("{path} : pas du texte UTF-8")))
}

fn stats(text: &str) -> String {
    let lines = text.lines().count();
    let words: Vec<&str> = text.split_whitespace().collect();
    let chars = text.chars().count();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for w in &words {
        let w: String = w
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect();
        if w.chars().count() < 4 {
            continue;
        }
        match counts.iter_mut().find(|(k, _)| *k == w) {
            Some((_, n)) => *n += 1,
            None => counts.push((w, 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let top: Vec<String> = counts
        .iter()
        .take(5)
        .map(|(w, n)| format!("{w} ({n})"))
        .collect();
    format!(
        "{lines} lignes, {} mots, {chars} caractères. Mots fréquents : {}",
        words.len(),
        if top.is_empty() { "aucun".into() } else { top.join(", ") }
    )
}

fn outline(text: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let level = line.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && line[level..].starts_with(' ') {
            let title = line[level..].trim();
            out.push_str(&"  ".repeat(level - 1));
            out.push_str("- ");
            out.push_str(title);
            out.push('\n');
        }
    }
    out
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

impl Guest for TextTools {
    fn describe() -> Vec<Tool> {
        vec![
            Tool {
                name: "text_stats".into(),
                description: "Compte les lignes, mots et caractères d'un fichier texte et donne ses mots les plus fréquents.".into(),
                input_schema: r#"{"type":"object","properties":{"path":{"type":"string","description":"Fichier texte, par exemple \"~/Documents/rapport.md\"."}},"required":["path"],"additionalProperties":false}"#.into(),
                effect: Effect::Read,
                needs: vec!["fs:read".into()],
            },
            Tool {
                name: "markdown_outline".into(),
                description: "Écrit le plan (les titres) d'un fichier Markdown dans un nouveau fichier. Ne remplace jamais un fichier existant.".into(),
                input_schema: r#"{"type":"object","properties":{"path":{"type":"string","description":"Fichier Markdown à lire, par exemple \"~/Documents/rapport.md\"."},"to":{"type":"string","description":"Nouveau fichier où écrire le plan, par exemple \"~/Documents/Notes/plan-rapport.md\"."}},"required":["path","to"],"additionalProperties":false}"#.into(),
                effect: Effect::Write,
                needs: vec!["fs:read".into(), "fs:write".into()],
            },
            Tool {
                name: "text_slug".into(),
                description: "Transforme un titre en nom de fichier sûr (minuscules, sans accents, tirets).".into(),
                input_schema: r#"{"type":"object","properties":{"text":{"type":"string","description":"Le titre à transformer."}},"required":["text"],"additionalProperties":false}"#.into(),
                effect: Effect::Read,
                needs: vec![],
            },
        ]
    }

    fn required(name: String, arguments: String) -> Result<Vec<String>, ToolError> {
        match name.as_str() {
            "text_stats" => {
                let a: StatsArgs = parse(&arguments)?;
                Ok(vec![format!("fs:{}:read", a.path)])
            }
            "markdown_outline" => {
                let a: OutlineArgs = parse(&arguments)?;
                Ok(vec![format!("fs:{}:read", a.path), format!("fs:{}:write", a.to)])
            }
            "text_slug" => Ok(vec![]),
            _ => Err(ToolError::Invalid(format!("outil inconnu : {name}"))),
        }
    }

    fn call(name: String, arguments: String) -> Result<String, ToolError> {
        match name.as_str() {
            "text_stats" => {
                let a: StatsArgs = parse(&arguments)?;
                Ok(stats(&read_text(&a.path)?))
            }
            "markdown_outline" => {
                let a: OutlineArgs = parse(&arguments)?;
                let plan = outline(&read_text(&a.path)?);
                if plan.is_empty() {
                    return Err(ToolError::Failed(format!("{} : aucun titre", a.path)));
                }
                fs::write_file(&a.to, plan.as_bytes()).map_err(ToolError::Failed)?;
                Ok(format!("plan de {} écrit dans {} ({} titres)", a.path, a.to, plan.lines().count()))
            }
            "text_slug" => {
                let a: SlugArgs = parse(&arguments)?;
                Ok(slug(&a.text))
            }
            _ => Err(ToolError::Invalid(format!("outil inconnu : {name}"))),
        }
    }
}

export!(TextTools);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pure_functions() {
        assert_eq!(slug("Rapport d'activité 2026 !"), "rapport-d-activite-2026");
        assert_eq!(outline("# A\ntexte\n## B\n```\n# pas un titre\n```\n"), "- A\n  - B\n");
        assert!(stats("bonjour monde bonjour").starts_with("1 lignes, 3 mots"));
    }
}
