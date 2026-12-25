//! Le détecteur : un faux entraînement, qui progresse, échoue, ou n'en finit pas.

use aimlabs_lab::api::{DetectorOverview, TrainingRequest, TrainingStatus};

use crate::world::{World, eventually};

const HEADER: &str = r#"{\"createdAt\":1798000000,\"parameters\":1.5,\"steps\":300,\"evaluation\":[]}"#;
const ROW: &str = concat!(
    r#"{"fromMetres":5,"toMetres":10,"found":0.9,"headError":1.5,"headRecall":0.8,"#,
    r#""headFalse":0.1,"bodyRecall":0.9,"bodyFalse":0.05}"#
);

fn world(trainer: &str) -> World {
    World::with(|scratch| std::fs::write(scratch.join("train.sh"), trainer).unwrap())
}

fn request(name: &str) -> TrainingRequest {
    TrainingRequest { name: name.into(), steps: 300, from: None }
}

#[test]
fn a_training_is_followed_until_its_model_appears() {
    // Il attend un feu vert avant de finir, le temps qu'on lise son progrès.
    let world = world(&format!(
        r#"echo "$@" > "$(dirname "$0")/arguments"
           for step in 100 200 300; do echo "{{\"kind\":\"step\",\"step\":$step,\"loss\":0.5,\"stepsPerSecond\":20}}"; done
           echo '{{"kind":"evaluation","rows":[{ROW}]}}'
           while [ ! -e "$(dirname "$0")/go" ]; do sleep 0.05; done
           while [ "$1" != --models ]; do shift; done
           echo poids > "$2/tete-v2.bin"; echo élan > "$2/tete-v2.optimizer.bin"; echo "{HEADER}" > "$2/tete-v2.json""#
    ));
    let mut page = world.client.page();
    let ask = TrainingRequest { from: Some("livre-avec-le-jeu".into()), ..request("tete-v2") };
    world.client.send("POST", "/api/detector/training", &ask).done();
    let evaluated = |training: &TrainingStatus| !training.evaluation.is_empty();
    page.until("le modèle est évalué", |page| page.detector.training.as_ref().is_some_and(evaluated));
    let TrainingStatus { request, step, steps_per_second, loss, evaluation, failure } =
        page.detector.training.clone().unwrap();
    assert_eq!((request, step, steps_per_second, failure), (ask.clone(), 300, 20.0, None));
    assert_eq!((loss, evaluation[0].found), (vec![[100.0, 0.5], [200.0, 0.5], [300.0, 0.5]], 0.9));
    let arguments = std::fs::read_to_string(world.scratch.path().join("arguments")).unwrap();
    let models = world.data("models").display().to_string();
    assert_eq!(arguments.trim(), format!("--name tete-v2 --steps 300 --from livre-avec-le-jeu --models {models}"));
    // Un seul à la fois.
    assert!(world.client.send("POST", "/api/detector/training", &ask).refusal(409).contains("déjà en cours"));

    std::fs::write(world.scratch.path().join("go"), "").unwrap();
    page.until("le modèle apparaît", |page| page.detector.models.len() == 2);
    let done = page.detector;
    assert_eq!(done.training, None);
    let model = &done.models[1];
    assert_eq!(
        (model.id.as_str(), model.builtin, model.steps, model.created_at),
        ("tete-v2", false, 300, 1_798_000_000)
    );
    assert_eq!(world.client.get("/api/detector").json::<DetectorOverview>(), done);

    // Le modèle s'en va avec tout ce qui est à lui ; le reste reste.
    std::fs::write(world.data("models/tete-v20.bin"), "un autre").unwrap();
    world.client.delete("/api/detector/models/tete-v2").done();
    let left: Vec<_> =
        std::fs::read_dir(world.data("models")).unwrap().flatten().map(|file| file.file_name()).collect();
    assert_eq!(left, ["tete-v20.bin"]);
    world.client.delete("/api/detector/models/tete-v2").refusal(404);
    world.client.delete("/api/detector/models/livre-avec-le-jeu").refusal(409);
}

#[test]
fn a_failure_says_what_the_training_said() {
    let world = world("echo 'Error: pas de carte graphique' >&2; exit 1");
    world.client.send("POST", "/api/detector/training", &request("essai")).done();
    let training = || world.client.get("/api/detector").json::<DetectorOverview>().training;
    eventually("l'échec se voit", || training().is_some_and(|status| status.failure.is_some()));
    let failure = training().unwrap().failure.unwrap();
    assert!(failure.contains("code 1") && failure.contains("pas de carte graphique"), "{failure}");
    // L'effacer, ou relancer.
    world.client.delete("/api/detector/training").done();
    assert_eq!(training(), None);
    world.client.send("POST", "/api/detector/training", &request("essai")).done();
}

#[test]
fn a_training_can_be_stopped_and_dies_with_the_lab() {
    let world = world(
        r#"echo $$ > "$(dirname "$0")/pid.new"; mv "$(dirname "$0")/pid.new" "$(dirname "$0")/pid"; exec sleep 100"#,
    );
    let pid = world.scratch.path().join("pid");
    let started = || {
        let _ = std::fs::remove_file(&pid);
        world.client.send("POST", "/api/detector/training", &request("essai")).done();
        eventually("l'entraînement tourne", || pid.exists());
        let pid = std::fs::read_to_string(&pid).unwrap().trim().parse().unwrap();
        rustix::process::Pid::from_raw(pid).unwrap()
    };
    let alive = |pid| rustix::process::test_kill_process(pid).is_ok();
    let first = started();
    world.client.delete("/api/detector/training").done();
    assert!(!alive(first));
    assert_eq!(world.client.get("/api/detector").json::<DetectorOverview>().training, None);
    let second = started();
    let scratch = world.scratch.clone();
    drop(world);
    assert!(!alive(second));
    drop(scratch);
}

#[test]
fn a_training_that_makes_no_sense_is_refused() {
    let world = world("exit 0");
    let ask = |request: TrainingRequest| world.client.send("POST", "/api/detector/training", &request);
    for name in ["", "../evasion", "tête", "un nom", "--steps", "a.b"] {
        ask(request(name)).refusal(422);
    }
    ask(TrainingRequest { steps: 0, ..request("essai") }).refusal(422);
    ask(TrainingRequest { from: Some("inconnu".into()), ..request("essai") }).refusal(404);
    ask(request("Livre-Avec-Le-Jeu")).refusal(409);
}
