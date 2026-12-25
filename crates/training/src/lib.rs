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
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

use aimlabs_detector::train::{Batch, Recipe, Sample, Trainer, Tutor};
use aimlabs_detector::{Card, Engine, Model, Size};
use aimlabs_lab::{ModelHeader, TrainingProgress, api};

pub use scenes::Place;
pub use workshop::Workshop;

/// Combien de lots ont appris les modèles livrés avec le jeu.
pub const STEPS: u32 = 25_000;
/// Le nombre de lignes de l'écran pour lequel la justesse d'un modèle est donnée.
pub const LINES: u32 = 1440;
/// Images par lot.
const BATCH: usize = 64;
/// Le pas d'apprentissage à son plus haut : en partant de zéro, ou d'un modèle qui sait déjà.
const RATE: f64 = 3e-3;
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
    #[error("{} : {source}", path.display())]
    File { path: PathBuf, source: io::Error },
}

impl Options {
    /// De zéro, le petit réseau, aussi longtemps que les modèles livrés avec le jeu.
    pub fn new(name: impl Into<String>, models: impl Into<PathBuf>, assets: impl Into<PathBuf>) -> Self {
        let (name, models, assets) = (name.into(), models.into(), assets.into());
        Self { name, steps: STEPS, from: None, size: Size::Small, models, assets }
    }
}

/// Entraîne un modèle et l'écrit dans le dossier des modèles, sous la forme qu'attend le labo : l'en-tête en dernier.
///
/// `progress` est appelée environ une fois par seconde. Dès qu'elle répond [`ControlFlow::Break`], l'entraînement garde où il
/// en est et s'arrête ; tué, il perd au plus une minute. Le même, redemandé, reprend là.
///
/// Rend l'en-tête du modèle, ou rien si on l'a arrêté avant la fin.
///
/// Il faut une carte NVIDIA. La toute première fois, Burn y cherche les calculs les plus rapides : quelques minutes passent
/// avant le premier progrès.
pub fn train(
    options: &Options,
    mut progress: impl FnMut(TrainingProgress) -> ControlFlow<()>,
) -> Result<Option<ModelHeader>, Error> {
    let files = Files::new(options);
    let mut trainer = files.begin(options)?;
    let mut workshop = Workshop::open(&options.assets, trainer.recipe().side)?;
    let mut exam = workshop.exam(Place::Range, LINES, IN_THE_OPEN)?;
    exam.extend(workshop.exam(Place::Arena, LINES, BEHIND_A_WALL)?);

    let (tutor, steps) = (trainer.tutor(), trainer.next_step().unwrap_or(options.steps)..options.steps);
    let (sender, lessons) = sync_channel(AHEAD);
    let end = thread::scope(|scope| {
        scope.spawn(move || {
            for step in steps {
                let lesson = lesson(&mut workshop, &tutor, step);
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

    let model = trainer.model();
    model.save(&files.weights)?;
    let header = header(model.card());
    files.write_header(&header)?;
    // Il ne sert plus ; s'il reste, il ne gêne personne.
    let _ = fs::remove_file(&files.unfinished);
    Ok(Some(header))
}

/// Ce que le labo montre d'un modèle.
pub fn header(card: &Card) -> ModelHeader {
    ModelHeader {
        created_at: card.created_at,
        parameters: card.parameters(),
        steps: card.steps,
        evaluation: rows(&card.evaluation),
    }
}

fn rows(rows: &[aimlabs_detector::EvaluationRow]) -> Vec<api::EvaluationRow> {
    let row = |row: &aimlabs_detector::EvaluationRow| api::EvaluationRow {
        from_metres: row.from_metres,
        to_metres: row.to_metres,
        found: row.found,
        head_error: row.head_error,
        head_recall: row.head_recall,
        head_false: row.head_false,
        body_recall: row.body_recall,
        body_false: row.body_false,
    };
    rows.iter().map(row).collect()
}

/// Dessine les images du lot numéro `step`, et prépare ce que le réseau devrait en dire.
fn lesson(workshop: &mut Workshop, tutor: &Tutor, step: u32) -> Result<Batch, Error> {
    let first = u64::from(step) * BATCH as u64;
    Ok(tutor.prepare(step, &workshop.lessons(first..first + BATCH as u64)?))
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
        let judged = step == steps || step.is_multiple_of(steps.div_ceil(EXAMS));
        if told.elapsed() < PACE && !judged {
            continue;
        }
        let loss = trainer.loss();
        let steps_per_second = learned as f32 / told.elapsed().as_secs_f32();
        let mut answer = progress(TrainingProgress::Step { step, loss, steps_per_second });
        if judged && answer.is_continue() {
            answer = progress(TrainingProgress::Evaluation { rows: rows(trainer.evaluate(exam)) });
        }
        if answer.is_break() || saved.elapsed() > SAVE_EVERY {
            trainer.save(&files.unfinished)?;
            saved = Instant::now();
        }
        if answer.is_break() && step < steps {
            return Ok(answer);
        }
        (told, learned) = (Instant::now(), 0);
    }
    Ok(ControlFlow::Continue(()))
}

/// Les fichiers d'un modèle.
struct Files {
    weights: PathBuf,
    /// C'est lui qui fait exister le modèle aux yeux du labo.
    header: PathBuf,
    /// Un entraînement qui n'est pas fini.
    unfinished: PathBuf,
}

impl Files {
    fn new(options: &Options) -> Self {
        let file = |extension: &str| options.models.join(format!("{}.{extension}", options.name));
        Self { weights: file("safetensors"), header: file("json"), unfinished: file("apprentissage") }
    }

    /// Reprend le même entraînement s'il a été interrompu, ou en commence un.
    fn begin(&self, options: &Options) -> Result<Trainer, Error> {
        let from = options.from.as_deref().map(|name| Model::find(name, &options.models)).transpose()?;
        let size = from.as_ref().map_or(options.size, |model| model.card().size);
        let rate = if from.is_some() { GENTLE_RATE } else { RATE };
        let recipe = Recipe { steps: options.steps, batch: BATCH, rate, ..Recipe::new(&options.name, size) };
        // Un fichier abîmé, ou d'une autre version du programme, ne se reprend pas : on recommence.
        match Trainer::resume(&self.unfinished, Engine::Cuda) {
            Ok(trainer) if *trainer.recipe() == recipe && trainer.from() == from.as_ref().map(Model::card) => {
                Ok(trainer)
            }
            _ => Ok(Trainer::new(recipe, from.as_ref(), Engine::Cuda)?),
        }
    }

    /// Écrit à côté, puis renomme : le labo ne lit jamais un en-tête à moitié écrit.
    fn write_header(&self, header: &ModelHeader) -> Result<(), Error> {
        let write = |path: &Path| {
            let beside = path.with_extension("json.part");
            fs::write(&beside, serde_json::to_vec_pretty(header)?)?;
            fs::rename(beside, path)
        };
        write(&self.header).map_err(|source| Error::File { path: self.header.clone(), source })
    }
}
