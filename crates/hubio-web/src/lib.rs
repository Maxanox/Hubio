//! Le Web pour les agents de Hubio, sans clé d'API.
//!
//! `hubio-webd` est le seul processus de Hubio qui lit le Web pour les
//! agents : le cœur n'a pas de réseau (`PrivateNetwork=yes`), il vérifie
//! les droits, étiquette le résultat « non fiable » et journalise ; ce
//! service-ci cherche et lit, rien d'autre. Il ne voit ni les fichiers de
//! l'utilisateur ni ses clés.
//!
//! - `search` : interroge les moteurs dans l'ordre donné (celui de
//!   Settings › Web search), en lisant leur page de résultats ; un moteur
//!   qui échoue (captcha, page changée, réseau) cède la place au suivant,
//!   et la réponse dit lesquels ont échoué et pourquoi ;
//! - `read` : lit une page et rend son texte principal.
//!
//! Protocole : une requête JSON par ligne sur une socket Unix,
//! `{"method": "search", "params": {…}}`, réponse `{"ok": true, "result": …}`
//! ou `{"ok": false, "error": "…"}`.

pub mod engines;
pub mod extract;
pub mod http;
pub mod server;

use serde::{Deserialize, Serialize};
use url::Url;

pub use engines::Engine;
pub use extract::{Article, Hit};

/// Résultats rendus au plus.
pub const MAX_RESULTS: usize = 10;
/// Texte d'une page rendu au plus (caractères).
pub const MAX_TEXT: usize = 12_000;
/// Une recherche n'essaie plus de nouveau moteur passé ce délai (l'outil
/// du cœur attend une minute au plus).
pub const SEARCH_BUDGET: std::time::Duration = std::time::Duration::from_secs(40);

/// Une recherche.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchRequest {
    pub query: String,
    /// Les moteurs, dans l'ordre où les essayer.
    pub engines: Vec<Engine>,
    /// L'adresse de l'instance SearXNG, si `searxng` est dans la liste.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searxng: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Langues préférées (`fr-FR,fr;q=0.9,en;q=0.7`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<String>,
}

/// Un moteur essayé sans succès.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tried {
    pub engine: Engine,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Le moteur qui a répondu (`None` : aucun).
    pub engine: Option<Engine>,
    pub results: Vec<Hit>,
    /// Les moteurs essayés avant, sans succès.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried: Vec<Tried>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadRequest {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_chars: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadResult {
    /// L'adresse finale, après les redirections.
    pub url: String,
    pub title: String,
    pub text: String,
    pub truncated: bool,
    /// La page redirige vers un autre site : rien n'est lu, l'agent
    /// rappelle `web_read` sur cette adresse (et le cœur vérifie ce droit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

/// Cherche avec le premier moteur de la liste qui donne des résultats.
pub async fn search(request: &SearchRequest) -> SearchResult {
    let limit = request.limit.unwrap_or(8).clamp(1, MAX_RESULTS);
    let query = request.query.trim();
    let mut tried = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let started = std::time::Instant::now();
    for engine in request.engines.iter().copied() {
        if !seen.insert(engine) {
            continue;
        }
        if started.elapsed() > SEARCH_BUDGET {
            tried.push(Tried {
                engine,
                error: "not tried: the search took too long already".into(),
            });
            continue;
        }
        match search_one(engine, query, request, limit).await {
            Ok(results) if !results.is_empty() => {
                return SearchResult {
                    engine: Some(engine),
                    results,
                    tried,
                };
            }
            Ok(_) => tried.push(Tried {
                engine,
                error: "no results could be read from its page".into(),
            }),
            Err(error) => tried.push(Tried { engine, error }),
        }
    }
    SearchResult {
        engine: None,
        results: Vec::new(),
        tried,
    }
}

async fn search_one(
    engine: Engine,
    query: &str,
    request: &SearchRequest,
    limit: usize,
) -> Result<Vec<Hit>, String> {
    let base = match engine {
        Engine::Searxng => {
            let raw = request
                .searxng
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .ok_or("no SearXNG address set in Settings › Web search")?;
            let mut base = Url::parse(raw.trim()).map_err(|e| format!("SearXNG address: {e}"))?;
            if !base.path().ends_with('/') {
                let path = format!("{}/", base.path());
                base.set_path(&path);
            }
            Some(base)
        }
        _ => None,
    };
    let url = engine
        .search_url(query, base.as_ref())
        .ok_or("no search address")?;
    let options = http::Options {
        languages: request.languages.clone(),
        // Une instance SearXNG sur la machine ou le réseau local, choisie
        // par l'utilisateur, est permise ; jamais un lien de page.
        allow_local: engine == Engine::Searxng,
        accept: (engine == Engine::Searxng).then(|| "application/json".into()),
        same_site: false,
        max_body: None,
    };
    let page = http::get(&url, &options).await.map_err(|e| e.to_string())?;
    let body = page.text();
    if page.status == 429 {
        return Err("too many requests (HTTP 429): it limits automated searches".into());
    }
    if page.status >= 400 {
        return Err(if extract::looks_blocked(&body) {
            format!("blocked by a captcha (HTTP {})", page.status)
        } else {
            format!("HTTP {}", page.status)
        });
    }
    if engine == Engine::Searxng && page.content_type.contains("json") {
        return searxng_json(&body, limit);
    }
    if extract::too_deep(&body) {
        return Err("unreadable page (nested too deeply)".into());
    }
    let results = extract::results(engine, &body, &page.url, limit);
    if results.is_empty() && extract::looks_blocked(&body) {
        return Err("blocked by a captcha or a robot check".into());
    }
    Ok(results)
}

