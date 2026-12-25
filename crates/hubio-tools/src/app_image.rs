//! `app_image_add`: a picture for a generated app, copied from the user's
//! files or from the Web, once the user says yes.
//!
//! An app has no network and `app_create` writes text only: this is the one
//! way a picture gets in. The app itself still reaches nothing outside. Each
//! picture is checked by its bytes (PNG, JPEG or WebP, whatever its name or
//! the site says), bounded, and kept with where it comes from and its licence
//! ([`CREDITS`], in the app's folder, that the app can show).
//!
//! Rights: `app:<id>:import` (asked by default), plus the right to read the
//! source, `fs:<path>:read` or `net:<host>:read`. The core checks first that
//! the app is a generated one.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use hubio_manifest::{Capability, ComponentId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::check_app_path;
use crate::{
    HomePath, Labels, Tool, ToolContext, ToolEffect, ToolError, ToolRun, parse, schema_of,
};

pub const TOOL: &str = "app_image_add";
/// Where an app's pictures come from, next to its files.
pub const CREDITS: &str = "image-credits.json";
pub const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp"];
/// A picture at most (8 MiB; the same limit as `hubio-webd`).
pub const MAX_IMAGE: usize = 8 * 1024 * 1024;
/// The pictures of one app at most.
pub const MAX_IMAGES: usize = 24;
pub const MAX_IMAGES_SIZE: u64 = 40 * 1024 * 1024;
/// Width and height at most: a small file can hold a huge picture.
const MAX_SIDE: usize = 8192;
const MAX_PIXELS: usize = 40_000_000;

/// The arguments of `app_image_add`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImageArgs {
    /// The generated app that gets the picture (e.g. "user.lisbon"): create it first with app_create.
    pub app: String,
    /// Where to take the picture: a file of the user ("~/Pictures/alfama.jpg") or the https address of the picture itself (not of a page that shows it).
    pub from: String,
    /// Its path in the app, as its pages name it: "img/alfama.jpg". png, jpg, jpeg or webp, matching the real type. A picture already there is replaced.
    pub to: String,
    /// Its licence as the source states it, e.g. "CC BY-SA 4.0", "public domain". Required for the Web; write "unknown" if you did not find it, never guess.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// Who made it, as the source states it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The page that shows the picture and its licence (https), when it comes from the Web.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
}

/// Where the picture is taken.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    File(HomePath),
    /// The normalised address, and its host.
    Web(String, String),
}

/// A picture of an app, as kept in [`CREDITS`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Credit {
    pub path: String,
    /// The address or the file it was taken from.
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    pub width: usize,
    pub height: usize,
    pub bytes: u64,
}

impl ImageArgs {
    pub fn parse(args: &Value) -> Result<Self, ToolError> {
        let mut a: ImageArgs = parse(args)?;
        a.app = a.app.trim().to_owned();
        a.app
            .parse::<ComponentId>()
            .map_err(|_| ToolError::Invalid(format!("invalid app identifier: {}", a.app)))?;
        check_app_path(&a.to, IMAGE_EXTENSIONS)?;
        let source = a.source()?;
        for (name, text) in [("license", &mut a.license), ("author", &mut a.author)] {
            if let Some(t) = text {
                *t = t.trim().to_owned();
                if t.chars().count() > 160 || t.chars().any(char::is_control) {
                    return Err(ToolError::Invalid(format!(
                        "{name}: one line, 160 characters at most"
                    )));
                }
            }
            if text.as_deref() == Some("") {
                *text = None;
            }
        }
        if matches!(source, Source::Web(..)) && a.license.is_none() {
            return Err(ToolError::Invalid(
                "license: say under which licence the source gives this picture (“unknown” if you did not find it)".into(),
            ));
        }
        if let Some(page) = &a.page {
            a.page = Some(https(page)?.0);
        }
        Ok(a)
    }

    pub fn source(&self) -> Result<Source, ToolError> {
        // The user says yes to what the card shows, which is this text: only
        // one way to write each source, so that it can't read as another.
        if self.from.starts_with("~/") {
            return HomePath::parse(&self.from).map(Source::File);
        }
        let (url, host) = https(&self.from)?;
        if url != self.from {
            return Err(ToolError::Invalid(format!(
                "from: write the address exactly as {url}"
            )));
        }
        Ok(Source::Web(url, host))
    }
}

