//! Un tout petit entraînement, de bout en bout : le studio, le réseau, les fichiers.

use std::ops::ControlFlow;
use std::path::Path;

use aimlabs_detector::{Card, Model};
use aimlabs_lab::TrainingProgress;
use aimlabs_training::{Options, train};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka");

fn names(folder: &Path) -> Vec<String> {
    let entries = folder.read_dir().expect("le dossier des modèles").flatten();
    let mut names: Vec<String> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

#[test]
#[ignore = "carte graphique"]
fn a_training_can_be_stopped_resumed_and_continued() {
    let folder = tempfile::tempdir().unwrap();
    let options = Options { steps: 60, ..Options::new("minuscule", folder.path(), ASSETS) };

    // Arrêté au premier progrès : rien que le labo puisse prendre pour un modèle.
    let stopped = train(&options, |_| ControlFlow::Break(())).unwrap();
    assert_eq!(stopped, None);
    assert_eq!(names(folder.path()), ["minuscule.apprentissage"]);

    let mut seen = Vec::new();
    let finished = train(&options, |progress| {
        seen.push(progress);
        ControlFlow::Continue(())
    });
    let finished = finished.unwrap().expect("il est allé au bout");
    let steps: Vec<u32> = seen
        .iter()
        .filter_map(|progress| match progress {
            TrainingProgress::Step { step, loss, .. } if loss.is_finite() => Some(*step),
            _ => None,
        })
        .collect();
    assert!(steps[0] > 1 && steps.is_sorted() && steps.last() == Some(&60), "{steps:?}");
    assert!(matches!(seen.last(), Some(TrainingProgress::Evaluation { rows }) if rows.len() == 5));
    assert_eq!(names(folder.path()), ["minuscule.safetensors"]);
    assert_eq!(Card::read(folder.path().join("minuscule.safetensors")).unwrap(), finished);
    assert_eq!((Model::find("minuscule", folder.path()).unwrap().card(), finished.steps), (&finished, 60));
    assert_eq!(finished.evaluation.len(), 5, "sa carte dit son dernier examen");

    // On peut repartir de lui. Une sauvegarde abîmée ne se reprend pas, et l'arrêter pendant son dernier lot n'arrête plus rien.
    let options = Options { from: Some("minuscule".into()), steps: 20, ..Options::new("suite", folder.path(), ASSETS) };
    std::fs::write(folder.path().join("suite.apprentissage"), "abîmé").unwrap();
    let finished = train(&options, |progress| match progress {
        TrainingProgress::Step { step: 20, .. } => ControlFlow::Break(()),
        _ => ControlFlow::Continue(()),
    });
    let finished = finished.unwrap().expect("il est allé au bout");
    assert_eq!((finished.steps, finished.evaluation.len()), (80, 5));
    assert_eq!(names(folder.path()), ["minuscule.safetensors", "suite.safetensors"]);
}
