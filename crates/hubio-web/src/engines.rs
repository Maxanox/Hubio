//! Les moteurs de recherche, sans clé d'API : on lit leur page de résultats,
//! comme le ferait un navigateur (à la manière de SearXNG).
//!
//! Chaque moteur dit où chercher, quels hôtes sont les siens (ses liens
//! internes ne sont pas des résultats) et, si on les connaît, les blocs de
//! résultats de sa page. Ces blocs changent de temps en temps : quand ils
//! ne donnent rien, une lecture générique de tous les liens de la page
//! prend le relais (voir [`crate::extract::results`]). Un moteur qui renvoie
//! un captcha ou une erreur cède la place au suivant de la liste.

use serde::{Deserialize, Serialize};
use url::Url;

/// Un moteur de recherche connu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Duckduckgo,
    Bing,
    Brave,
    Mojeek,
    Startpage,
    Qwant,
    Ecosia,
    Google,
    /// Une instance SearXNG choisie par l'utilisateur (son adresse est dans
    /// les réglages).
    Searxng,
}

/// Comment lire les résultats d'un moteur.
pub struct Layout {
    /// Un bloc par résultat.
    pub result: &'static str,
    /// Le lien titre, dans le bloc.
    pub title: &'static str,
    /// Le résumé, dans le bloc.
    pub snippet: &'static str,
}

