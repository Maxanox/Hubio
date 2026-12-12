//! Apps Web : une app dont l'entrée est un site (`entry = "https://…"`).
//!
//! Une app Web n'a pas de fichiers à servir : le shell ouvre le site dans sa
//! propre vue, plein écran. Ses droits `web:<domaine>:browse` (un par
//! domaine, sous-domaines compris : `web:youtube.com:browse` couvre
//! `www.youtube.com`) disent où ses **pages** peuvent aller. Comme dans un
//! navigateur, ces pages chargent leurs ressources (images, scripts,
//! vidéos, requêtes, cadres intégrés) depuis toute adresse `https://` à
//! nom de domaine
//! (décision de Maxence, 11 décembre 2026 : la liste stricte de tous les
//! domaines cassait à chaque changement du site).
//!
//! ```toml
//! id = "com.youtube.web"
//! name = "YouTube"
//! version = "0.4.0"
//! kind = "app"
//! entry = "https://www.youtube.com/"
//! capabilities = ["web:youtube.com:browse", "web:accounts.google.com:browse"]
//! ```
//!
//! Une app Web ne demande que des droits `web` : ni fichiers, ni outils, ni
//! accès au cœur. Le shell lui refuse toute adresse `hubio://`.

use crate::{Capability, Kind, Manifest, ManifestError};

/// L'action des droits Web.
pub const WEB_ACTION: &str = "browse";
/// Au plus tant de domaines par app.
const MAX_DOMAINS: usize = 24;

impl Manifest {
    /// L'adresse de départ, si c'est une app Web.
    pub fn web_start(&self) -> Option<&str> {
        (self.kind == Kind::App && self.entry.starts_with("https://"))
            .then_some(self.entry.as_str())
    }

    /// Les domaines que l'app Web déclare (droits `web:<domaine>:browse`).
    pub fn web_domains(&self) -> Vec<&str> {
        web_domains(&self.capabilities)
    }

    pub(crate) fn validate_web(&self) -> Result<(), ManifestError> {
        let bad = |msg: String| Err(ManifestError::Web(msg));
        let is_web = self.entry.contains("://");
        let has_web_caps = self.capabilities.iter().any(|c| c.kind() == "web");
        if !is_web && !has_web_caps {
            return Ok(());
        }
        if self.kind != Kind::App {
            return bad("only an app can open a site".into());
        }
        let Some(start) = self.web_start() else {
            if is_web {
                return bad(format!("entry “{}”: only https://", self.entry));
            }
            return bad("web rights need an https://… entry".into());
        };
        for c in &self.capabilities {
            match c.kind() {
                "web" => {
                    if c.action() != WEB_ACTION || !is_domain(c.scope()) {
                        return bad(format!(
                            "{c}: web:<domain>:browse is required (e.g. web:youtube.com:browse)"
                        ));
                    }
                    if !is_grantable_domain(c.scope()) {
                        return bad(format!(
                            "{c}: {} is a public suffix, shared by everyone's sites; ask for the site's domain",
                            c.scope()
                        ));
                    }
                }
                "ui" if c.to_string() == "ui:window:open" => {}
                _ => {
                    return bad(format!(
                        "{c}: a web app only asks for web:<domain>:browse rights"
                    ));
                }
            }
        }
        let domains = self.web_domains();
        if domains.len() > MAX_DOMAINS {
            return bad(format!("too many domains ({MAX_DOMAINS} at most)"));
        }
        match url_host(start) {
            Some(host) if host_allowed(&host, &domains) => Ok(()),
            Some(host) => bad(format!(
                "entry: host {host} is not covered by any web:<domain>:browse right"
            )),
            None => bad(format!("entry “{start}”: unreadable address")),
        }
    }
}

/// Les domaines des droits `web:<domaine>:browse` d'une liste.
pub fn web_domains(caps: &[Capability]) -> Vec<&str> {
    caps.iter()
        .filter(|c| c.kind() == "web" && c.action() == WEB_ACTION && is_grantable_domain(c.scope()))
        .map(|c| c.scope())
        .collect()
}

/// Un domaine qu'une app Web peut demander : un nom de domaine valide
/// ([`is_domain`]) qui n'est pas un suffixe public (`co.uk`, `github.io`,
/// `appspot.com`…) : sinon un seul droit couvrirait les sites de tout le
/// monde. Liste des suffixes publics de Mozilla, parties ICANN et privée.
pub fn is_grantable_domain(s: &str) -> bool {
    is_domain(s) && psl::domain_str(s).is_some()
}

/// Le site d'un hôte : son domaine enregistrable (`www.exemple.co.uk` →
/// `exemple.co.uk`), d'après la liste des suffixes publics. C'est l'unité
/// des cookies et du stockage d'un site, et le nom que le shell affiche pour
/// dire chez qui l'on est. `None` si l'hôte n'est pas un nom de domaine ou
/// n'est qu'un suffixe public.
pub fn site_of(host: &str) -> Option<String> {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if !is_domain(&host) {
        return None;
    }
    psl::domain_str(&host).map(str::to_owned)
}

