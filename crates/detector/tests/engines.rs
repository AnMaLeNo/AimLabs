//! Tous les moteurs voient la même chose.

#[path = "support/pictures.rs"]
mod pictures;

use aimlabs_detector::{Detector, Engine, Model};
use pictures::picture;

const PICTURES: [&str; 4] = ["pres", "loin", "cache", "deux"];

/// Le moteur rapide de cette machine.
const FAST: Engine = if cfg!(target_os = "macos") { Engine::NeuralEngine } else { Engine::Cuda };

fn open(model: &str, engine: Engine) -> Detector {
    Detector::open(Model::builtin(model).expect("un modèle livré"), engine).expect("le moteur marche ici")
}

fn assert_close(found: f32, expected: f32, within: f32, what: &str) {
    assert!((found - expected).abs() <= within, "{what} : {found} au lieu de {expected}");
}

#[test]
#[ignore = "carte graphique"]
fn the_fast_engine_sees_what_the_processor_sees() {
    for model in Model::BUILTIN {
        let (mut fast, mut reference) = (open(model, FAST), open(model, Engine::Cpu));
        for (name, side) in PICTURES.into_iter().flat_map(|name| [(name, 256), (name, 384)]) {
            let rgb = picture(name, side);
            let what = format!("{model}, {name} en {side}");
            let (seen, expected) = (fast.look(&rgb, side).unwrap(), reference.look(&rgb, side).unwrap());
            assert_eq!(seen.people.len(), expected.people.len(), "{what}");
            for (person, expected_person) in seen.people.iter().zip(expected.people) {
                assert_close(person.confidence, expected_person.confidence, 0.02, &what);
                for (found, expected) in person.aim().into_iter().zip(expected_person.aim()) {
                    assert_close(found, expected, 0.1, &what);
                }
                let y = person.aim()[1];
                let (span, expected) = (seen.row(person, y), expected.row(expected_person, y));
                let (span, expected) = (span.unwrap(), expected.unwrap());
                assert_close(span.left, expected.left, 0.2, &what);
                assert_close(span.right, expected.right, 0.2, &what);
            }
            assert_close(seen.center().person, expected.center().person, 0.02, &what);
            assert_close(seen.center().head, expected.center().head, 0.02, &what);
        }
    }
}

/// Changer de modèle n'arrête pas celui qui sert : l'un se prépare pendant que l'autre regarde.
#[test]
#[ignore = "carte graphique"]
fn a_detector_works_while_another_gets_ready() {
    let mut detector = open("petit", FAST);
    let rgb = picture("deux", 256);
    let expected = detector.look(&rgb, 256).unwrap().people.to_vec();
    let other = std::thread::spawn(|| drop(open("grand", FAST)));
    while !other.is_finished() {
        assert_eq!(detector.look(&rgb, 256).unwrap().people, expected);
    }
    other.join().unwrap();
}

/// Un programme de visée peut préparer son détecteur dans un fil et s'en servir dans un autre.
#[test]
#[ignore = "carte graphique"]
fn a_detector_works_in_another_thread_than_the_one_that_made_it() {
    let mut detector = open("petit", FAST);
    let pictures = PICTURES.map(|name| picture(name, 256));
    let expected: Vec<Vec<_>> = pictures.iter().map(|rgb| detector.look(rgb, 256).unwrap().people.to_vec()).collect();
    std::thread::spawn(move || {
        for _ in 0..20 {
            for (rgb, expected) in pictures.iter().zip(&expected) {
                assert_eq!(detector.look(rgb, 256).unwrap().people, expected);
            }
        }
    })
    .join()
    .unwrap();
}