impl Engine {
    /// L'ordre par défaut : DuckDuckGo d'abord (sa page HTML est simple et
    /// stable), Google en dernier (il pose souvent un captcha).
    pub const ALL: [Engine; 9] = [
        Engine::Duckduckgo,
        Engine::Bing,
        Engine::Brave,
        Engine::Mojeek,
        Engine::Startpage,
        Engine::Qwant,
        Engine::Ecosia,
        Engine::Google,
        Engine::Searxng,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Engine::Duckduckgo => "duckduckgo",
            Engine::Bing => "bing",
            Engine::Brave => "brave",
            Engine::Mojeek => "mojeek",
            Engine::Startpage => "startpage",
            Engine::Qwant => "qwant",
            Engine::Ecosia => "ecosia",
            Engine::Google => "google",
            Engine::Searxng => "searxng",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Engine::Duckduckgo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave Search",
            Engine::Mojeek => "Mojeek",
            Engine::Startpage => "Startpage",
            Engine::Qwant => "Qwant",
            Engine::Ecosia => "Ecosia",
            Engine::Google => "Google",
            Engine::Searxng => "SearXNG",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.id() == id)
    }

    /// L'adresse de la page de résultats. `base` : l'adresse de l'instance,
    /// pour SearXNG seulement.
    pub fn search_url(self, query: &str, base: Option<&Url>) -> Option<Url> {
        let (address, key, extra): (&str, &str, &[(&str, &str)]) = match self {
            Engine::Duckduckgo => ("https://html.duckduckgo.com/html/", "q", &[]),
            Engine::Bing => ("https://www.bing.com/search", "q", &[]),
            Engine::Brave => ("https://search.brave.com/search", "q", &[("source", "web")]),
            Engine::Mojeek => ("https://www.mojeek.com/search", "q", &[]),
            Engine::Startpage => ("https://www.startpage.com/sp/search", "query", &[]),
            Engine::Qwant => ("https://lite.qwant.com/", "q", &[("t", "web")]),
            Engine::Ecosia => ("https://www.ecosia.org/search", "q", &[]),
            // gbv=1 : la page sans JavaScript, la seule lisible sans navigateur.
            Engine::Google => ("https://www.google.com/search", "q", &[("gbv", "1")]),
            Engine::Searxng => {
                let mut url = base?.join("search").ok()?;
                url.query_pairs_mut()
                    .append_pair("q", query)
                    .append_pair("format", "json");
                return Some(url);
            }
        };
        let mut url = Url::parse(address).expect("adresse fixe");
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair(key, query);
            for (k, v) in extra {
                pairs.append_pair(k, v);
            }
        }
        Some(url)
    }

    /// Les hôtes du moteur : un lien vers eux n'est pas un résultat.
    pub fn own_hosts(self) -> &'static [&'static str] {
        match self {
            Engine::Duckduckgo => &["duckduckgo.com", "duck.com", "duck.ai"],
            Engine::Bing => &[
                "bing.com",
                "bing.net",
                "microsoft.com",
                "msn.com",
                "live.com",
                "microsofttranslator.com",
            ],
            Engine::Brave => &["brave.com", "bravesoftware.com"],
            Engine::Mojeek => &["mojeek.com", "mojeek.co.uk"],
            Engine::Startpage => &["startpage.com", "startmail.com"],
            Engine::Qwant => &["qwant.com"],
            Engine::Ecosia => &["ecosia.org", "ecosia.com"],
            Engine::Google => &[
                "google.com",
                "google.fr",
                "googleusercontent.com",
                "gstatic.com",
                "googleadservices.com",
                "youtube.com/results",
                "accounts.google.com",
                "support.google.com",
            ],
            Engine::Searxng => &[],
        }
    }

    /// Les blocs de résultats connus de la page (essayés dans l'ordre).
    pub fn layouts(self) -> &'static [Layout] {
        match self {
            // Vu le 2026-12-14 (pages réelles, `vols Paris Barcelone`).
            Engine::Duckduckgo => &[Layout {
                result: "div.result:not(.result--ad), div.web-result",
                title: "a.result__a",
                snippet: ".result__snippet",
            }],
            Engine::Bing => &[Layout {
                result: "li.b_algo",
                title: "h2 a",
                snippet: ".b_caption p, p",
            }],
            // Brave : ses liens passent par `/go/v1/…` ; les résultats sont
            // aussi dans les données de la page (`crate::extract::brave`),
            // lues d'abord.
            Engine::Brave => &[Layout {
                result: "div.snippet[data-type=\"web\"]",
                title: "a",
                snippet: ".content, .snippet-description",
            }],
            Engine::Mojeek => &[Layout {
                result: "ul.results-standard li",
                title: "a.title, h2 a",
                snippet: "p.s",
            }],
            Engine::Startpage => &[Layout {
                result: ".w-gl__result, div.result",
                title: "a.result-title, a.w-gl__result-title, a.result-link",
                snippet: "p.description, .w-gl__description",
            }],
            Engine::Qwant => &[Layout {
                result: "article, .result",
                title: "h2 a, a",
                snippet: "p",
            }],
            // Vu le 2026-12-14 : le titre est `a.result__link` ; les autres
            // liens du bloc (« Learn more », « Report result ») n'en sont pas.
            Engine::Ecosia => &[Layout {
                result: "[data-test-id=\"mainline-result-web\"]",
                title: "a.result__link",
                snippet: ".result__description, .web-result__description",
            }],
            Engine::Google => &[Layout {
                result: "div.g, div.MjjYud, div.Gx5Zad",
                title: "a",
                snippet: ".VwiC3b, .BNeawe.s3v9rd, .IsZvec, span",
            }],
            Engine::Searxng => &[Layout {
                result: "article.result",
                title: "h3 a, a.url_header, a",
                snippet: "p.content",
            }],
        }
    }

    /// Un lien de la page vers un résultat, souvent enveloppé dans une
    /// redirection du moteur : l'adresse réelle.
    pub fn unwrap_link(self, href: &str, page: &Url) -> Option<Url> {
        let url = page.join(href).ok()?;
        let host = url.host_str().unwrap_or("");
        let param = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let inner = match self {
            // //duckduckgo.com/l/?uddg=<adresse>
            Engine::Duckduckgo if url.path().starts_with("/l/") => param("uddg"),
            // https://www.bing.com/ck/a?…&u=a1<adresse en base64url>
            Engine::Bing if host.ends_with("bing.com") && url.path().starts_with("/ck/") => {
                param("u").and_then(|u| decode_bing(&u))
            }
            // /url?q=<adresse>&…
            Engine::Google if url.path() == "/url" => param("q").or_else(|| param("url")),
            _ => None,
        };
        match inner {
            Some(inner) => Url::parse(&inner).ok(),
            None => Some(url),
        }
    }

    /// Un lien publicitaire, jamais un résultat.
    pub fn is_ad(self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or("");
        let path = url.path();
        (host.ends_with("duckduckgo.com") && path.starts_with("/y.js"))
            || (host.ends_with("bing.com") && path.starts_with("/aclick"))
            || host.ends_with("googleadservices.com")
            || host.ends_with("doubleclick.net")
    }

    /// Le lien appartient-il au moteur lui-même ?
    pub fn is_own(self, url: &Url) -> bool {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let host_path = format!("{host}{}", url.path());
        self.own_hosts().iter().any(|own| {
            if own.contains('/') {
                host_path.starts_with(own) || host_path.contains(&format!(".{own}"))
            } else {
                host == *own || host.ends_with(&format!(".{own}"))
            }
        })
    }
}

