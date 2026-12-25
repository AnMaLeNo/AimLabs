//! Les modèles du détecteur, et l'entraînement qui en fait de nouveaux. L'entraînement est un autre programme : le labo
//! le lance, lit ce qu'il dit, et l'arrête.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aimlabs_detector::Card;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::{MissedTickBehavior, interval};

use crate::api::{
    DetectorOverview, EvaluationRow, LogSource, ModelInfo, TrainingRequest, TrainingState, TrainingStatus,
};
use crate::cargo::{self, Stage};
use crate::disk::{Disk, Folder, files};
use crate::error::{ApiError, reason};
use crate::id::Id;
use crate::journal::Journal;
use crate::live::publish;
use crate::lock;
use crate::process::{self, Launch, Tree};

/// L'en-tête d'un modèle, `models/<nom>.json`, à côté de ses poids (`models/<nom>.<autre extension>`). Le détecteur peut
/// y ajouter ce dont il a besoin pour les relire. L'entraînement l'écrit en dernier : c'est lui qui fait exister le
/// modèle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelHeader {
    /// Secondes depuis 1970.
    pub created_at: u64,
    /// Millions de paramètres.
    pub parameters: f32,
    pub steps: u32,
    pub evaluation: Vec<EvaluationRow>,
}

impl From<&Card> for ModelHeader {
    fn from(card: &Card) -> Self {
        Self {
            created_at: card.created_at,
            parameters: card.parameters(),
            steps: card.steps,
            evaluation: card.evaluation.iter().map(EvaluationRow::from).collect(),
        }
    }
}

impl From<&aimlabs_detector::EvaluationRow> for EvaluationRow {
    fn from(row: &aimlabs_detector::EvaluationRow) -> Self {
        let &aimlabs_detector::EvaluationRow {
            from_metres,
            to_metres,
            found,
            head_error,
            head_recall,
            head_false,
            body_recall,
            body_false,
        } = row;
        Self { from_metres, to_metres, found, head_error, head_recall, head_false, body_recall, body_false }
    }
}

/// Une ligne de la sortie de l'entraînement, en JSON. Ce qu'il écrit d'autre, et sur sa sortie d'erreur, va dans son
/// journal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TrainingProgress {
    #[serde(rename_all = "camelCase")]
    Step { step: u32, loss: f32, steps_per_second: f32 },
    /// La justesse du modèle à ce moment de l'entraînement.
    Evaluation { rows: Vec<EvaluationRow> },
}

/// Ce qui entraîne un modèle : un autre programme, que le labo lance et écoute.
#[derive(Debug, Clone)]
pub struct Trainer {
    /// Sa commande, compilation comprise (`cargo run …`). Le labo y ajoute `--name <nom>`, `--steps <nombre>`,
    /// `--from <modèle>` s'il faut partir d'un autre, et `--models <dossier>`, où écrire les poids puis l'en-tête
    /// ([`ModelHeader`]). Elle dit où elle en est sur sa sortie, une ligne de [`TrainingProgress`] à la fois.
    pub command: Vec<OsString>,
    /// Pourquoi cette machine ne peut pas entraîner, en une phrase à montrer ; rien si elle le peut. Demandé souvent,
    /// puisqu'une carte graphique peut être prise puis rendue : il ne faut ni attendre ni rien lancer pour le savoir.
    pub obstacle: fn() -> Option<String>,
}

/// Un entraînement bavard ne se montre pas plus souvent.
const PACE: Duration = Duration::from_millis(250);
/// Ce que montre un échec : les dernières lignes que l'entraînement a écrites.
const LAST_WORDS: usize = 8;

pub struct Detector {
    disk: Arc<Disk>,
    /// Le dossier des bots : ce qu'on y pose peut empêcher cargo de compiler l'entraînement, lancé d'à côté.
    bots: PathBuf,
    /// Livrés avec le jeu.
    builtin: Vec<ModelInfo>,
    trainer: Trainer,
    /// Ce qu'écrivent la compilation puis l'entraînement, ses progrès mis à part.
    pub journal: Arc<Journal>,
    state: Mutex<State>,
    running: tokio::sync::Mutex<Option<Running>>,
    shown: watch::Sender<DetectorOverview>,
}

#[derive(Default)]
struct State {
    models: Folder<ModelHeader>,
    training: Option<TrainingStatus>,
}