fn https(raw: &str) -> Result<(String, String), ToolError> {
    let (url, host) = crate::web::web_address(raw)?;
    if !url.starts_with("https://") {
        return Err(ToolError::Invalid(format!(
            "“{}”: only https addresses and files under ~ are accepted",
            raw.trim()
        )));
    }
    Ok((url, host))
}

/// Held while an app's folder changes: `app_create` swaps it whole, and a
/// picture written in between would be lost.
pub fn writing() -> MutexGuard<'static, ()> {
    static WRITING: Mutex<()> = Mutex::new(());
    WRITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The pictures of the app in `dir`. None if it has none.
pub fn credits(dir: &Path) -> Result<Vec<Credit>, ToolError> {
    match std::fs::read(dir.join(CREDITS)) {
        Ok(b) => serde_json::from_slice(&b)
            .map_err(|e| ToolError::Failed(format!("{CREDITS} can't be read: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(ToolError::Failed(format!("{CREDITS} can't be read: {e}"))),
    }
}

/// What the bytes really are: the extensions that go with it, its size.
fn inspect(bytes: &[u8]) -> Result<(&'static [&'static str], usize, usize), ToolError> {
    use imagesize::ImageType;
    let extensions: &[&str] = match imagesize::image_type(bytes) {
        Ok(ImageType::Png) => &["png"],
        Ok(ImageType::Jpeg) => &["jpg", "jpeg"],
        Ok(ImageType::Webp) => &["webp"],
        _ => {
            return Err(ToolError::Failed(
                "this is not a PNG, JPEG or WebP picture: nothing was added. If it is a web page, give the address of the picture itself".into(),
            ));
        }
    };
    let size = imagesize::blob_size(bytes)
        .map_err(|e| ToolError::Failed(format!("damaged picture, nothing was added: {e}")))?;
    if size.width == 0 || size.height == 0 {
        return Err(ToolError::Failed("empty picture, nothing was added".into()));
    }
    if size.width.max(size.height) > MAX_SIDE || size.width.saturating_mul(size.height) > MAX_PIXELS
    {
        return Err(ToolError::Failed(format!(
            "picture too large ({} × {} pixels), nothing was added: {MAX_SIDE} pixels a side and {} megapixels at most",
            size.width,
            size.height,
            MAX_PIXELS / 1_000_000
        )));
    }
    Ok((extensions, size.width, size.height))
}

/// Writes `bytes` next to `path`, to be renamed to it.
fn stage(path: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let mut name = std::ffi::OsString::from(".");
    name.push(path.file_name().unwrap_or_default());
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    std::fs::write(&tmp, bytes)?;
    // Read by the shell (group hubio), changed by the core alone.
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o640))?;
    Ok(tmp)
}

/// Puts a checked picture in the app, and its credit.
fn add(dir: &Path, a: &ImageArgs, source: String, bytes: &[u8]) -> Result<Credit, ToolError> {
    let (extensions, width, height) = inspect(bytes)?;
    let ext = a.to.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    if !extensions.contains(&ext) {
        return Err(ToolError::Failed(format!(
            "this picture is really a {}: nothing was added. Call again with a “to” ending in .{}",
            extensions[0].to_uppercase(),
            extensions[0]
        )));
    }
    let _writing = writing();
    if !dir.join("hubio.toml").is_file() {
        return Err(ToolError::Failed(format!("the app {} is gone", a.app)));
    }
    let mut credits = credits(dir)?;
    credits.retain(|c| c.path != a.to);
    let kept: u64 = credits.iter().map(|c| c.bytes).sum();
    if credits.len() >= MAX_IMAGES || kept + bytes.len() as u64 > MAX_IMAGES_SIZE {
        return Err(ToolError::Failed(format!(
            "the app has too many pictures, nothing was added: {MAX_IMAGES} pictures and {} MiB at most. app_create with keep_images drops some",
            MAX_IMAGES_SIZE / (1024 * 1024)
        )));
    }
    let credit = Credit {
        path: a.to.clone(),
        source,
        page: a.page.clone(),
        license: a.license.clone(),
        author: a.author.clone(),
        width,
        height,
        bytes: bytes.len() as u64,
    };
    credits.push(credit.clone());
    let target = dir.join(&a.to);
    if let Some(parent) = target.parent().filter(|p| !p.exists()) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(parent)?;
        for folder in parent.ancestors().take_while(|p| *p != dir) {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o750))?;
        }
    }
    let list = serde_json::to_vec_pretty(&credits).map_err(|e| ToolError::Failed(e.to_string()))?;
    // The picture first in full next to its place: a credit never names one
    // that could not be written.
    let ready = stage(&target, bytes)?;
    std::fs::rename(stage(&dir.join(CREDITS), &list)?, dir.join(CREDITS))?;
    std::fs::rename(ready, &target)?;
    Ok(credit)
}

