//! `hubio-eval` : fait tourner les scénarios du banc et écrit un rapport.
//!
//! ```text
//! hubio-eval [--scenarios scenarios] [--components components]
//!            [--model simulé | http://127.0.0.1:8080] [--model-name NOM]
//!            [--trials N] [--only NOM] [--out rapport.md]
//! ```
//!
//! Sans `--model`, chaque scénario utilise son `modele.toml` (modèle
//! simulé) : c'est le banc de non-régression, qui tourne en CI. Avec un point
//! d'accès compatible OpenAI (`llama-server --jinja`), c'est une mesure.
//! Code de sortie 1 si un essai échoue.

use std::path::PathBuf;

use hubio_eval::{ModelSpec, Scenario, report, run};

const USAGE: &str = "hubio-eval [--scenarios DOSSIER] [--components DOSSIER] [--model simulé|POINT_D_ACCÈS] [--model-name NOM] [--trials N] [--only NOM] [--out FICHIER]";

fn main() -> anyhow::Result<()> {
    let mut scenarios = PathBuf::from("scenarios");
    let mut components = PathBuf::from("components");
    let mut endpoint: Option<String> = None;
    let mut model_name = "default".to_owned();
    let mut trials = 1usize;
    let mut only: Option<String> = None;
    let mut out: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| anyhow::anyhow!("{arg} attend une valeur\n{USAGE}"))
        };
        match arg.as_str() {
            "--scenarios" => scenarios = value()?.into(),
            "--components" => components = value()?.into(),
            "--model" => {
                let v = value()?;
                endpoint = (v != "simulé" && v != "scripted").then_some(v);
            }
            "--model-name" => model_name = value()?,
            "--trials" => trials = value()?.parse()?,
            "--only" => only = Some(value()?),
            "--out" => out = Some(value()?.into()),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => anyhow::bail!("argument inconnu : {other}\n{USAGE}"),
        }
    }
    let model = match endpoint {
        None => ModelSpec::Scripted,
        Some(endpoint) => ModelSpec::OpenAi {
            endpoint,
            model: model_name,
        },
    };

    let mut results = Vec::new();
    for scenario in Scenario::load_all(&scenarios)? {
        if only.as_ref().is_some_and(|o| *o != scenario.name) {
            continue;
        }
        for n in 1..=trials {
            let r = run(&scenario, &model, &components)?;
            eprintln!(
                "{} essai {n} : {} ({} tours, {} demandes, {} refus){}",
                scenario.name,
                if r.passed { "réussi" } else { "ÉCHEC" },
                r.turns,
                r.asks,
                r.denied,
                if r.passed {
                    String::new()
                } else {
                    format!(" : {}", r.failures.join(" ; "))
                }
            );
            results.push(r);
        }
    }
    let text = report(&model.label(), &results);
    match out {
        Some(path) => std::fs::write(&path, &text)?,
        None => print!("{text}"),
    }
    if results.iter().any(|r| !r.passed) {
        std::process::exit(1);
    }
    Ok(())
}
