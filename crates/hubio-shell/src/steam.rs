//! La bibliothèque Steam, lue dans les fichiers locaux de Steam.
//!
//! La page Jeux est la nôtre, pas celle de Steam : on lit ce que Steam écrit
//! sur le disque (jeux installés, temps de jeu, dernière partie, jaquettes) et
//! on lance un jeu en passant une URL `steam://rungameid/<id>` à Steam, par le
//! compositeur. Rien ici n'écrit chez Steam ni ne parle au réseau.
//!
//! Fichiers lus, tous au format texte KeyValues de Valve (« VDF ») :
//! - `steamapps/libraryfolders.vdf` : les dossiers de bibliothèque ;
//! - `<bibliothèque>/steamapps/appmanifest_<id>.acf` : un jeu installé ;
//! - `config/loginusers.vdf` : le dernier compte connecté ;
//! - `userdata/<compte>/config/localconfig.vdf` : temps de jeu et dernière
//!   partie de ce compte ;
//! - `appcache/librarycache/` : les images (jaquette, bannière, logo).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// Un nœud KeyValues : un texte ou une table.
#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Text(String),
    Table(Vec<(String, Vdf)>),
}

impl Vdf {
    /// La valeur d'une clé (la casse varie d'une version de Steam à l'autre).
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Table(entries) => entries
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .map(|(_, v)| v),
            Vdf::Text(_) => None,
        }
    }

    /// Suit un chemin de clés.
    pub fn at(&self, path: &[&str]) -> Option<&Vdf> {
        path.iter().try_fold(self, |node, key| node.get(key))
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Text(t) => Some(t),
            Vdf::Table(_) => None,
        }
    }

    pub fn number(&self, key: &str) -> Option<u64> {
        self.text(key)?.trim().parse().ok()
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Table(entries) => entries,
            Vdf::Text(_) => &[],
        }
    }
}

/// Profondeur d'imbrication acceptée (localconfig.vdf en a une dizaine).
const MAX_DEPTH: usize = 64;

/// Taille lue au plus dans un fichier de Steam (localconfig.vdf fait
/// quelques Mo avec une grande bibliothèque).
const MAX_FILE: u64 = 16 * 1024 * 1024;

/// Taille d'une image servie au plus.
const MAX_ART: u64 = 20 * 1024 * 1024;

/// Lit un texte KeyValues. Tolérant : un fichier tronqué donne ce qui a pu
/// être lu ; seule une forme impossible (accolade fermante en trop) échoue.
pub fn parse(text: &str) -> Result<Vdf, String> {
    let tokens = Tokens {
        chars: text.chars().peekable(),
    };
    let mut stack: Vec<(String, Vec<(String, Vdf)>)> = vec![(String::new(), Vec::new())];
    let mut key: Option<String> = None;
    for token in tokens {
        match token {
            Token::Open => {
                // Un fichier piégé (un jeu peut écrire chez Steam) ne doit pas
                // faire déborder la pile : Steam n'imbrique jamais si profond.
                if stack.len() > MAX_DEPTH {
                    return Err("imbrication trop profonde".into());
                }
                let name = key.take().unwrap_or_default();
                stack.push((name, Vec::new()));
            }
            Token::Close => {
                if stack.len() < 2 {
                    return Err("accolade fermante en trop".into());
                }
                let (name, entries) = stack.pop().expect("au moins deux niveaux");
                stack
                    .last_mut()
                    .expect("racine")
                    .1
                    .push((name, Vdf::Table(entries)));
                key = None;
            }
            Token::Text(t) => match key.take() {
                None => key = Some(t),
                Some(k) => stack.last_mut().expect("racine").1.push((k, Vdf::Text(t))),
            },
        }
    }
    while stack.len() > 1 {
        let (name, entries) = stack.pop().expect("au moins deux niveaux");
        stack
            .last_mut()
            .expect("racine")
            .1
            .push((name, Vdf::Table(entries)));
    }
    Ok(Vdf::Table(stack.pop().expect("racine").1))
}

enum Token {
    Open,
    Close,
    Text(String),
}

struct Tokens<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        loop {
            let c = self.chars.next()?;
            match c {
                c if c.is_whitespace() => continue,
                '{' => return Some(Token::Open),
                '}' => return Some(Token::Close),
                '/' if self.chars.peek() == Some(&'/') => {
                    for c in self.chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                '"' => {
                    let mut text = String::new();
                    while let Some(c) = self.chars.next() {
                        match c {
                            '"' => break,
                            '\\' => match self.chars.next() {
                                Some('n') => text.push('\n'),
                                Some('t') => text.push('\t'),
                                Some(other) => text.push(other),
                                None => break,
                            },
                            c => text.push(c),
                        }
                    }
                    return Some(Token::Text(text));
                }
                // Mot sans guillemets (rare, ex. #include) ; ou condition [$WIN32].
                '[' => {
                    for c in self.chars.by_ref() {
                        if c == ']' {
                            break;
                        }
                    }
                }
                c => {
                    let mut text = String::from(c);
                    while let Some(&c) = self.chars.peek() {
                        if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                            break;
                        }
                        text.push(c);
                        self.chars.next();
                    }
                    return Some(Token::Text(text));
                }
            }
        }
    }
}

