//! L'entraînement du détecteur. Des scènes tirées au sort, que le studio dessine et que le réseau apprend aussitôt, sur la
//! même carte graphique : aucune image ne passe par le disque, aucune ne sert deux fois.
//!
//! ```no_run
//! use std::ops::ControlFlow;
//!
//! use aimlabs_training::{Options, train};
//!
//! let options = Options { steps: 5_000, ..Options::new("tete-lointaine", "modeles", "assets/ka") };
//! let model = train(&options, |progress| {
//!     println!("{progress:?}");
//!     ControlFlow::Continue(())
//! })?;
//! # Ok::<(), aimlabs_training::Error>(())
//! ```

mod scenes;
mod workshop;

use std::fs;
use std::io;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_detector::train::{Batch, Recipe, Sample, Trainer, Tutor};
use aimlabs_detector::{Card, Engine, Model, Size};
use aimlabs_lab::TrainingProgress;

pub use scenes::Place;
pub use workshop::Workshop;

/// Combien de lots de 64 images apprendre d'office.
pub const STEPS: u32 = Recipe::STEPS;
/// Le nombre de lignes de l'écran pour lequel la justesse d'un modèle est donnée.
pub const LINES: u32 = 1440;
/// Le pas d'apprentissage à son plus haut, en partant d'un modèle qui sait déjà : trois fois moins qu'en partant de zéro.
const GENTLE_RATE: f64 = 1e-3;
/// Lots préparés d'avance pendant que la carte apprend.
const AHEAD: usize = 4;
/// À quel rythme dire où on en est, et le garder sur le disque.
const PACE: Duration = Duration::from_secs(1);
const SAVE_EVERY: Duration = Duration::from_secs(60);
/// Le modèle passe l'examen tant de fois dans un entraînement, sur tant d'images à découvert et derrière un mur, pour chaque
/// distance.
const EXAMS: u32 = 10;
const IN_THE_OPEN: usize = 120;
const BEHIND_A_WALL: usize = 60;

/// Ce qu'on veut entraîner.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Le nom du modèle et de ses fichiers.
    pub name: String,
    /// Lots de 64 images à apprendre.
    pub steps: u32,
    /// Le modèle dont on part : livré avec le jeu, ou du dossier `models`. Rien : de zéro.
    pub from: Option<String>,
    /// La taille du réseau quand on part de zéro.
    pub size: Size,
    /// Où sont les modèles.
    pub models: PathBuf,
    /// Le dossier du catalogue des personnages et des armes.
    pub assets: PathBuf,
}

/// Pourquoi un entraînement n'a pas pu se faire. Chaque message se montre tel quel.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Assets(#[from] aimlabs_assets::Error),
    #[error(transparent)]
    Studio(#[from] aimlabs_scene::StudioError),
    #[error(transparent)]
    Detector(#[from] aimlabs_detector::Error),
    #[error("le nom d'un modèle n'a que des lettres sans accent, des chiffres, des tirets et des soulignés")]
    BadName,
    #[error("« {name} » est livré avec le jeu : donne un autre nom à celui-ci")]
    Builtin { name: String },
    #[error("un modèle s'appelle déjà « {name} » : supprime-le, ou donne un autre nom à celui-ci")]
    Taken { name: String },
    #[error(
        "l'apprentissage a déraillé au lot {step} : son écart n'est plus un nombre. Demande un autre nombre de lots, ou pars d'un autre modèle"
    )]
    Derailed { step: u32 },
}

impl Options {
    /// De zéro, le petit réseau, pendant [`STEPS`] lots.
    pub fn new(name: impl Into<String>, models: impl Into<PathBuf>, assets: impl Into<PathBuf>) -> Self {
        let (name, models, assets) = (name.into(), models.into(), assets.into());
        Self { name, steps: STEPS, from: None, size: Size::Small, models, assets }
    }
}

