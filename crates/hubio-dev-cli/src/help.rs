//! L'aide, rendue à la main dans l'esprit de Typer + Rich : l'usage, une
//! phrase, puis des blocs à bords arrondis (Arguments, Options, Commands,
//! Examples) avec le titre dans la bordure et des colonnes alignées.
//!
//! clap reste chargé de lire la ligne de commande et de signaler les erreurs ;
//! seul l'affichage de `--help`, `-h` et `help [commande]` passe par ici.

use std::any::TypeId;
use std::ffi::OsString;
use std::path::PathBuf;

use anstyle::{AnsiColor, Effects, Style};
use clap::{Arg, ArgAction, Command};

use crate::style::DIM;

const ACCENT: Style = AnsiColor::Cyan.on_default();

const USAGE: Style = AnsiColor::Yellow.on_default().effects(Effects::BOLD);
const TYPE: Style = AnsiColor::Yellow.on_default();
const NOTE: Style = AnsiColor::Yellow.on_default().effects(Effects::DIMMED);

/// Si la ligne de commande demande l'aide, renvoie le chemin de la commande
/// visée (vide pour l'aide générale).
pub fn requested(cmd: &Command, args: &[OsString]) -> Option<Vec<String>> {
    let args: Vec<String> = args
        .iter()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() {
        return Some(Vec::new());
    }
    if args[0] == "help" {
        return Some(
            args[1..]
                .iter()
                .filter(|a| cmd.find_subcommand(a).is_some())
                .take(1)
                .cloned()
                .collect(),
        );
    }
    let is_help = |a: &String| a == "-h" || a == "--help";
    let sub = args.iter().position(|a| !a.starts_with('-'));
    match sub {
        Some(i) if cmd.find_subcommand(&args[i]).is_some() => {
            let rest = &args[i + 1..];
            // `ssh` passe ses arguments à la commande lancée dans la VM :
            // seul un -h placé juste après `ssh` demande l'aide.
            let asked = if args[i] == "ssh" {
                rest.first().is_some_and(is_help)
            } else {
                rest.iter().take_while(|a| *a != "--").any(is_help)
            };
            (asked || args[..i].iter().any(is_help)).then(|| vec![args[i].clone()])
        }
        _ => args
            .iter()
            .take_while(|a| *a != "--")
            .any(is_help)
            .then(Vec::new),
    }
}

pub fn print(root: &Command, path: &[String], examples: &[(&str, &str)]) {
    let mut root = root.clone();
    root.build();
    let cmd = match path.first() {
        Some(name) => root
            .find_subcommand(name)
            .cloned()
            .unwrap_or_else(|| root.clone()),
        None => root.clone(),
    };
    let width = terminal_width();
    let bin = root.get_name().to_string();

    // L'usage, à la manière de Typer.
    let mut usage = vec![bin.clone()];
    usage.extend(path.iter().cloned());
    if cmd.get_arguments().any(|a| !a.is_positional()) {
        usage.push("[OPTIONS]".into());
    }
    for a in cmd.get_positionals() {
        let name = value_name(a);
        let many = matches!(a.get_action(), ArgAction::Append)
            || a.get_num_args().is_some_and(|n| n.max_values() > 1);
        let name = if many { format!("{name}...") } else { name };
        usage.push(if a.is_required_set() {
            name
        } else {
            format!("[{name}]")
        });
    }
    if cmd.has_subcommands() {
        usage.push("COMMAND [ARGS]...".into());
    }
    anstream::println!("\n {USAGE}Usage:{USAGE:#} {}", usage.join(" "));
    if let Some(about) = cmd.get_about() {
        anstream::println!("\n {}", sentence(&about.to_string()));
    }
    println!();

    let positionals: Vec<_> = cmd.get_positionals().filter(|a| !a.is_hide_set()).collect();
    if !positionals.is_empty() {
        let rows: Vec<Row> = positionals
            .iter()
            .map(|a| arg_row(a, value_name(a)))
            .collect();
        panel("Arguments", &rows, width);
    }
    let options: Vec<_> = cmd
        .get_arguments()
        .filter(|a| !a.is_positional() && !a.is_hide_set())
        .collect();
    if !options.is_empty() {
        let rows: Vec<Row> = options
            .iter()
            .map(|a| {
                let mut name = a.get_long().map(|l| format!("--{l}")).unwrap_or_default();
                if let Some(s) = a.get_short() {
                    name = if name.is_empty() {
                        format!("-{s}")
                    } else {
                        format!("{name}, -{s}")
                    };
                }
                arg_row(a, name)
            })
            .collect();
        panel("Options", &rows, width);
    }
    let subs: Vec<Row> = cmd
        .get_subcommands()
        .filter(|s| !s.is_hide_set() && s.get_name() != "help")
        .map(|s| Row {
            name: s.get_name().to_string(),
            kind: String::new(),
            help: s
                .get_about()
                .map(|a| sentence(&a.to_string()))
                .unwrap_or_default(),
            notes: String::new(),
        })
        .collect();
    if !subs.is_empty() {
        panel("Commands", &subs, width);
    }
    if path.is_empty() && !examples.is_empty() {
        let rows: Vec<Row> = examples
            .iter()
            .map(|(cmdline, what)| Row {
                name: format!("{bin} {cmdline}"),
                kind: String::new(),
                help: sentence(what),
                notes: String::new(),
            })
            .collect();
        panel("Examples", &rows, width);
    }
}

struct Row {
    name: String,
    /// `<str>`, `<int>`… (vide pour une commande)
    kind: String,
    help: String,
    /// `[env var: …]`, `[default: …]`, choix possibles
    notes: String,
}