/// Lit au plus `limit` octets d'un fichier ordinaire (pas un tube ni un
/// périphérique : un lien vers /dev/zero ou une FIFO ne doit ni bloquer ni
/// remplir la mémoire du shell).
fn read_bounded(path: &Path, limit: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

fn read_vdf(path: &Path) -> Option<Vdf> {
    let bytes = read_bounded(path, MAX_FILE)?;
    // Un nom de jeu mal encodé ne doit pas faire perdre tout le fichier.
    parse(&String::from_utf8_lossy(&bytes)).ok()
}

/// Où Steam s'est installé pour ce compte. `HUBIO_STEAM_ROOT` le remplace
/// (essais).
pub fn find_root() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("HUBIO_STEAM_ROOT") {
        return Some(PathBuf::from(root));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    [
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
    ]
    .into_iter()
    .find(|p| p.join("steamapps").is_dir())
}

/// Un jeu installé (ou en cours d'installation).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Game {
    /// L'identifiant Steam du jeu (appid).
    pub id: u32,
    pub name: String,
    /// Taille sur le disque, en octets.
    pub size: u64,
    /// Le jeu est prêt à être lancé.
    pub installed: bool,
    /// Steam doit le mettre à jour (ou le télécharge).
    pub update: bool,
    /// Téléchargement en cours : octets reçus et attendus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<(u64, u64)>,
    /// Dernière partie (secondes depuis 1970), 0 si jamais lancé.
    pub last_played: u64,
    /// Temps de jeu total, en minutes.
    pub minutes: u64,
    /// Images disponibles : `cover`, `hero`, `logo`, `header`.
    pub art: Vec<&'static str>,
    /// La bibliothèque où il est installé.
    pub library: usize,
}

/// Un dossier de bibliothèque de Steam.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Library {
    pub path: PathBuf,
    /// Place libre et totale du disque, en octets (si lisible).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Steam {
    /// Steam a été lancé au moins une fois sur ce compte.
    pub found: bool,
    /// Un compte Steam est connecté (le temps de jeu en dépend).
    pub signed_in: bool,
    pub games: Vec<Game>,
    pub libraries: Vec<Library>,
}

/// Les outils que Steam installe comme des jeux (Proton, runtimes) : pas des
/// jeux, on ne les montre pas.
fn is_tool(id: u32, name: &str) -> bool {
    const TOOLS: &[u32] = &[228980, 1070560, 1391110, 1628350, 1493710, 2180100];
    TOOLS.contains(&id)
        || name.starts_with("Proton")
        || name.starts_with("Steam Linux Runtime")
        || name.starts_with("Steamworks Common")
}

/// Les images d'un jeu dans le cache de Steam, par nom de fichier. Trois
/// rangements selon la version de Steam : `<id>_<nom>` à plat,
/// `<id>/<nom>`, ou `<id>/<empreinte>/<nom>`.
fn art_file(root: &Path, id: u32, file: &str) -> Option<PathBuf> {
    let cache = root.join("appcache/librarycache");
    let flat = cache.join(format!("{id}_{file}"));
    if flat.is_file() {
        return Some(flat);
    }
    let dir = cache.join(id.to_string());
    let direct = dir.join(file);
    if direct.is_file() {
        return Some(direct);
    }
    let mut nested: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .flatten()
        .map(|e| e.path().join(file))
        .filter(|p| p.is_file())
        .collect();
    nested.sort();
    nested.pop()
}

/// Les noms de fichiers de chaque sorte d'image.
const ART: &[(&str, &[&str])] = &[
    ("cover", &["library_600x900.jpg", "library_capsule.jpg"]),
    ("hero", &["library_hero.jpg"]),
    ("logo", &["logo.png"]),
    ("header", &["header.jpg", "library_header.jpg"]),
];

/// Le fichier d'une image d'un jeu (`kind` parmi `cover`, `hero`, `logo`,
/// `header`).
pub fn art(root: &Path, id: u32, kind: &str) -> Option<PathBuf> {
    let (_, files) = ART.iter().find(|(k, _)| *k == kind)?;
    files.iter().find_map(|f| art_file(root, id, f))
}

