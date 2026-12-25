//! L'apprentissage, en tout petit et sur le processeur.

mod support;

use aimlabs_detector::train::{Recipe, Sample, Trainer};
use aimlabs_detector::{Engine, Size};
use support::someone;

fn recipe(steps: u32) -> Recipe {
    Recipe { side: 64, batch: 4, steps, ..Recipe::new("minuscule", Size::Small) }
}

fn lesson(recipe: &Recipe, step: u32) -> Vec<Sample> {
    (0..recipe.batch as u32).map(|index| someone(72, step * recipe.batch as u32 + index)).collect()
}

fn learn(trainer: &mut Trainer, steps: u32) {
    for _ in 0..steps {
        let step = trainer.next_step().expect("la recette n'est pas finie");
        let batch = trainer.recipe().prepare(step, &lesson(trainer.recipe(), step));
        trainer.learn(batch);
    }
}

#[test]
fn a_few_lessons_are_enough_to_find_a_simple_shape() {
    let mut trainer = Trainer::new(recipe(150), None, Engine::Cpu).unwrap();
    learn(&mut trainer, 10);
    let before = trainer.loss();
    learn(&mut trainer, 130);
    trainer.loss();
    learn(&mut trainer, 10);
    let after = trainer.loss();
    println!("écart : {before} puis {after}");
    let test: Vec<Sample> = (0..40).map(|index| someone(64, 100_000 + index)).collect();
    let row = trainer.evaluate(&test)[0];
    println!("{row:?}");
    assert!(after < before / 3.0, "{before} puis {after}");
}

#[test]
fn an_interrupted_training_resumes_exactly_where_it_was() {
    let folder = tempfile::tempdir().unwrap();
    let [whole, halfway, resumed] = ["whole", "halfway", "resumed"].map(|name| folder.path().join(name));

    let mut trainer = Trainer::new(recipe(12), None, Engine::Cpu).unwrap();
    learn(&mut trainer, 9);
    trainer.save(&halfway).unwrap();
    learn(&mut trainer, 3);
    trainer.save(&whole).unwrap();
    assert_eq!(trainer.next_step(), None);

    let mut trainer = Trainer::resume(&halfway, Engine::Cpu).unwrap();
    assert_eq!(trainer.next_step(), Some(9));
    learn(&mut trainer, 3);
    trainer.save(&resumed).unwrap();
    assert!(std::fs::read(whole).unwrap() == std::fs::read(resumed).unwrap(), "les deux apprentissages diffèrent");
}
