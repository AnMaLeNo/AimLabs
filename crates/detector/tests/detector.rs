//! Le détecteur tel qu'un programme de visée s'en sert, sur le processeur.

#[path = "support/pictures.rs"]
mod pictures;

use aimlabs_detector::{Detector, Engine, Error, Model};
use pictures::picture;

fn open() -> Detector {
    Detector::open(Model::builtin("petit").expect("un modèle livré"), Engine::Cpu).expect("le processeur suffit")
}

#[test]
fn it_finds_heads_near_and_far() {
    let mut detector = open();
    for (name, [x, y], within) in [("pres", [0.0, 0.0], 3.0), ("loin", [0.0, 0.0], 1.0)] {
        let seen = detector.look(&picture(name, 384), 384).unwrap();
        let [person] = seen.people else { panic!("{name} : {:?}", seen.people) };
        let head = person.head.expect("sa tête se voit");
        assert!((head.x - x).hypot(head.y - y) < within, "{name} : {head:?}");
        assert!(person.body.contains(head.x, head.y));
    }
}

#[test]
fn an_image_of_the_wrong_shape_is_refused() {
    let mut detector = open();
    let rgb = picture("pres", 256);
    assert!(matches!(detector.look(&rgb, 384), Err(Error::Pixels { side: 384, expected: 442_368, found: 196_608 })));
    assert!(matches!(detector.look(&rgb, 250), Err(Error::Side(250))));
    assert!(matches!(detector.look(&[], 0), Err(Error::Side(0))));
}

#[test]
fn an_engine_that_cannot_run_here_is_an_error_and_not_a_slower_one() {
    let absent = if cfg!(target_os = "macos") { Engine::Cuda } else { Engine::NeuralEngine };
    let Err(error) = Detector::open(Model::builtin("petit").unwrap(), absent) else { panic!("il ne peut pas marcher") };
    assert!(error.to_string().contains(&absent.to_string()), "{error}");
}

#[test]
fn an_engine_is_chosen_by_its_name() {
    for engine in [Engine::Auto, Engine::NeuralEngine, Engine::Cuda, Engine::Cpu] {
        assert_eq!(engine.to_string().parse(), Ok(engine));
    }
    assert!("tensorrt".parse::<Engine>().unwrap_err().contains("neural-engine"));
}