struct Running {
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Detector {
    pub fn new(disk: Arc<Disk>, bots: PathBuf, builtin: Vec<ModelInfo>, trainer: Trainer) -> Arc<Self> {
        let (journal, state, running, shown) = Default::default();
        Arc::new(Self { disk, bots, builtin, trainer, journal, state, running, shown })
    }

    pub fn subscribe(&self) -> watch::Receiver<DetectorOverview> {
        self.shown.subscribe()
    }

    /// Relit les en-têtes qui ont changé et rend l'ensemble. Lit le disque.
    pub fn refresh(&self) -> DetectorOverview {
        self.change(|_| {})
    }

    /// Lance un entraînement, en commençant par sa compilation. Un seul à la fois : ils se disputeraient la carte
    /// graphique.
    pub async fn train(self: &Arc<Self>, request: TrainingRequest) -> Result<(), ApiError> {
        let mut running = self.running.lock().await;
        if running.as_ref().is_some_and(|running| !running.task.is_finished()) {
            return Err(ApiError::conflict("Un entraînement est déjà en cours."));
        }
        self.check(&request)?;
        let command = self.command(&request);
        let (launched, answer) = oneshot::channel();
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(Follower::new(self.clone(), request).follow(command, launched, stopped));
        match answer.await {
            Ok(Ok(())) => {
                *running = Some(Running { stop, task });
                Ok(())
            }
            Ok(Err(why)) => Err(ApiError::conflict(why)),
            Err(_) => Err(ApiError::internal("L'entraînement n'a pas pu être suivi.")),
        }
    }

    /// Arrête l'entraînement en cours, ou efface l'échec du dernier.
    pub async fn stop(&self) {
        if let Some(Running { stop, task }) = self.running.lock().await.take() {
            let _ = stop.send(());
            let _ = task.await;
        }
        self.set_training(None);
    }

    pub fn remove(&self, id: &str) -> Result<(), ApiError> {
        if self.builtin.iter().any(|model| model.id == id) {
            return Err(ApiError::conflict("Ce modèle est livré avec le jeu : il ne se supprime pas."));
        }
        let unknown = || ApiError::not_found(format!("Aucun modèle ne s'appelle « {id} »."));
        let id = Id::parse(id).ok_or_else(unknown)?;
        let folder = self.disk.path(Disk::MODELS);
        let header = folder.join(format!("{id}.json"));
        if !header.is_file() {
            return Err(unknown());
        }
        let remove = |path: &Path| {
            std::fs::remove_file(path).map_err(|error| {
                ApiError::internal(format!("{} n'a pas pu être supprimé : {}.", path.display(), reason(&error)))
            })
        };
        // L'en-tête d'abord : une coupure au milieu laisse des poids inutiles, pas un modèle sans poids.
        remove(&header)?;
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            // Un nom n'a pas de point : `tete.` ne commence que les fichiers de `tete`.
            if entry.file_name().to_string_lossy().starts_with(&format!("{id}.")) {
                remove(&entry.path())?;
            }
        }
        self.refresh();
        Ok(())
    }

    fn check(&self, request: &TrainingRequest) -> Result<(), ApiError> {
        let TrainingRequest { name, steps, from } = request;
        if Id::parse(name).is_none() {
            return Err(ApiError::invalid(
                "Le nom d'un modèle n'a que des lettres sans accent, des chiffres, des tirets et des soulignés.",
            ));
        }
        if *steps == 0 {
            return Err(ApiError::invalid("Il faut au moins un pas d'entraînement."));
        }
        let DetectorOverview { models, obstacle, .. } = self.refresh();
        if let Some(obstacle) = obstacle {
            return Err(ApiError::conflict(obstacle));
        }
        // Sans regarder la casse : deux fichiers qui ne diffèrent que par elle n'en font qu'un sous Windows et macOS.
        if models.iter().any(|model| model.id.eq_ignore_ascii_case(name)) {
            return Err(ApiError::conflict(format!("Un modèle s'appelle déjà « {name} ».")));
        }
        match from {
            Some(from) if models.iter().all(|model| model.id != *from) => {
                Err(ApiError::not_found(format!("Aucun modèle ne s'appelle « {from} ».")))
            }
            _ => Ok(()),
        }
    }