fn searxng_json(body: &str, limit: usize) -> Result<Vec<Hit>, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("unreadable SearXNG answer: {e}"))?;
    Ok(v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let url = r["url"].as_str()?;
                    Url::parse(url)
                        .ok()
                        .filter(|u| matches!(u.scheme(), "http" | "https"))?;
                    Some(Hit {
                        title: r["title"].as_str().unwrap_or(url).trim().to_owned(),
                        url: url.to_owned(),
                        snippet: r["content"].as_str().unwrap_or("").trim().to_owned(),
                    })
                })
                .take(limit)
                .collect()
        })
        .unwrap_or_default())
}

/// A picture at most.
pub const MAX_IMAGE: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageRequest {
    pub url: String,
}

/// The bytes of a picture, not looked at: the core checks what they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageResult {
    /// In base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// Another site: nothing is read, as for [`ReadResult::moved_to`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved_to: Option<String>,
}

/// Fetches a picture (https only).
pub async fn fetch_image(request: &ImageRequest) -> Result<ImageResult, String> {
    use base64::Engine as _;
    let url = Url::parse(request.url.trim()).map_err(|e| format!("bad address: {e}"))?;
    if url.scheme() != "https" {
        return Err("only https addresses are read for a picture".into());
    }
    let options = http::Options {
        accept: Some("image/webp,image/png,image/jpeg".into()),
        same_site: true,
        max_body: Some(MAX_IMAGE),
        ..Default::default()
    };
    let page = match http::get(&url, &options).await {
        Ok(page) => page,
        Err(http::FetchError::Moved(to)) => {
            return Ok(ImageResult {
                moved_to: Some(to.to_string()),
                ..Default::default()
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    if page.status >= 400 {
        return Err(format!("the site answered HTTP {}", page.status));
    }
    Ok(ImageResult {
        data: Some(base64::engine::general_purpose::STANDARD.encode(&page.body)),
        moved_to: None,
    })
}

/// Lit une page et rend son texte principal.
pub async fn read(request: &ReadRequest) -> Result<ReadResult, String> {
    let url = Url::parse(request.url.trim()).map_err(|e| format!("bad address: {e}"))?;
    let options = http::Options {
        languages: request.languages.clone(),
        same_site: true,
        ..Default::default()
    };
    let page = match http::get(&url, &options).await {
        Ok(page) => page,
        Err(http::FetchError::Moved(to)) => {
            return Ok(ReadResult {
                url: url.to_string(),
                title: String::new(),
                text: String::new(),
                truncated: false,
                moved_to: Some(to.to_string()),
            });
        }
        Err(e) => return Err(e.to_string()),
    };
    if page.status >= 400 {
        return Err(format!("the site answered HTTP {}", page.status));
    }
    let ct = page.content_type.to_ascii_lowercase();
    let max = request.max_chars.unwrap_or(MAX_TEXT).clamp(500, MAX_TEXT);
    let body = page.text();
    let article = if ct.contains("html") || (ct.is_empty() && body.trim_start().starts_with('<')) {
        if extract::too_deep(&body) {
            return Err("this page is nested too deeply to be read".into());
        }
        extract::article(&body, max)
    } else if ct.starts_with("text/") || ct.contains("json") || ct.contains("xml") {
        let truncated = body.chars().count() > max;
        Article {
            title: String::new(),
            text: body.chars().take(max).collect(),
            truncated,
        }
    } else {
        // Le type vient du site : seulement sa forme, sans rien d'autre.
        let essence: String = ct
            .split(';')
            .next()
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || "/+.-".contains(*c))
            .take(60)
            .collect();
        return Err(format!(
            "this page is not text ({essence}): it can't be read here"
        ));
    };
    Ok(ReadResult {
        url: page.url.to_string(),
        title: article.title,
        text: article.text,
        truncated: article.truncated,
        moved_to: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searxng_json_answers_are_read() {
        let body = r#"{"results":[{"title":"Vols Barcelone","url":"https://www.vueling.com/","content":"Vols dès 29 €"},{"title":"x","url":"javascript:alert(1)"}]}"#;
        let hits = searxng_json(body, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "Vols dès 29 €");
    }

    #[tokio::test]
    async fn searxng_without_an_address_says_so() {
        let r = search(&SearchRequest {
            query: "x".into(),
            engines: vec![Engine::Searxng],
            searxng: None,
            limit: None,
            languages: None,
        })
        .await;
        assert!(r.engine.is_none());
        assert!(
            r.tried[0].error.contains("SearXNG address"),
            "{:?}",
            r.tried
        );
    }

    #[tokio::test]
    async fn local_addresses_are_never_read() {
        for url in [
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://192.168.1.1/admin",
        ] {
            let e = read(&ReadRequest {
                url: url.into(),
                max_chars: None,
                languages: None,
            })
            .await
            .unwrap_err();
            assert!(
                e.contains("local network") || e.contains("this machine"),
                "{url}: {e}"
            );
        }
    }
}