/// Entraîne un modèle et l'écrit dans le dossier des modèles.
///
/// `progress` est appelée environ une fois par seconde. Dès qu'elle répond [`ControlFlow::Break`], l'entraînement garde où il
/// en est et s'arrête, à moins qu'il n'ait tout appris ; tué, il perd au plus une minute. Le même, redemandé, reprend là. Ce
/// qui ne l'empêche pas de continuer se dit sur la sortie d'erreur.
///
/// Rend la carte du modèle, ou rien si on l'a arrêté avant la fin.
///
/// Il faut une carte NVIDIA. La toute première fois, Burn y cherche les calculs les plus rapides : quelques minutes passent
/// avant le premier progrès.
pub fn train(
    options: &Options,
    mut progress: impl FnMut(TrainingProgress) -> ControlFlow<()>,
) -> Result<Option<Card>, Error> {
    let files = Files::new(options)?;
    let mut trainer = files.begin(options)?;
    let mut workshop = Workshop::open(&options.assets, trainer.recipe().side)?;
    let mut exam = workshop.exam(Place::Range, LINES, IN_THE_OPEN)?;
    exam.extend(workshop.exam(Place::Arena, LINES, BEHIND_A_WALL)?);

    let (tutor, batch) = (trainer.tutor(), trainer.recipe().batch as u64);
    let steps = trainer.next_step().unwrap_or(options.steps)..options.steps;
    let (sender, lessons) = sync_channel(AHEAD);
    let end = thread::scope(|scope| {
        scope.spawn(move || {
            for step in steps {
                let lesson = lesson(&mut workshop, &tutor, batch, step);
                let last = lesson.is_err();
                if sender.send(lesson).is_err() || last {
                    break;
                }
            }
        });
        follow(&mut trainer, lessons, &exam, &files, &mut progress)
    })?;
    if end.is_break() {
        return Ok(None);
    }

    // Le dernier examen, celui que dira sa carte. Il a tout appris : c'est trop tard pour l'arrêter.
    let _ = progress(TrainingProgress::Evaluation { rows: trainer.evaluate(&exam).to_vec() });
    let model = trainer.model();
    model.save(&files.model)?;
    // Il ne sert plus ; s'il reste, il ne gêne personne.
    let _ = fs::remove_file(&files.unfinished);
    Ok(Some(model.card().clone()))
}

/// Dessine les images du lot numéro `step`, et prépare ce que le réseau devrait en dire.
fn lesson(workshop: &mut Workshop, tutor: &Tutor, batch: u64, step: u32) -> Result<Batch, Error> {
    let first = u64::from(step) * batch;
    Ok(tutor.prepare(step, &workshop.lessons(first..first + batch)?))
}

/// Apprend les lots qui arrivent, jusqu'au dernier ou jusqu'à ce que `progress` dise d'arrêter.
fn follow(
    trainer: &mut Trainer,
    lessons: Receiver<Result<Batch, Error>>,
    exam: &[Sample],
    files: &Files,
    progress: &mut impl FnMut(TrainingProgress) -> ControlFlow<()>,
) -> Result<ControlFlow<()>, Error> {
    let steps = trainer.recipe().steps;
    let (mut told, mut learned, mut saved) = (Instant::now(), 0, Instant::now());
    // Le fil qui dessine ne raccroche avant la fin que s'il a paniqué : la panique se propage quand on l'attend.
    while let Ok(lesson) = lessons.recv() {
        trainer.learn(lesson?);
        learned += 1;
        let step = trainer.next_step().unwrap_or(steps);
        let judged = step.is_multiple_of(steps.div_ceil(EXAMS));
        if told.elapsed() < PACE && !judged && step < steps {
            continue;
        }
        let loss = trainer.loss();
        if !loss.is_finite() {
            // Le reprendre un peu plus tôt le mènerait au même endroit.
            let _ = fs::remove_file(&files.unfinished);
            return Err(Error::Derailed { step });
        }
        let steps_per_second = learned as f32 / told.elapsed().as_secs_f32();
        let mut answer = progress(TrainingProgress::Step { step, loss, steps_per_second });
        if step == steps {
            break;
        }
        if judged && answer.is_continue() {
            answer = progress(TrainingProgress::Evaluation { rows: trainer.evaluate(exam).to_vec() });
        }
        if answer.is_break() {
            trainer.save(&files.unfinished)?;
            return Ok(answer);
        }
        if saved.elapsed() > SAVE_EVERY {
            if let Err(error) = trainer.save(&files.unfinished) {
                eprintln!("{error}. L'entraînement continue, mais ne pourrait pas être repris où il en est.");
            }
            saved = Instant::now();
        }
        (told, learned) = (Instant::now(), 0);
    }
    Ok(ControlFlow::Continue(()))
}

/// Les fichiers d'un modèle.
struct Files {
    model: PathBuf,
    /// Un entraînement qui n'est pas fini.
    unfinished: PathBuf,
}