pub(crate) struct AppImageAdd;

impl Tool for AppImageAdd {
    fn name(&self) -> &'static str {
        TOOL
    }
    fn description(&self) -> &'static str {
        "Copies a picture (PNG, JPEG or WebP, 8 MiB at most) into a generated app, from the user's files or from an https address, with its source and licence. The user approves each one. The app then shows it as one of its files (<img src=\"img/alfama.jpg\">); it still can't load anything from the Web itself. Its pictures and their credits are in its image-credits.json."
    }
    fn input_schema(&self) -> Value {
        schema_of::<ImageArgs>()
    }
    fn effect(&self) -> ToolEffect {
        ToolEffect::Write
    }
    fn needs(&self) -> (&'static str, &'static [&'static str]) {
        ("app", &["import"])
    }
    fn required(&self, args: &Value) -> Result<Vec<Capability>, ToolError> {
        let a = ImageArgs::parse(args)?;
        let invalid = |e: hubio_manifest::CapabilityError| ToolError::Invalid(e.to_string());
        let read = match a.source()? {
            Source::File(path) => path.capability("read")?,
            Source::Web(_, host) => Capability::new("net", &host, "read").map_err(invalid)?,
        };
        Ok(vec![
            Capability::new("app", &a.app, "import").map_err(invalid)?,
            read,
        ])
    }
    fn run(&self, ctx: &ToolContext, args: &Value) -> Result<ToolRun, ToolError> {
        let a = ImageArgs::parse(args)?;
        let dir: PathBuf = ctx
            .apps_dir()
            .ok_or_else(|| ToolError::Failed("no folder for generated apps".into()))?
            .join(&a.app);
        let too_big = || {
            ToolError::Failed(format!(
                "picture too big, nothing was added: {} MiB at most",
                MAX_IMAGE / (1024 * 1024)
            ))
        };
        let (source, bytes) = match a.source()? {
            Source::File(path) => {
                let file = ctx.home().open(path.relative())?;
                if !file.metadata()?.is_file() {
                    return Err(ToolError::Failed(format!("{} is not a file", path.tilde())));
                }
                let mut bytes = Vec::new();
                file.take(MAX_IMAGE as u64 + 1).read_to_end(&mut bytes)?;
                if bytes.len() > MAX_IMAGE {
                    return Err(too_big());
                }
                (path.tilde(), bytes)
            }
            Source::Web(url, _) => match ctx.fetch_image(&url)? {
                crate::web::Fetched::Image(bytes) if bytes.len() > MAX_IMAGE => {
                    return Err(too_big());
                }
                crate::web::Fetched::Image(bytes) => (url, bytes),
                crate::web::Fetched::Moved(to) => {
                    return Ok(ToolRun {
                        output: json!({
                            "added": false,
                            "moved_to": to,
                            "note": "This address leads to another site (moved_to): nothing was added. Call app_image_add again with from = moved_to if you still want this picture.",
                        })
                        .to_string(),
                        labels: Labels {
                            untrusted: true,
                            ..Default::default()
                        },
                        undo: None,
                    });
                }
            },
        };
        let credit = add(&dir, &a, source, &bytes)?;
        Ok(ToolRun {
            output: json!({"added": true, "app": a.app, "image": credit}).to_string(),
            labels: Labels::default(),
            undo: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a PNG of this size: enough to read its header.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        b.extend(width.to_be_bytes());
        b.extend(height.to_be_bytes());
        b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    fn args(from: &str, to: &str) -> Value {
        json!({"app": "user.lisbon", "from": from, "to": to, "license": "CC BY 4.0"})
    }

    struct Fixture {
        ctx: ToolContext,
        home: tempfile::TempDir,
        apps: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let home = tempfile::tempdir().unwrap();
        let apps = tempfile::tempdir().unwrap();
        std::fs::create_dir(apps.path().join("user.lisbon")).unwrap();
        std::fs::write(apps.path().join("user.lisbon/hubio.toml"), "").unwrap();
        let ctx = ToolContext::open(home.path()).unwrap();
        ctx.set_apps_dir(apps.path().to_path_buf());
        Fixture { ctx, home, apps }
    }

    #[test]
    fn rights_name_the_app_and_the_source() {
        let caps = |from: &str| -> Vec<String> {
            AppImageAdd
                .required(&args(from, "img/a.jpg"))
                .unwrap()
                .iter()
                .map(ToString::to_string)
                .collect()
        };
        assert_eq!(
            caps("~/Pictures/a.jpg"),
            ["app:user.lisbon:import", "fs:~/Pictures/a.jpg:read"]
        );
        assert_eq!(
            caps("https://upload.example.org/a.jpg"),
            ["app:user.lisbon:import", "net:upload.example.org:read"]
        );
        for (from, to) in [
            ("http://example.org/a.jpg", "a.jpg"),
            ("/etc/a.jpg", "a.jpg"),
            ("file:///etc/a.jpg", "a.jpg"),
            ("~/../a.jpg", "a.jpg"),
            // They would read as something else on the card.
            ("HTTPS://example.org/a.jpg", "a.jpg"),
            (" https://example.org/a.jpg", "a.jpg"),
            ("https://example.org\\@other.org/a.jpg", "a.jpg"),
            ("ht\ttps://example.org/a.jpg", "a.jpg"),
            ("~/a.jpg", "../a.jpg"),
            ("~/a.jpg", "index.html"),
            ("~/a.svg", "a.svg"),
        ] {
            assert!(
                AppImageAdd.required(&args(from, to)).is_err(),
                "{from} {to}"
            );
        }
        // From the Web, the licence is said, even to say it is unknown.
        let mut a = args("https://example.org/a.jpg", "a.jpg");
        a["license"] = json!(" ");
        assert!(AppImageAdd.required(&a).is_err());
    }

    #[test]
    fn a_picture_is_checked_by_its_bytes_and_kept_with_its_credit() {
        let f = fixture();
        let app = f.apps.path().join("user.lisbon");
        let put =
            |name: &str, bytes: &[u8]| std::fs::write(f.home.path().join(name), bytes).unwrap();
        put("a.png", &png(640, 480));
        put("page.png", b"<!doctype html><script>x</script>");
        put("bomb.png", &png(60_000, 60_000));
        put("big.png", &[png(10, 10), vec![0; MAX_IMAGE]].concat());

        let run = |from: &str, to: &str| AppImageAdd.run(&f.ctx, &args(from, to));
        for (from, to) in [
            ("~/a.png", "img/a.jpg"),
            ("~/page.png", "img/a.png"),
            ("~/bomb.png", "img/a.png"),
            ("~/big.png", "img/a.png"),
            ("~/none.png", "img/a.png"),
        ] {
            assert!(run(from, to).is_err(), "{from} {to}");
        }
        assert!(!app.join("img").exists());

        for _ in 0..2 {
            let out: Value =
                serde_json::from_str(&run("~/a.png", "img/a.png").unwrap().output).unwrap();
            assert_eq!(out["image"]["width"], 640, "{out}");
        }
        assert_eq!(std::fs::read(app.join("img/a.png")).unwrap(), png(640, 480));
        let list = credits(&app).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source, "~/a.png");
        assert_eq!(list[0].license.as_deref(), Some("CC BY 4.0"));
    }

    #[test]
    fn a_picture_from_the_web_goes_through_the_web_service() {
        use std::io::{BufRead, BufReader, Write};
        let mut f = fixture();
        let socket = f.home.path().join("webd.sock");
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let picture = png(30, 20);
        let sent = picture.clone();
        let server = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for answer in [
                json!({"ok": true, "result": {"moved_to": "https://cdn.example.net/a.png"}}),
                json!({"ok": true, "result": {"data": crate::web::encode(&sent)}}),
            ] {
                let (mut s, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(&s).read_line(&mut line).unwrap();
                asked.push(serde_json::from_str::<Value>(&line).unwrap());
                writeln!(s, "{answer}").unwrap();
            }
            asked
        });
        f.ctx.set_web(socket, Default::default());
        let a = args("https://example.org/a.png", "a.png");
        let moved = AppImageAdd.run(&f.ctx, &a).unwrap();
        assert!(moved.labels.untrusted && moved.output.contains("\"added\":false"));
        AppImageAdd.run(&f.ctx, &a).unwrap();
        let app = f.apps.path().join("user.lisbon");
        assert_eq!(std::fs::read(app.join("a.png")).unwrap(), picture);
        assert_eq!(
            credits(&app).unwrap()[0].source,
            "https://example.org/a.png"
        );
        let asked = server.join().unwrap();
        assert_eq!(asked[0]["method"], "fetch_image");
        assert_eq!(asked[0]["params"]["url"], "https://example.org/a.png");
    }
}
