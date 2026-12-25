//! Le détecteur tel qu'un programme de visée s'en sert, sur le processeur.

#[path = "support/pictures.rs"]
mod pictures;

use aimlabs_detector::{Detector, Engine, Error, Model, Person, Span};
use pictures::picture;

fn open() -> Detector {
    Detector::open(Model::builtin("petit").expect("un modèle livré"), Engine::Cpu).expect("le processeur suffit")
}

/// Où sont les têtes : ce que dit l'exemple `pictures` d'`aimlabs-training` quand il redessine ces images.
#[test]
fn it_finds_heads_near_and_far() {
    let mut detector = open();
    for (name, [x, y], within) in [("pres", [165.2, 83.4], 3.0), ("loin", [190.1, 182.3], 1.0)] {
        let seen = detector.look(&picture(name, 384), 384).unwrap();
        let [person] = seen.people else { panic!("{name} : {:?}", seen.people) };
        let head = person.head.expect("sa tête se voit");
        assert!((head.x - x).hypot(head.y - y) < within, "{name} : {head:?}");
        assert!(person.confidence > 0.9 && person.body.contains(head.x, head.y), "{name} : {person:?}");
    }
}

#[test]
fn a_hidden_head_is_aimed_at_on_the_body() {
    let mut detector = open();
    let seen = detector.look(&picture("cache", 384), 384).unwrap();
    let [person] = seen.people else { panic!("{:?}", seen.people) };
    assert_eq!(person.head, None);
    let [x, y] = person.aim();
    let Span { left, right } = seen.row(person, y).expect("le point visé est sur le corps");
    assert!((left..=right).contains(&x), "{x} hors de {left} à {right}");
}

#[test]
fn two_people_one_behind_the_other_are_told_apart() {
    let mut detector = open();
    let seen = detector.look(&picture("deux", 384), 384).unwrap();
    let mut heads: Vec<[f32; 2]> = seen.people.iter().map(Person::aim).collect();
    heads.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let [first, second] = heads[..] else { panic!("{:?}", seen.people) };
    for ([x, y], [true_x, true_y]) in [(first, [176.1, 134.8]), (second, [218.2, 137.3])] {
        assert!((x - true_x).hypot(y - true_y) < 2.0, "{heads:?}");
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
