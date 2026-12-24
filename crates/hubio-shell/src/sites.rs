//! What the shell keeps about a site of the Web to show it well: how big the
//! user likes it, and its icon. Both live in the folder of the Web's data
//! (`--web-data`), and only for the pages of the hubs' Web tabs and the Web
//! apps: a visit leaves nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// The sizes a page steps through, in percent.
const LEVELS: [u16; 15] = [
    30, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400,
];
/// The icons kept, and the side they are kept at (shown at 16 to 20 px).
const MAX_ICONS: usize = 400;
const ICON_SIDE: u32 = 64;

/// One step bigger or smaller, or the page's own size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Default)]
pub struct Sites {
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    dir: Option<PathBuf>,
    /// By site (registrable domain): those that differ from 100.
    zooms: BTreeMap<String, u16>,
    /// The sites sized during a visit only: not written.
    passing: std::collections::BTreeSet<String>,
    /// By host: the version of its icon (it changes with the picture).
    icons: BTreeMap<String, u32>,
    pictures: BTreeMap<String, Vec<u8>>,
}

/// The site an address belongs to.
fn site(url: &str) -> Option<String> {
    let host = hubio_manifest::web::visit_host(url)?;
    Some(hubio_manifest::web::site_of(&host).unwrap_or(host))
}

/// A host as the name of a file: nothing else than a domain name.
fn file_name(host: &str) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
    (!host.is_empty() && host.len() <= 200 && !host.starts_with('.') && host.chars().all(plain))
        .then(|| format!("{host}.png"))
}

/// A picture's version: the same picture, the same number.
fn version(png: &[u8]) -> u32 {
    png.iter().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
    })
}

impl Sites {
    /// Reads what is kept in this folder.
    pub fn open(&self, dir: PathBuf) {
        let mut k = self.kept.lock().expect("sites lock");
        k.zooms = std::fs::read(dir.join("zoom.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<BTreeMap<String, u16>>(&b).ok())
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, z)| LEVELS.contains(z))
            .collect();
        for entry in std::fs::read_dir(dir.join("icons"))
            .into_iter()
            .flatten()
            .flatten()
            .take(MAX_ICONS)
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(host) = name.strip_suffix(".png")
                && let Ok(png) = std::fs::read(entry.path())
            {
                k.icons.insert(host.to_owned(), version(&png));
                k.pictures.insert(host.to_owned(), png);
            }
        }
        k.dir = Some(dir);
    }

    /// How big the pages of this address's site are shown, in percent.
    pub fn zoom(&self, url: &str) -> u16 {
        let Some(site) = site(url) else { return 100 };
        let k = self.kept.lock().expect("sites lock");
        k.zooms.get(&site).copied().unwrap_or(100)
    }

    /// Another size for that site; `keep`: also the next time Hubio starts.
    pub fn step(&self, url: &str, zoom: Zoom, keep: bool) -> Option<u16> {
        let site = site(url)?;
        let mut k = self.kept.lock().expect("sites lock");
        let now = k.zooms.get(&site).copied().unwrap_or(100);
        let next = match zoom {
            Zoom::In => LEVELS.iter().copied().find(|l| *l > now).unwrap_or(now),
            Zoom::Out => LEVELS
                .iter()
                .rev()
                .copied()
                .find(|l| *l < now)
                .unwrap_or(now),
            Zoom::Reset => 100,
        };
        // A site sized in a Web tab stays so when resized in a visit.
        let known = k.zooms.contains_key(&site) && !k.passing.contains(&site);
        if next == 100 {
            k.zooms.remove(&site);
        } else {
            k.zooms.insert(site.clone(), next);
        }
        if keep || known {
            k.passing.remove(&site);
        } else if next != 100 {
            k.passing.insert(site);
        }
        k.write_zooms();
        Some(next)
    }

    /// A visit closed: the sizes chosen during it are forgotten with it.
    pub fn visit_closed(&self) {
        let mut k = self.kept.lock().expect("sites lock");
        for site in std::mem::take(&mut k.passing) {
            k.zooms.remove(&site);
        }
    }

    /// The icon a page of `host` gave, as Servo hands it: RGBA pixels.
    pub fn set_icon(&self, host: &str, picture: image::RgbaImage) {
        let Some(name) = file_name(host) else { return };
        let picture = image::DynamicImage::ImageRgba8(picture);
        let small = if picture.width() > ICON_SIDE || picture.height() > ICON_SIDE {
            picture.resize(ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Lanczos3)
        } else {
            picture
        };
        let mut png = std::io::Cursor::new(Vec::new());
        if small.write_to(&mut png, image::ImageFormat::Png).is_err() {
            return;
        }
        let png = png.into_inner();
        let mut k = self.kept.lock().expect("sites lock");
        let version = version(&png);
        if k.icons.get(host) == Some(&version)
            || (!k.icons.contains_key(host) && k.icons.len() >= MAX_ICONS)
        {
            return;
        }
        if let Some(dir) = k.dir.as_ref().map(|d| d.join("icons")) {
            let written =
                std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(name), &png));
            if let Err(e) = written {
                eprintln!("hubio-shell: icon of a site not kept: {e}");
            }
        }
        k.icons.insert(host.to_owned(), version);
        k.pictures.insert(host.to_owned(), png);
    }

    pub fn icon(&self, host: &str) -> Option<Vec<u8>> {
        let k = self.kept.lock().expect("sites lock");
        k.pictures.get(host).cloned()
    }

    /// The hosts that have an icon, and its version.
    pub fn icons(&self) -> BTreeMap<String, u32> {
        self.kept.lock().expect("sites lock").icons.clone()
    }

    /// Forgets the icons of the hosts `keep` refuses.
    pub fn forget_icons(&self, keep: impl Fn(&str) -> bool) {
        let mut k = self.kept.lock().expect("sites lock");
        let gone: Vec<String> = k.icons.keys().filter(|h| !keep(h)).cloned().collect();
        for host in gone {
            k.icons.remove(&host);
            k.pictures.remove(&host);
            if let (Some(dir), Some(name)) = (&k.dir, file_name(&host)) {
                let _ = std::fs::remove_file(dir.join("icons").join(name));
            }
        }
    }
}