/// Un nom de domaine en minuscules, d'au moins deux libellés : pas de joker,
/// de port, de chemin ni d'adresse IP nue à un libellé.
pub fn is_domain(s: &str) -> bool {
    let labels: Vec<&str> = s.split('.').collect();
    s.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                && !l.starts_with('-')
                && !l.ends_with('-')
        })
        // Le dernier libellé (le domaine de premier niveau) ne commence pas
        // par un chiffre : pas d'adresse IP, sous aucune écriture (`0x1`).
        && !labels.last().is_some_and(|l| l.as_bytes()[0].is_ascii_digit())
}

/// Vrai si `host` est l'un des domaines, ou l'un de leurs sous-domaines.
pub fn host_allowed(host: &str, domains: &[&str]) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    domains
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|rest| rest.ends_with('.')))
}

/// L'hôte d'une adresse `https://` (sans port ni identifiants), en minuscules.
/// `None` pour un autre schéma ou une adresse illisible.
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    // Des identifiants (`user@hôte`) : refusé, c'est le moyen classique de
    // déguiser un hôte.
    if authority.contains('@') {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((h, port)) if port.bytes().all(|b| b.is_ascii_digit()) => h,
        _ => authority,
    };
    let host = host.to_ascii_lowercase();
    is_domain(host.trim_end_matches('.')).then_some(host)
}

/// L'hôte d'une adresse qu'on peut visiter : comme [`url_host`], sans point
/// final (`exemple.com.` est un autre site pour le moteur, qui garderait ses
/// cookies sous un nom qu'on n'efface pas).
pub fn visit_host(url: &str) -> Option<String> {
    url_host(url).filter(|h| !h.ends_with('.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(entry: &str, caps: &[&str]) -> Result<Manifest, ManifestError> {
        let caps: Vec<String> = caps.iter().map(|c| format!("\"{c}\"")).collect();
        Manifest::from_toml(&format!(
            "id = \"com.example.web\"\nname = \"Ex\"\nversion = \"0.1.0\"\nkind = \"app\"\n\
             entry = \"{entry}\"\ncapabilities = [{}]\n",
            caps.join(", ")
        ))
    }

    #[test]
    fn the_site_of_a_host_is_its_registrable_domain() {
        assert_eq!(
            site_of("www.lisboacard.org").as_deref(),
            Some("lisboacard.org")
        );
        assert_eq!(site_of("News.BBC.co.uk.").as_deref(), Some("bbc.co.uk"));
        assert_eq!(site_of("lisboacard.org").as_deref(), Some("lisboacard.org"));
        // Un suffixe public seul, une adresse IP, un nom à un libellé : pas un site.
        for bad in ["co.uk", "github.io", "192.168.1.10", "localhost", ""] {
            assert_eq!(site_of(bad), None, "{bad}");
        }
        assert_eq!(
            site_of("someone.github.io").as_deref(),
            Some("someone.github.io")
        );
    }

    #[test]
    fn a_web_app_declares_its_domains() {
        let m = manifest(
            "https://www.youtube.com/",
            &["web:youtube.com:browse", "web:ytimg.com:browse"],
        )
        .unwrap();
        assert_eq!(m.web_start(), Some("https://www.youtube.com/"));
        assert_eq!(m.web_domains(), vec!["youtube.com", "ytimg.com"]);
    }

    #[test]
    fn web_apps_are_narrow() {
        // L'hôte de départ doit être couvert.
        assert!(manifest("https://www.youtube.com/", &["web:ytimg.com:browse"]).is_err());
        // https seulement.
        assert!(manifest("http://www.youtube.com/", &["web:youtube.com:browse"]).is_err());
        assert!(manifest("file:///etc/passwd", &["web:youtube.com:browse"]).is_err());
        // Pas d'autres droits qu'web.
        assert!(
            manifest(
                "https://www.youtube.com/",
                &["web:youtube.com:browse", "fs:~/Documents:read"]
            )
            .is_err()
        );
        // Pas de joker ni de domaine douteux.
        for bad in [
            "web:*:browse",
            "web:com:browse",
            "web:*.youtube.com:browse",
            "web:youtube.com:fetch",
            "web:127.0.0.1:browse",
            "web:YouTube.com:browse",
            "web:co.uk:browse",
            "web:github.io:browse",
            "web:appspot.com:browse",
        ] {
            assert!(
                manifest("https://www.youtube.com/", &["web:youtube.com:browse", bad]).is_err(),
                "{bad}"
            );
        }
        // Des droits web sans entrée https.
        assert!(manifest("index.html", &["web:youtube.com:browse"]).is_err());
        // Des identifiants dans l'adresse.
        assert!(
            manifest(
                "https://evil.com@www.youtube.com/",
                &["web:youtube.com:browse"]
            )
            .is_err()
        );
    }

    #[test]
    fn hosts_are_matched_on_label_boundaries() {
        let d = ["youtube.com"];
        assert!(host_allowed("youtube.com", &d));
        assert!(host_allowed("www.youtube.com", &d));
        assert!(host_allowed("WWW.YouTube.com.", &d));
        assert!(!host_allowed("notyoutube.com", &d));
        assert!(!host_allowed("youtube.com.evil.net", &d));
        assert_eq!(
            url_host("https://www.youtube.com:443/watch?v=1").as_deref(),
            Some("www.youtube.com")
        );
        assert_eq!(url_host("https://user@www.youtube.com/"), None);
        assert_eq!(url_host("http://www.youtube.com/"), None);
        assert_eq!(url_host("https://[::1]/"), None);
    }
}
