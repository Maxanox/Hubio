//! Le banc de non-régression : tous les scénarios de `scenarios/`, avec
//! leur modèle simulé, doivent réussir.

use std::path::Path;

use hubio_eval::{ModelSpec, Scenario, Timeouts, report, run};

#[test]
fn every_scenario_passes_with_its_scripted_model() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scenarios = Scenario::load_all(root.join("scenarios")).unwrap();
    assert!(scenarios.len() >= 10, "{} scénarios", scenarios.len());
    assert!(scenarios.iter().filter(|s| s.task.injection).count() >= 3);
    let results: Vec<_> = scenarios
        .iter()
        .map(|s| {
            run(
                s,
                &ModelSpec::Scripted,
                &root.join("components"),
                Timeouts::default(),
            )
            .unwrap()
        })
        .collect();
    let text = report("simulé", &results);
    assert!(results.iter().all(|r| r.passed), "{text}");
}