impl Kept {
    fn write_zooms(&self) {
        let Some(dir) = &self.dir else { return };
        let kept: BTreeMap<_, _> = self
            .zooms
            .iter()
            .filter(|(site, _)| !self.passing.contains(*site))
            .collect();
        let bytes = serde_json::to_vec(&kept).expect("a map of numbers");
        let part = dir.join("zoom.json.part");
        let written = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&part, bytes))
            .and_then(|()| std::fs::rename(&part, dir.join("zoom.json")));
        if let Err(e) = written {
            eprintln!("hubio-shell: page sizes not kept: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_is_for_the_whole_site_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let sites = Sites::default();
        sites.open(dir.path().to_owned());
        let page = "https://en.wikipedia.org/wiki/Lisbon";
        assert_eq!(sites.zoom(page), 100);
        assert_eq!(sites.step(page, Zoom::In, true), Some(110));
        assert_eq!(sites.step(page, Zoom::In, true), Some(125));
        assert_eq!(sites.zoom("https://fr.wikipedia.org/"), 125);
        assert_eq!(sites.zoom("https://example.org/"), 100);
        assert_eq!(sites.step("hubio://ui/", Zoom::In, true), None);

        let again = Sites::default();
        again.open(dir.path().to_owned());
        assert_eq!(again.zoom(page), 125);
        assert_eq!(again.step(page, Zoom::Reset, true), Some(100));
        let last = Sites::default();
        last.open(dir.path().to_owned());
        assert_eq!(last.zoom(page), 100);
    }

    #[test]
    fn a_visit_leaves_no_size() {
        let dir = tempfile::tempdir().unwrap();
        let sites = Sites::default();
        sites.open(dir.path().to_owned());
        assert_eq!(sites.step("https://a.example/", Zoom::Out, false), Some(90));
        assert_eq!(sites.step("https://b.example/", Zoom::Out, true), Some(90));
        let written = std::fs::read_to_string(dir.path().join("zoom.json")).unwrap();
        assert!(!written.contains("a.example"), "{written}");
        sites.visit_closed();
        assert_eq!(sites.zoom("https://a.example/"), 100);
        assert_eq!(sites.zoom("https://b.example/"), 90);
    }

    #[test]
    fn icons_are_small_kept_and_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let sites = Sites::default();
        sites.open(dir.path().to_owned());
        let big = image::RgbaImage::from_pixel(512, 512, image::Rgba([200, 10, 10, 255]));
        sites.set_icon("www.example.org", big.clone());
        sites.set_icon("../../etc", big);
        assert_eq!(sites.icons().len(), 1);
        let png = sites.icon("www.example.org").unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().width(), ICON_SIDE);

        let again = Sites::default();
        again.open(dir.path().to_owned());
        assert_eq!(again.icons(), sites.icons());
        again.forget_icons(|h| h != "www.example.org");
        assert!(again.icons().is_empty());
        assert!(!dir.path().join("icons/www.example.org.png").exists());
    }
}