/// Les octets d'une image, seulement si le fichier est bien dans le cache
/// d'images de Steam (un lien qui en sort est refusé) et de taille raisonnable.
pub fn art_bytes(root: &Path, id: u32, kind: &str) -> Option<(PathBuf, Vec<u8>)> {
    let file = std::fs::canonicalize(art(root, id, kind)?).ok()?;
    let cache = std::fs::canonicalize(root.join("appcache/librarycache")).ok()?;
    if !file.starts_with(&cache) {
        return None;
    }
    let bytes = read_bounded(&file, MAX_ART)?;
    Some((file, bytes))
}

/// Le compte Steam connecté en dernier : son identifiant court (dossier
/// `userdata/<id>`).
fn current_account(root: &Path) -> Option<u64> {
    let users = read_vdf(&root.join("config/loginusers.vdf"))?;
    let users = users.get("users")?;
    let mut best = None;
    for (steam_id, user) in users.entries() {
        let Ok(id64) = steam_id.parse::<u64>() else {
            continue;
        };
        let recent = user.number("MostRecent").unwrap_or(0) == 1;
        let stamp = user.number("Timestamp").unwrap_or(0);
        let rank = (recent, stamp);
        if best.is_none_or(|(r, _)| rank > r) {
            best = Some((rank, id64));
        }
    }
    best.map(|(_, id64)| id64.wrapping_sub(76_561_197_960_265_728))
}

