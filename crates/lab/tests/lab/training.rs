//! Le détecteur : un faux entraînement, qui se compile, progresse, échoue, ou n'en finit pas.

use std::sync::atomic::{AtomicBool, Ordering};

use aimlabs_detector::Model;
use aimlabs_lab::api::{DetectorOverview, LogSource, ModelInfo, TrainingRequest, TrainingState, TrainingStatus};
use aimlabs_lab::{LabOptions, Trainer};

use crate::client::{Page, read};
use crate::world::{World, eventually, options};

const ROW: &str = concat!(
    r#"{"fromMetres":5,"toMetres":10,"found":0.9,"headError":1.5,"headRecall":0.8,"#,
    r#""headFalse":0.1,"bodyRecall":0.9,"bodyFalse":0.05}"#
);

/// Un labo dont l'entraînement est ce script. Un vrai modèle attend à côté de lui.
fn world(trainer: &str) -> World {
    World::with(|scratch| {
        std::fs::write(scratch.join("train.sh"), trainer).unwrap();
        Model::builtin("petit").unwrap().save(scratch.join("appris")).unwrap();
    })
}

fn request(name: &str) -> TrainingRequest {
    TrainingRequest { name: name.into(), steps: 300, from: None }
}

fn state(page: &Page) -> Option<&TrainingState> {
    page.detector.training.as_ref().map(|training| &training.state)
}

/// Pourquoi l'entraînement a échoué, s'il l'a fait.
fn failure(page: &Page) -> Option<&str> {
    match state(page) {
        Some(TrainingState::Failed { why }) => Some(why),
        _ => None,
    }
}

#[test]
fn a_training_is_followed_until_its_model_appears() {
    // Il attend un feu vert avant de finir, le temps qu'on lise son progrès.
    let world = world(&format!(
        r#"echo "$@" > "$(dirname "$0")/arguments"
           echo "Je charge les personnages" >&2
           for step in 100 200 300; do echo "{{\"kind\":\"step\",\"step\":$step,\"loss\":0.5,\"stepsPerSecond\":20}}"; done
           echo '{{"kind":"evaluation","rows":[{ROW}]}}'
           while [ ! -e "$(dirname "$0")/go" ]; do sleep 0.05; done
           appris="$(dirname "$0")/appris"
           while [ "$1" != --models ]; do shift; done
           echo élan > "$2/tete-v2.apprentissage"; cp "$appris" "$2/tete-v2.safetensors""#
    ));
    let mut page = world.client.page();
    let ask = TrainingRequest { from: Some("livre-avec-le-jeu".into()), ..request("tete-v2") };
    world.client.send("POST", "/api/detector/training", &ask).done();
    let evaluated = |training: &TrainingStatus| !training.evaluation.is_empty();
    page.until("le modèle est évalué", |page| page.detector.training.as_ref().is_some_and(evaluated));
    let TrainingStatus { request, state, step, steps_per_second, loss, evaluation } =
        page.detector.training.clone().unwrap();
    assert_eq!((request, state, step, steps_per_second), (ask.clone(), TrainingState::Running, 300, 20.0));
    assert_eq!((loss, evaluation[0].found), (vec![[100.0, 0.5], [200.0, 0.5], [300.0, 0.5]], 0.9));
    let arguments = std::fs::read_to_string(world.scratch.path().join("arguments")).unwrap();
    let models = world.data("models").display().to_string();
    assert_eq!(arguments.trim(), format!("--name tete-v2 --steps 300 --from livre-avec-le-jeu --models {models}"));
    // Un seul à la fois.
    assert!(world.client.send("POST", "/api/detector/training", &ask).refusal(409).contains("déjà en cours"));

    std::fs::write(world.scratch.path().join("go"), "").unwrap();
    page.until("le modèle apparaît", |page| page.detector.models.len() == 2);
    page.until("son journal le dit", |page| read(&page.training).contains("« tete-v2 » est prêt"));
    // Son journal, que lit aussi une page ouverte plus tard, ne répète pas ses progrès et ne va pas dans celui des bots.
    let late = world.client.page();
    assert_eq!(late.training, page.training);
    assert!(late.training.iter().any(|line| line.from == LogSource::Error && line.text == "Je charge les personnages"));
    assert!(!read(&late.training).contains("stepsPerSecond") && late.journal.is_empty());
    let done = page.detector;
    assert_eq!(done.training, None);
    // Ce que dit sa carte.
    let expected = ModelInfo::new("tete-v2", false, Model::builtin("petit").unwrap().card());
    assert!(expected.steps > 0 && expected.evaluation.len() == 5);
    assert_eq!(done.models[1], expected);
    assert_eq!(world.client.get("/api/detector").json::<DetectorOverview>(), done);

    // Le modèle s'en va avec tout ce qui est à lui ; le reste reste.
    std::fs::write(world.data("models/tete-v20.apprentissage"), "un autre").unwrap();
    world.client.delete("/api/detector/models/tete-v2").done();
    let left: Vec<_> =
        std::fs::read_dir(world.data("models")).unwrap().flatten().map(|file| file.file_name()).collect();
    assert_eq!(left, ["tete-v20.apprentissage"]);
    world.client.delete("/api/detector/models/tete-v2").refusal(404);
    world.client.delete("/api/detector/models/livre-avec-le-jeu").refusal(409);
}