    fn command(&self, request: &TrainingRequest) -> Vec<OsString> {
        let mut command = self.trainer.command.clone();
        command.extend(["--name".into(), request.name.clone().into()]);
        command.extend(["--steps".into(), request.steps.to_string().into()]);
        if let Some(from) = &request.from {
            command.extend(["--from".into(), from.clone().into()]);
        }
        command.extend(["--models".into(), self.disk.path(Disk::MODELS).into()]);
        command
    }

    fn set_training(&self, training: Option<TrainingStatus>) {
        self.change(|state| state.training = training);
    }

    /// Change l'état, relit les en-têtes et montre l'ensemble. D'un seul tenant : de deux changements faits en même temps,
    /// le plus ancien ne doit pas être montré le dernier.
    fn change(&self, change: impl FnOnce(&mut State)) -> DetectorOverview {
        let mut state = lock(&self.state);
        change(&mut state);
        if let Ok(headers) = files(&self.disk.path(Disk::MODELS), "json") {
            state.models.refresh(headers, |_, header| self.disk.read_json(header));
        }
        // Ceux du jeu, puis les plus récents d'abord.
        let mut models = self.builtin.clone();
        models.extend(state.models.iter().map(|(id, header)| ModelInfo {
            id: id.to_owned(),
            created_at: header.created_at,
            builtin: false,
            parameters: header.parameters,
            steps: header.steps,
            evaluation: header.evaluation.clone(),
        }));
        models[self.builtin.len()..].sort_by_key(|model| Reverse(model.created_at));
        let obstacle = (self.trainer.obstacle)().or_else(|| cargo::stray_folder(&self.bots));
        let overview = DetectorOverview { models, training: state.training.clone(), obstacle };
        publish(&self.shown, overview.clone());
        overview
    }
}

/// Mène un entraînement de sa compilation à sa fin.
struct Follower {
    detector: Arc<Detector>,
    status: TrainingStatus,
    thinning: Thinning,
    last_words: VecDeque<String>,
    /// cargo a dit qu'il était trop vieux pour le compiler.
    too_old: bool,
}

impl Follower {
    fn new(detector: Arc<Detector>, request: TrainingRequest) -> Self {
        let status = TrainingStatus {
            request,
            state: TrainingState::Building,
            step: 0,
            steps_per_second: 0.0,
            loss: Vec::new(),
            evaluation: Vec::new(),
        };
        Self { detector, status, thinning: Thinning::default(), last_words: VecDeque::new(), too_old: false }
    }

    /// `launched` apprend si le premier programme a pu être lancé, ou pourquoi il ne l'a pas été.
    async fn follow(
        mut self,
        command: Vec<OsString>,
        launched: oneshot::Sender<Result<(), String>>,
        mut stop: oneshot::Receiver<()>,
    ) {
        let mut launched = Some(launched);
        self.detector.journal.restart();
        for (stage, command) in cargo::stages(command) {
            self.say(&process::shown(&command));
            let launch = Launch {
                command,
                dir: self.detector.bots.parent().unwrap_or(&self.detector.bots).to_owned(),
                env: Vec::new(),
                background: true,
            };
            let (tell, mut said) = mpsc::unbounded_channel();
            let tree = match Tree::launch(&launch, move |from, line| _ = tell.send((from, line))).await {
                Ok(tree) => tree,
                Err(error) => {
                    let why = process::explain(&launch.command, &error);
                    self.say(&why);
                    match launched.take() {
                        Some(launched) => _ = launched.send(Err(why)),
                        None => self.fail(why),
                    }
                    return;
                }
            };
            self.status.state = if stage == Stage::Build { TrainingState::Building } else { TrainingState::Running };
            self.last_words.clear();
            self.show();
            if let Some(launched) = launched.take() {
                let _ = launched.send(Ok(()));
            }
            let Some(code) = self.listen(tree, &mut said, &mut stop).await else {
                // Arrêté exprès : celui qui l'a demandé efface l'état.
                return self.say("L'entraînement est arrêté.");
            };
            let how = code.map_or("tué par le système".into(), |code| format!("code {code}"));
            match (stage, code) {
                (Stage::Build, Some(0)) => {}
                (Stage::Build, _) if self.too_old => return self.fail(cargo::upgrade().into()),
                (Stage::Build, _) => {
                    return self.fail(format!("L'entraînement ne se compile pas ({how}) : son journal dit pourquoi."));
                }
                (Stage::Run, Some(0)) => {
                    self.say(&format!("Le modèle « {} » est prêt.", self.status.request.name));
                    self.detector.set_training(None);
                }
                (Stage::Run, _) => {
                    let last_words = Vec::from(std::mem::take(&mut self.last_words)).join("\n");
                    return self.fail(format!("L'entraînement s'est arrêté ({how}).\n{last_words}").trim().into());
                }
            }
        }
    }