/// Temps de jeu (minutes) et dernière partie par jeu, pour le compte connecté.
fn playtimes(root: &Path, account: Option<u64>) -> BTreeMap<u32, (u64, u64)> {
    let mut out = BTreeMap::new();
    let Some(account) = account else {
        return out;
    };
    let file = root.join(format!("userdata/{account}/config/localconfig.vdf"));
    let Some(config) = read_vdf(&file) else {
        return out;
    };
    let Some(apps) = config.at(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
    else {
        return out;
    };
    for (id, app) in apps.entries() {
        let Ok(id) = id.parse::<u32>() else { continue };
        let minutes = app.number("Playtime").unwrap_or(0);
        let last = app.number("LastPlayed").unwrap_or(0);
        out.insert(id, (minutes, last));
    }
    out
}

pub(crate) fn disk_space(path: &Path) -> (Option<u64>, Option<u64>) {
    match rustix::fs::statvfs(path) {
        Ok(s) => (
            Some(s.f_bavail.saturating_mul(s.f_frsize)),
            Some(s.f_blocks.saturating_mul(s.f_frsize)),
        ),
        Err(_) => (None, None),
    }
}

/// Lit la bibliothèque. Sans Steam (jamais lancé), `found` est faux.
pub fn read(root: Option<&Path>) -> Steam {
    let Some(root) = root.filter(|r| r.join("steamapps").is_dir()) else {
        return Steam::default();
    };
    let mut paths = vec![root.to_path_buf()];
    if let Some(folders) = read_vdf(&root.join("steamapps/libraryfolders.vdf")) {
        let folders = folders.get("libraryfolders").unwrap_or(&folders);
        for (_, folder) in folders.entries() {
            if let Some(path) = folder.text("path").map(PathBuf::from) {
                let same = |p: &PathBuf| {
                    p == &path || std::fs::canonicalize(p).ok() == std::fs::canonicalize(&path).ok()
                };
                if !paths.iter().any(same) {
                    paths.push(path);
                }
            }
        }
    }
    let account = current_account(root);
    let times = playtimes(root, account);
    let mut games = Vec::new();
    let mut libraries = Vec::new();
    for path in paths {
        let steamapps = path.join("steamapps");
        let Ok(dir) = std::fs::read_dir(&steamapps) else {
            continue;
        };
        let library = libraries.len();
        let (free, total) = disk_space(&path);
        libraries.push(Library { path, free, total });
        let mut manifests: Vec<PathBuf> = dir
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("appmanifest_") && n.ends_with(".acf"))
            })
            .collect();
        manifests.sort();
        for manifest in manifests {
            let Some(doc) = read_vdf(&manifest) else {
                continue;
            };
            let Some(state) = doc.get("AppState") else {
                continue;
            };
            let Some(id) = state.number("appid").and_then(|i| u32::try_from(i).ok()) else {
                continue;
            };
            let name = state.text("name").unwrap_or_default().trim().to_string();
            if name.is_empty() || is_tool(id, &name) || games.iter().any(|g: &Game| g.id == id) {
                continue;
            }
            // StateFlags : 4 = installé ; 2 = mise à jour requise ;
            // 256 = mise à jour en cours ; 512 = en pause ; 1024 = commencée ;
            // 1048576 = téléchargement.
            let flags = state.number("StateFlags").unwrap_or(0);
            let to_download = state.number("BytesToDownload").unwrap_or(0);
            let downloaded = state.number("BytesDownloaded").unwrap_or(0);
            let busy = to_download > 0 && downloaded < to_download;
            let (minutes, last_config) = times.get(&id).copied().unwrap_or((0, 0));
            let last_played = state.number("LastPlayed").unwrap_or(0).max(last_config);
            games.push(Game {
                id,
                name,
                size: state.number("SizeOnDisk").unwrap_or(0),
                installed: flags & 4 != 0,
                update: flags & (2 | 256 | 512 | 1024 | 1_048_576) != 0 || busy,
                download: busy.then_some((downloaded, to_download)),
                last_played,
                minutes,
                art: ART
                    .iter()
                    .filter(|(kind, _)| art(root, id, kind).is_some())
                    .map(|(kind, _)| *kind)
                    .collect(),
                library,
            });
        }
    }
    games.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Steam {
        found: true,
        signed_in: account.is_some(),
        games,
        libraries,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_valve_format() {
        let doc = parse(
            r#"
            // commentaire
            "AppState"
            {
                "appid"     "620"
                "name"      "Un \"jeu\""
                "UserConfig" { "language" "french" }
            }
            "#,
        )
        .unwrap();
        let state = doc.get("appstate").unwrap();
        assert_eq!(state.number("appid"), Some(620));
        assert_eq!(state.text("name"), Some("Un \"jeu\""));
        assert_eq!(
            state.at(&["userconfig"]).unwrap().text("Language"),
            Some("french")
        );
        assert!(parse("}").is_err());
        assert!(parse(&"\"a\" {".repeat(1_000_000)).is_err());
        // Tronqué : ce qui a été lu reste.
        let cut = parse(r#""a" { "b" "1" "#).unwrap();
        assert_eq!(cut.at(&["a"]).unwrap().number("b"), Some(1));
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn manifest(id: u32, name: &str, flags: u32, last: u64) -> String {
        format!(
            "\"AppState\" {{ \"appid\" \"{id}\" \"name\" \"{name}\" \"StateFlags\" \"{flags}\" \"SizeOnDisk\" \"1000\" \"LastPlayed\" \"{last}\" }}"
        )
    }

    #[test]
    fn reads_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Steam");
        let other = dir.path().join("Jeux");
        write(
            &root.join("steamapps/libraryfolders.vdf"),
            &format!(
                "\"libraryfolders\" {{ \"0\" {{ \"path\" \"{}\" }} \"1\" {{ \"path\" \"{}\" }} }}",
                root.display(),
                other.display()
            ),
        );
        write(
            &root.join("steamapps/appmanifest_10.acf"),
            &manifest(10, "Ancien", 4, 100),
        );
        write(
            &root.join("steamapps/appmanifest_1493710.acf"),
            &manifest(1493710, "Proton Experimental", 4, 0),
        );
        write(
            &other.join("steamapps/appmanifest_20.acf"),
            &manifest(20, "Récent", 6, 200),
        );
        write(
            &root.join("config/loginusers.vdf"),
            "\"users\" { \"76561197960265738\" { \"MostRecent\" \"1\" } }",
        );
        write(
            &root.join("userdata/10/config/localconfig.vdf"),
            "\"UserLocalConfigStore\" { \"Software\" { \"Valve\" { \"Steam\" { \"apps\" { \"10\" { \"Playtime\" \"90\" \"LastPlayed\" \"300\" } } } } } }",
        );
        write(
            &root.join("appcache/librarycache/10/abc/library_600x900.jpg"),
            "x",
        );
        write(&root.join("appcache/librarycache/20_library_hero.jpg"), "x");

        let steam = read(Some(&root));
        assert!(steam.found && steam.signed_in);
        assert_eq!(steam.libraries.len(), 2);
        let names: Vec<&str> = steam.games.iter().map(|g| g.name.as_str()).collect();
        // Proton n'est pas un jeu ; le plus récent d'abord (localconfig l'emporte).
        assert_eq!(names, ["Ancien", "Récent"]);
        let older_game = &steam.games[0];
        assert_eq!((older_game.minutes, older_game.last_played), (90, 300));
        assert_eq!(older_game.art, ["cover"]);
        assert!(older_game.installed && !older_game.update);
        let recent = &steam.games[1];
        assert!(recent.update && recent.installed);
        assert_eq!(recent.library, 1);
        assert_eq!(recent.art, ["hero"]);
        assert!(art(&root, 10, "cover").is_some());
        assert!(art(&root, 10, "autre").is_none());

        assert!(!read(Some(&dir.path().join("absent"))).found);
    }
}