fn arg_row(a: &Arg, name: String) -> Row {
    let mut help = a.get_help().map(|h| h.to_string()).unwrap_or_default();
    let mut notes = Vec::new();
    // « (default: 600) » en fin de description : la valeur par défaut du
    // script, affichée comme celles de clap.
    if let Some(start) = help.rfind(" (default: ")
        && help.ends_with(')')
    {
        notes.push(format!("[default: {}]", &help[start + 11..help.len() - 1]));
        help.truncate(start);
    }
    let mut help = sentence(&help);
    match a.get_id().as_str() {
        "help" => help = "Show this message and exit.".into(),
        "version" => help = "Show the version and exit.".into(),
        _ => {}
    }
    let choices: Vec<String> = a
        .get_possible_values()
        .iter()
        .filter(|p| !p.is_hide_set())
        .map(|p| p.get_name().to_string())
        .collect();
    if !choices.is_empty() && takes_value(a) {
        notes.push(format!("[{}]", choices.join("|")));
    }
    if let Some(env) = a.get_env() {
        notes.push(format!("[env var: {}]", env.to_string_lossy()));
    }
    let defaults: Vec<String> = a
        .get_default_values()
        .iter()
        .map(|v| v.to_string_lossy().into_owned())
        .collect();
    if !defaults.is_empty() && takes_value(a) {
        notes.push(format!("[default: {}]", defaults.join(", ")));
    }
    Row {
        name,
        kind: kind(a),
        help,
        notes: notes.join(" "),
    }
}

fn takes_value(a: &Arg) -> bool {
    matches!(a.get_action(), ArgAction::Set | ArgAction::Append)
}

/// Le type d'une option, comme Typer : <str>, <int>, <path>, <choice>, <bool>.
fn kind(a: &Arg) -> String {
    if !takes_value(a) {
        return "bool".into();
    }
    if !a.get_possible_values().is_empty() {
        return "choice".into();
    }
    let t = a.get_value_parser().type_id();
    let name = if t == TypeId::of::<u16>() || t == TypeId::of::<u32>() || t == TypeId::of::<u64>() {
        "int"
    } else if t == TypeId::of::<PathBuf>() {
        "path"
    } else {
        "str"
    };
    name.into()
}

fn value_name(a: &Arg) -> String {
    a.get_value_names()
        .and_then(|v| v.first().map(|s| s.to_string()))
        .unwrap_or_else(|| a.get_id().as_str().to_uppercase())
}

/// Une phrase : majuscule déjà là, point final ajouté s'il manque.
fn sentence(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || s.ends_with(['.', '!', '?', '…']) {
        s.to_string()
    } else {
        format!("{s}.")
    }
}

fn terminal_width() -> usize {
    terminal_size::terminal_size()
        .map(|(w, _)| w.0 as usize)
        .or_else(|| std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()))
        .unwrap_or(100)
        .clamp(60, 140)
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

/// Un bloc à bords arrondis, titre dans la bordure du haut.
fn panel(title: &str, rows: &[Row], width: usize) {
    let inner = width - 4; // « │ » … « │ »
    let name_w = rows.iter().map(|r| chars(&r.name)).max().unwrap_or(0);
    let kind_w = rows
        .iter()
        .map(|r| {
            if r.kind.is_empty() {
                0
            } else {
                chars(&r.kind) + 2
            }
        })
        .max()
        .unwrap_or(0);
    let left = name_w + 2 + if kind_w > 0 { kind_w + 1 } else { 0 };
    let text_w = inner.saturating_sub(left).max(20);

    anstream::println!(
        "{DIM}╭─ {title} {}╮{DIM:#}",
        "─".repeat(width.saturating_sub(chars(title) + 5))
    );
    for r in rows {
        // Description puis notes, coupées au mot près sur la largeur restante.
        let mut words: Vec<(String, bool)> = r
            .help
            .split_whitespace()
            .map(|w| (w.to_string(), false))
            .collect();
        words.extend(r.notes.split_whitespace().map(|w| (w.to_string(), true)));
        let mut lines: Vec<Vec<(String, bool)>> = vec![Vec::new()];
        let mut used = 0;
        for (w, note) in words {
            let len = chars(&w);
            if used > 0 && used + 1 + len > text_w {
                lines.push(Vec::new());
                used = 0;
            }
            used += if used > 0 { 1 } else { 0 } + len;
            lines.last_mut().unwrap().push((w, note));
        }
        for (i, line) in lines.iter().enumerate() {
            let mut out = String::new();
            let mut len = 0;
            if i == 0 {
                out += &format!("{ACCENT}{}{ACCENT:#}", r.name);
                out += &" ".repeat(name_w - chars(&r.name) + 2);
                if kind_w > 0 {
                    if r.kind.is_empty() {
                        out += &" ".repeat(kind_w + 1);
                    } else {
                        out += &format!("{DIM}<{DIM:#}{TYPE}{}{TYPE:#}{DIM}>{DIM:#}", r.kind);
                        out += &" ".repeat(kind_w - chars(&r.kind) - 2 + 1);
                    }
                }
            } else {
                out += &" ".repeat(left);
            }
            len += left;
            for (j, (w, note)) in line.iter().enumerate() {
                if j > 0 {
                    out.push(' ');
                    len += 1;
                }
                if *note {
                    out += &format!("{NOTE}{w}{NOTE:#}");
                } else {
                    out += w;
                }
                len += chars(w);
            }
            let pad = inner.saturating_sub(len);
            anstream::println!("{DIM}│{DIM:#} {out}{} {DIM}│{DIM:#}", " ".repeat(pad));
        }
    }
    anstream::println!("{DIM}╰{}╯{DIM:#}", "─".repeat(width - 2));
}