/// Un vrai cargo et un vrai programme : `--quiet` ne doit pas rendre muettes les minutes qu'il faut pour le compiler.
#[test]
fn a_training_compiles_first_and_it_shows() {
    let scratch = std::sync::Arc::new(tempfile::tempdir().unwrap());
    let program = scratch.path().join("entraineur");
    std::fs::create_dir_all(program.join("src")).unwrap();
    std::fs::write(program.join("Cargo.toml"), "[package]\nname = 'entraineur'\nedition = '2024'\n[workspace]\n")
        .unwrap();
    let code = |body: &str| std::fs::write(program.join("src/main.rs"), format!("fn main() {{ {body} }}")).unwrap();
    code(
        r#"println!("{{\"kind\":\"step\",\"step\":7,\"loss\":1,\"stepsPerSecond\":2}}"); loop { std::thread::park() }"#,
    );
    let manifest = program.join("Cargo.toml");
    let command = ["cargo", "run", "--quiet", "--manifest-path", manifest.to_str().unwrap(), "--"];
    let trainer = Trainer { command: command.map(Into::into).into(), obstacle: || None };
    let world = World::opened(scratch.clone(), LabOptions { trainer, ..options(scratch.path()) });
    let mut page = world.client.page();

    world.client.send("POST", "/api/detector/training", &request("essai")).done();
    page.until("il se compile", |page| state(page) == Some(&TrainingState::Building));
    page.until("ce que dit cargo", |page| read(&page.training).contains("Compiling entraineur"));
    page.until("il apprend", |page| page.detector.training.as_ref().is_some_and(|training| training.step == 7));
    assert_eq!(state(&page), Some(&TrainingState::Running));
    world.client.delete("/api/detector/training").done();
    page.until("il est arrêté", |page| page.detector.training.is_none());

    code("ceci n'est pas du Rust");
    world.client.send("POST", "/api/detector/training", &request("essai")).done();
    page.until("il ne se compile pas", |page| failure(page).is_some());
    let why = failure(&page).unwrap();
    assert!(why.contains("ne se compile pas") && why.contains("journal"), "{why}");
    page.until("pourquoi", |page| read(&page.training).contains("could not compile"));
}

#[test]
fn a_machine_that_cannot_train_says_so_beforehand() {
    // Une carte graphique se prête à une machine virtuelle, puis revient.
    static TAKEN: AtomicBool = AtomicBool::new(true);
    let obstacle = || TAKEN.load(Ordering::Relaxed).then(|| "Il faut une carte NVIDIA.".to_owned());
    let scratch = std::sync::Arc::new(tempfile::tempdir().unwrap());
    std::fs::write(scratch.path().join("train.sh"), "exec sleep 100").unwrap();
    let usual = options(scratch.path());
    let trainer = Trainer { obstacle, ..usual.trainer };
    let world = World::opened(scratch, LabOptions { trainer, ..usual });
    let mut page = world.client.page();
    assert_eq!(page.detector.obstacle.as_deref(), Some("Il faut une carte NVIDIA."));
    let ask = || world.client.send("POST", "/api/detector/training", &request("essai"));
    assert_eq!(ask().refusal(409), "Il faut une carte NVIDIA.");
    TAKEN.store(false, Ordering::Relaxed);
    page.until("la carte est revenue", |page| page.detector.obstacle.is_none());
    ask().done();
}

#[test]
fn a_failure_says_what_the_training_said() {
    let world = world("echo 'Error: pas de carte graphique' >&2; exit 1");
    let mut page = world.client.page();
    world.client.send("POST", "/api/detector/training", &request("essai")).done();
    page.until("l'échec se voit", |page| failure(page).is_some());
    let why = failure(&page).unwrap();
    assert!(why.contains("code 1") && why.contains("pas de carte graphique"), "{why}");
    // L'effacer, ou relancer.
    world.client.delete("/api/detector/training").done();
    assert_eq!(world.client.get("/api/detector").json::<DetectorOverview>().training, None);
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

/// Un modèle d'avant un changement du réseau ne servirait à aucun bot : il n'est pas proposé, et le journal dit pourquoi.
#[test]
fn a_model_this_version_cannot_read_is_not_offered() {
    let world = world("exit 0");
    let models = world.data("models");
    std::fs::copy(world.scratch.path().join("appris"), models.join("aujourdhui.safetensors")).unwrap();
    let bytes = std::fs::read(world.scratch.path().join("appris")).unwrap();
    // Son empreinte est écrite en clair dans sa carte : une autre, de la même longueur, laisse le fichier entier.
    let mark = br#"\"network\":\""#;
    let place = bytes.windows(mark.len()).position(|window| window == mark).unwrap() + mark.len();
    let mut other = bytes.clone();
    other[place..place + 16].copy_from_slice(b"0123456789abcdef");
    std::fs::write(models.join("hier.safetensors"), other).unwrap();

    let overview = world.client.get("/api/detector").json::<DetectorOverview>();
    assert_eq!(overview.models[1..].iter().map(|model| &*model.id).collect::<Vec<_>>(), ["aujourdhui"]);
    let mut page = world.client.page();
    page.until("pourquoi", |page| read(&page.training).contains("« hier » vient d'une autre version du réseau"));
    // On peut l'entraîner à nouveau sous le même nom.
    world.client.send("POST", "/api/detector/training", &request("hier")).done();
}