    /// Écoute un programme jusqu'à ce qu'il n'en reste rien, et rend son code. `None` : on l'a arrêté exprès.
    async fn listen(
        &mut self,
        mut tree: Tree,
        said: &mut mpsc::UnboundedReceiver<(LogSource, String)>,
        stop: &mut oneshot::Receiver<()>,
    ) -> Option<Option<i32>> {
        let mut news = false;
        let mut pace = interval(PACE);
        pace.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let end = loop {
            tokio::select! {
                Some((from, line)) = said.recv() => news |= self.hear(from, line),
                _ = pace.tick(), if news => {
                    news = false;
                    self.show();
                }
                code = tree.ended() => break Some(code),
                _ = &mut *stop => break None,
            }
        };
        tree.stop().await;
        // Ce qu'il a dit juste avant de finir.
        while let Ok((from, line)) = said.try_recv() {
            self.hear(from, line);
        }
        end
    }

    /// Rend `true` si c'est un progrès.
    fn hear(&mut self, from: LogSource, line: String) -> bool {
        let progress = if from == LogSource::Output { serde_json::from_str(&line).ok() } else { None };
        match progress {
            Some(TrainingProgress::Step { step, loss, steps_per_second }) => {
                self.status.step = step;
                self.status.steps_per_second = steps_per_second;
                self.thinning.push(&mut self.status.loss, [step as f32, loss]);
            }
            Some(TrainingProgress::Evaluation { rows }) => self.status.evaluation = rows,
            None => {
                self.detector.journal.write(from, &line);
                self.too_old |= self.status.state == TrainingState::Building && cargo::is_too_old(&line);
                if self.last_words.len() == LAST_WORDS {
                    self.last_words.pop_front();
                }
                self.last_words.push_back(line);
                return false;
            }
        }
        true
    }

    fn show(&self) {
        self.detector.set_training(Some(self.status.clone()));
    }

    fn fail(mut self, why: String) {
        self.status.state = TrainingState::Failed { why };
        self.show();
    }

    fn say(&self, text: &str) {
        self.detector.journal.write(LogSource::Lab, text);
    }
}

/// Garde une courbe à quelques centaines de points, régulièrement espacés quelle que soit sa longueur.
struct Thinning {
    /// Combien de points sont passés, gardés ou non.
    seen: u32,
    /// Un point gardé sur tant.
    every: u32,
}

impl Default for Thinning {
    fn default() -> Self {
        Self { seen: 0, every: 1 }
    }
}

impl Thinning {
    const POINTS: usize = 500;

    fn push(&mut self, curve: &mut Vec<[f32; 2]>, point: [f32; 2]) {
        let keep = self.seen.is_multiple_of(self.every);
        self.seen += 1;
        if keep {
            curve.push(point);
        }
        if curve.len() == Self::POINTS {
            let mut even = false;
            curve.retain(|_| {
                even = !even;
                even
            });
            self.every *= 2;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_curve_stays_short_and_even() {
        let (mut thinning, mut curve) = (Thinning::default(), Vec::new());
        for step in 1..=100_000 {
            thinning.push(&mut curve, [step as f32, 1.0]);
        }
        assert!((Thinning::POINTS / 2..Thinning::POINTS).contains(&curve.len()), "{}", curve.len());
        let gaps: Vec<f32> = curve.windows(2).map(|pair| pair[1][0] - pair[0][0]).collect();
        assert!(gaps.iter().all(|gap| *gap == gaps[0]), "{gaps:?}");
        assert_eq!((curve[0][0], curve.last().unwrap()[0] > 99_000.0), (1.0, true));
    }

    #[test]
    fn progress_reads_as_documented() {
        let step: TrainingProgress =
            serde_json::from_str(r#"{"kind":"step","step":120,"loss":0.25,"stepsPerSecond":31.5}"#).unwrap();
        assert_eq!(step, TrainingProgress::Step { step: 120, loss: 0.25, steps_per_second: 31.5 });
        let evaluation: TrainingProgress = serde_json::from_str(r#"{"kind":"evaluation","rows":[]}"#).unwrap();
        assert_eq!(evaluation, TrainingProgress::Evaluation { rows: vec![] });
    }
}
