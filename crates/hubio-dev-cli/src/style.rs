//! Le rendu dans le terminal : couleurs de l'aide, tableaux, bandeaux et
//! messages. Les couleurs disparaissent d'elles-mêmes hors d'un terminal ou
//! avec NO_COLOR (anstream pour le texte, comfy-table pour les tableaux).

use std::path::Path;
use std::process::Command;

use anstyle::{AnsiColor, Effects, Style};
use clap::builder::Styles;
use comfy_table::modifiers::UTF8_ROUND_CORNERS;
use comfy_table::presets::UTF8_FULL_CONDENSED;
use comfy_table::{Attribute, Cell, Color, ContentArrangement, Table};

pub const ACCENT: Style = AnsiColor::Cyan.on_default().effects(Effects::BOLD);
pub const OK: Style = AnsiColor::Green.on_default().effects(Effects::BOLD);
pub const BAD: Style = AnsiColor::Red.on_default().effects(Effects::BOLD);
pub const DIM: Style = Style::new().effects(Effects::DIMMED);
pub const BOLD: Style = Style::new().effects(Effects::BOLD);

/// Les couleurs de l'aide générée par clap, dans l'esprit de Typer/Rich.
pub fn help_styles() -> Styles {
    Styles::styled()
        .header(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
        .usage(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
        .literal(ACCENT)
        .placeholder(AnsiColor::Magenta.on_default())
        .valid(OK)
        .invalid(AnsiColor::Yellow.on_default().effects(Effects::BOLD))
        .error(BAD)
}

/// Le bandeau en tête des commandes : « ◆ hubio-dev-cli · titre  détail ».
pub fn banner(title: &str, detail: &str) {
    anstream::println!(
        "{ACCENT}◆ hubio-dev-cli{ACCENT:#} {DIM}·{DIM:#} {BOLD}{title}{BOLD:#}  {DIM}{detail}{DIM:#}"
    );
}

/// Une ligne de séparation titrée, comme le `Rule` de Rich.
pub fn rule(title: &str) {
    let width: usize = 72;
    let fill = width.saturating_sub(title.chars().count() + 4);
    anstream::println!("\n{ACCENT}━━ {title} {}{ACCENT:#}", "━".repeat(fill));
}

/// Un tableau à bords arrondis, en-tête en gras.
pub fn table(headers: &[&str]) -> Table {
    let mut t = Table::new();
    t.load_preset(UTF8_FULL_CONDENSED)
        .apply_modifier(UTF8_ROUND_CORNERS)
        .set_content_arrangement(ContentArrangement::Dynamic)
        .set_header(headers.iter().map(|h| {
            Cell::new(h)
                .add_attribute(Attribute::Bold)
                .fg(Color::Yellow)
        }));
    // Largeur du terminal inconnue (sortie redirigée) : 100 colonnes.
    if t.width().is_none() {
        t.set_width(100);
    }
    if std::env::var_os("NO_COLOR").is_some() {
        t.force_no_tty();
    }
    t
}

pub fn status_cell(ok: bool, yes: &str, no: &str) -> Cell {
    if ok {
        Cell::new(format!("✓ {yes}"))
            .fg(Color::Green)
            .add_attribute(Attribute::Bold)
    } else {
        Cell::new(format!("✗ {no}"))
            .fg(Color::Red)
            .add_attribute(Attribute::Bold)
    }
}

pub fn dim_cell(text: impl ToString) -> Cell {
    Cell::new(text).add_attribute(Attribute::Dim)
}

/// Annonce la commande lancée : le script (relatif au dépôt), ses arguments
/// et les variables d'environnement que la CLI lui passe.
pub fn announce(root: &Path, c: &Command) {
    let mut parts: Vec<String> = Vec::new();
    for (k, v) in c.get_envs() {
        if let Some(v) = v {
            parts.push(format!(
                "{}={}",
                k.to_string_lossy(),
                shell_quote(&v.to_string_lossy())
            ));
        }
    }
    let program = c.get_program().to_string_lossy().into_owned();
    let mut args = c
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .peekable();
    // `bash /chemin/du/depot/os/build.sh` s'affiche `os/build.sh`.
    if program == "bash" {
        if let Some(first) = args.next() {
            let p = Path::new(&first);
            parts.push(p.strip_prefix(root).unwrap_or(p).display().to_string());
        }
    } else {
        parts.push(program);
    }
    parts.extend(args.map(|a| shell_quote(&a)));
    anstream::eprintln!("{ACCENT}▶{ACCENT:#} {BOLD}{}{BOLD:#}", parts.join(" "));
}

fn shell_quote(s: &str) -> String {
    if s.is_empty() {
        "''".into()
    } else if s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c))
    {
        s.into()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

pub fn error(message: &str) {
    anstream::eprintln!("{BAD}✗ error:{BAD:#} {message}");
}