impl Files {
    /// Refuse un nom qui ne peut pas être celui d'un nouveau modèle.
    fn new(options: &Options) -> Result<Self, Error> {
        let name = &options.name;
        let harmless = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
        // Un tiret au début passerait pour une option sur une ligne de commande.
        let named = name.starts_with(|first: char| first.is_ascii_alphanumeric()) && name.bytes().all(harmless);
        if !named || name.len() > 64 {
            return Err(Error::BadName);
        }
        if Model::BUILTIN.iter().any(|builtin| builtin.eq_ignore_ascii_case(name)) {
            return Err(Error::Builtin { name: name.clone() });
        }
        let file = |extension: &str| options.models.join(name).with_added_extension(extension);
        let files = Self { model: file(Model::EXTENSION), unfinished: file("apprentissage") };
        // Un modèle que cette version du programme ne sait plus lire ne sert à personne : il laisse la place.
        if Card::read(&files.model).is_ok_and(|card| card.is_readable()) {
            return Err(Error::Taken { name: name.clone() });
        }
        Ok(files)
    }

    /// Reprend le même entraînement s'il a été interrompu, ou en commence un.
    fn begin(&self, options: &Options) -> Result<Trainer, Error> {
        let from = options.from.as_deref().map(|name| Model::find(name, &options.models)).transpose()?;
        let size = from.as_ref().map_or(options.size, |model| model.card().size);
        let mut recipe = Recipe { steps: options.steps, ..Recipe::new(size) };
        if from.is_some() {
            recipe.rate = GENTLE_RATE;
        }
        let refusal = match Trainer::resume(&self.unfinished, Engine::Cuda) {
            Ok(trainer) if *trainer.recipe() == recipe && trainer.from() == from.as_ref().map(Model::card) => {
                return Ok(trainer);
            }
            Ok(_) => format!("{} garde un entraînement demandé autrement", self.unfinished.display()),
            Err(aimlabs_detector::Error::File { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
                return Ok(Trainer::new(recipe, from.as_ref(), Engine::Cuda)?);
            }
            Err(error @ aimlabs_detector::Error::Engine { .. }) => return Err(error.into()),
            Err(error) => error.to_string(),
        };
        eprintln!("{refusal}. Celui-ci recommence depuis le début.");
        Ok(Trainer::new(recipe, from.as_ref(), Engine::Cuda)?)
    }
}

#[cfg(test)]
mod tests {
    use aimlabs_detector::train::Mark;

    use super::*;

    #[test]
    fn a_name_that_cannot_be_a_new_model_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let ask = |name: &str| Files::new(&Options::new(name, folder.path(), "")).err();
        for name in ["", "../evasion", "tête", "un nom", "--steps", "a.b", &"a".repeat(65)] {
            assert!(matches!(ask(name), Some(Error::BadName)), "{name}");
        }
        for name in ["petit", "Grand"] {
            assert!(matches!(ask(name), Some(Error::Builtin { .. })), "{name}");
        }
        Model::builtin("petit").unwrap().save(folder.path().join("tete.safetensors")).unwrap();
        fs::write(folder.path().join("hier.safetensors"), "un modèle qu'on ne sait plus lire").unwrap();
        assert!(matches!(ask("tete"), Some(Error::Taken { .. })));
        assert!(ask("hier").is_none() && ask("tete-v2").is_none());
    }

    #[test]
    fn a_training_that_derails_stops_and_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::new(&Options::new("perdu", folder.path(), "")).unwrap();
        fs::write(&files.unfinished, "").unwrap();
        // Un pas aussi grand jette le réseau hors de tous les nombres dès le premier lot.
        let recipe = Recipe { side: 64, batch: 2, steps: 5, rate: 1e30, ..Recipe::new(Size::Small) };
        let mut trainer = Trainer::new(recipe, None, Engine::Cpu).unwrap();
        let blank = Sample::new(64, vec![90; 3 * 64 * 64], &[Mark::NOTHING; 64 * 64], vec![]);
        let (sender, lessons) = sync_channel(5);
        for step in 0..5 {
            sender.send(Ok(trainer.tutor().prepare(step, &[&blank, &blank]))).unwrap();
        }
        let mut told = Vec::new();
        let end = follow(&mut trainer, lessons, std::slice::from_ref(&blank), &files, &mut |progress| {
            told.push(progress);
            ControlFlow::Continue(())
        });
        assert!(matches!(end, Err(Error::Derailed { step }) if step > 1), "{end:?}");
        let finite =
            |progress: &TrainingProgress| !matches!(progress, TrainingProgress::Step { loss, .. } if loss.is_nan());
        assert!(told.iter().all(finite), "le labo ne sait pas lire autre chose");
        assert!(!files.unfinished.exists(), "elle mènerait au même endroit");
    }
}