/// `a1aHR0cHM6Ly9…` → `https://…` (base64url, sans remplissage).
fn decode_bing(u: &str) -> Option<String> {
    use base64::Engine as _;
    let b64 = u.strip_prefix("a1").unwrap_or(u);
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(b64.trim_end_matches('='))
        .ok()?;
    let s = String::from_utf8(bytes).ok()?;
    s.starts_with("http").then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_have_stable_ids() {
        for e in Engine::ALL {
            assert_eq!(Engine::parse(e.id()), Some(e));
        }
        assert_eq!(Engine::parse("altavista"), None);
    }

    #[test]
    fn redirections_are_unwrapped() {
        let ddg = Url::parse("https://html.duckduckgo.com/html/?q=x").unwrap();
        let u = Engine::Duckduckgo
            .unwrap_link(
                "//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.vueling.com%2Ffr&rut=abc",
                &ddg,
            )
            .unwrap();
        assert_eq!(u.as_str(), "https://www.vueling.com/fr");

        let bing = Url::parse("https://www.bing.com/search?q=x").unwrap();
        let u = Engine::Bing
            .unwrap_link(
                "https://www.bing.com/ck/a?!&&p=abc&u=a1aHR0cHM6Ly93d3cua2F5YWsuZnIvdm9scw&ntb=1",
                &bing,
            )
            .unwrap();
        assert_eq!(u.as_str(), "https://www.kayak.fr/vols");

        let google = Url::parse("https://www.google.com/search?q=x").unwrap();
        let u = Engine::Google
            .unwrap_link(
                "/url?q=https://fr.wikipedia.org/wiki/Barcelone&sa=U",
                &google,
            )
            .unwrap();
        assert_eq!(u.as_str(), "https://fr.wikipedia.org/wiki/Barcelone");
    }

    #[test]
    fn own_links_and_ads_are_recognised() {
        let u = |s: &str| Url::parse(s).unwrap();
        assert!(Engine::Bing.is_own(&u("https://go.microsoft.com/fwlink")));
        assert!(Engine::Duckduckgo.is_own(&u("https://duckduckgo.com/settings")));
        assert!(!Engine::Duckduckgo.is_own(&u("https://notduckduckgo.com/")));
        assert!(Engine::Duckduckgo.is_ad(&u("https://duckduckgo.com/y.js?ad=1")));
    }

    #[test]
    fn searxng_needs_its_address() {
        assert!(Engine::Searxng.search_url("x", None).is_none());
        let base = Url::parse("https://searx.example.org/").unwrap();
        let url = Engine::Searxng
            .search_url("vols Barcelone", Some(&base))
            .unwrap();
        assert_eq!(
            url.as_str(),
            "https://searx.example.org/search?q=vols+Barcelone&format=json"
        );
    }
}
