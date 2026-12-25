//! La partie : la simulation, le programme de visée et l'interface, reliés. Ni fenêtre ni carte graphique ici : une image
//! commence par [`Play::step`], qui dit quoi dessiner et quoi donner au programme.

mod arms;
mod desk;
mod hands;
mod keys;
mod roster;
mod sitting;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::sync::Arc;

use aimlabs_assets::Catalog;
use aimlabs_bridge::{BotStatus, Picture as Label, Server, View as Cutting};
use aimlabs_core::bench::BenchConfig;
use aimlabs_core::control::{BenchSnapshot, BenchStep, GameCommand, GameSnapshot};
use aimlabs_core::params::ParamValue;
use aimlabs_core::run::{Run, RunConditions};
use aimlabs_core::settings::{Action, Display, Settings, Stage};
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{Event, Hit, Refused, Sim, Step, View};
use aimlabs_core::view::{VERTICAL_FOV_DEGREES, focal};
use aimlabs_lab::Lab;
use aimlabs_scene::{Figure, Gesture, Picture, Pose, ShotTrace};

use crate::clock::Clock;
use crate::hud::{Bot, Card, Hud, Marker, Strike, place};
use crate::{GameError, Trial};
use arms::Arms;
use desk::{Desk, Published};
use glam::Vec3;
use hands::is_bound;
use sitting::Sitting;

pub use hands::Hands;
use keys::ESCAPE;
pub use keys::{button_name, key_name};

/// Rythmes de ce qui n'a pas besoin de chaque image, en secondes.
const PUBLISH_EVERY: f64 = 0.05;
const LOOK_EVERY: f64 = 0.25;
const RECORD_EVERY: f64 = 2.0;
const SHAPE_EVERY: f64 = 1.0 / 60.0;

/// Images par seconde quand personne ne joue ni ne regarde.
const IDLE_FPS: u32 = 60;

/// Du réticule à l'axe d'un personnage, en mètres : plus près, une balle pourrait le toucher.
const NEAR: f32 = 1.2;

pub struct Play<'lab> {
    lab: &'lab Lab,
    clock: Clock,
    server: Arc<Server>,
    desk: Arc<Desk>,
    sim: Sim,
    /// La forme en pose neutre de chaque personnage de la vitrine, dans l'ordre où elle les aligne.
    neutral: Vec<Arc<Shape>>,
    /// Les réglages que le labo garde en ce moment.
    kept: Settings,
    pub hands: Hands,
    arms: Arms,
    gpu: String,
    screen: [u32; 2],

    /// Le joueur joue ; sinon l'interface est ouverte.
    playing: bool,
    /// Le programme est armé pour de bon, sans compter la touche qu'on tient.
    armed: bool,
    quitting: bool,
    /// Des mannequins tiennent la place de modèles qui se chargent.
    loading: bool,

    /// Le programme connecté, tel qu'on l'a vu en dernier.
    bot: Option<BotStatus>,
    bench: Option<BenchSnapshot>,
    sitting: Option<Sitting>,
    /// L'épreuve qui vient de finir, et son résultat si elle a mesuré quelque chose.
    ending: Option<Option<Run>>,

    marker: Option<Marker>,
    pace: Pace,
    last_step: f64,
    next_publish: f64,
    next_look: f64,
    next_record: f64,
    next_shape: f64,
}

/// Images par seconde, relevées à chaque regard.
#[derive(Debug, Clone, Copy, Default)]
struct Pace {
    frames: u32,
    since: f64,
    fps: f32,
}

/// Ce que l'image doit montrer, et ce qu'il faut en donner au programme de visée.
pub struct Shown {
    pub picture: Picture,
    pub cut: Option<Cut>,
}

/// Ce qu'il faut découper dans l'image pour le programme de visée, et ce qu'il en saura.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub cutting: Cutting,
    /// L'instant de la capture reste à dire.
    pub label: Label,
}

/// Ce que la partie demande à ceux qui la lancent.
pub struct Opening<'a> {
    pub catalog: &'a Catalog,
    pub settings: Settings,
    pub bot_port: u16,
    pub bot: Option<String>,
    pub gpu: String,
}

impl<'lab> Play<'lab> {
    pub fn open(lab: &'lab Lab, clock: Clock, opening: Opening<'_>) -> Result<Self, GameError> {
        let Opening { catalog, settings, bot_port, bot, gpu } = opening;
        let server = Server::open(bot_port, settings.network.remote_bots, move || clock.now());
        let server = Arc::new(server.map_err(GameError::Bridge)?);
        server.set_rules(settings.rules);
        server.set_params(&settings.bot_params);
        let roster = roster::roster(catalog)?;
        let neutral = roster.agents.iter().map(|(_, shape)| shape.clone()).collect();
        let sim = Sim::new(roster, settings.clone());
        let published = Published { snapshot: snapshot(&sim, [0; 2], &gpu), armed: false, refused: 0 };
        let desk = Arc::new(Desk::new(server.clone(), published));
        lab.attach_game(desk.clone());
        if let Some(Err(why)) = bot.map(|bot| lab.start_bot(&bot)) {
            lab.detach_game();
            return Err(GameError::Bot(why));
        }
        Ok(Self {
            lab,
            clock,
            server,
            desk,
            sim,
            neutral,
            kept: settings,
            hands: Hands::default(),
            arms: Arms::default(),
            gpu,
            screen: [0; 2],
            playing: false,
            armed: false,
            quitting: false,
            loading: false,
            bot: None,
            bench: None,
            sitting: None,
            ending: None,
            marker: None,
            pace: Pace::default(),
            last_step: 0.0,
            next_publish: 0.0,
            next_look: 0.0,
            next_record: 0.0,
            next_shape: 0.0,
        })
    }

    // ------------------------------------------------------------------------------------------ une image

    /// Avance jusqu'à maintenant, avec tout ce qui est arrivé depuis la dernière fois.
    pub fn step(&mut self, screen: [u32; 2]) -> Shown {
        if screen != self.screen {
            self.screen = screen;
            self.sim.set_aspect(screen[0] as f32 / screen[1].max(1) as f32);
        }
        for (command, reply) in self.desk.take_requests() {
            match self.obey(command) {
                Ok(()) => reply.accept(),
                Err(why) => reply.refuse(why),
            }
        }
        if self.server.is_connected() != self.bot.is_some() {
            self.look_at_bot();
        }

        let moves = self.hands.take(&self.sim.settings().controls.bindings);
        for stroke in &moves.strokes {
            self.stroke(stroke);
        }
        let commands = self.server.take_commands();
        // Après les commandes : elles sont toutes d'avant cet instant, et aucune n'attend l'image suivante.
        let now = self.clock.now();
        let report = self.sim.step(Step {
            now,
            mouse: moves.mouse,
            held: moves.held,
            pressed: moves.pressed,
            commands: &commands,
        });
        let shots = self.follow(&report.events);
        self.follow_bench(now - self.last_step);
        self.last_step = now;
        self.pace.frames += 1;
        self.upkeep(now);
        Shown { cut: self.cut(report.frame, now), picture: self.picture(now, shots) }
    }

    /// Tient compte de ce que le pas a produit. Rend les balles à montrer.
    fn follow(&mut self, events: &[Event]) -> Vec<ShotTrace> {
        let mut shots = Vec::new();
        for event in events {
            match event {
                Event::Shot(shot) => {
                    self.arms.play(Gesture::Fire, shot.at);
                    if let Hit::Target { zone, .. } = shot.hit {
                        self.marker = Some(Marker { at: shot.at, strike: Strike::on(zone) });
                    }
                    let scenery = if let Hit::Scenery { normal } = shot.hit { Some(normal) } else { None };
                    shots.push(ShotTrace { to: shot.to, scenery });
                }
                // La balle qui abat une cible vient d'être comptée juste avant.
                Event::Down { at, .. } => self.marker = Some(Marker { at: *at, strike: Strike::Kill }),
                Event::Up { .. } => {}
                Event::Reload { at } => self.arms.play(Gesture::Reload, *at),
                Event::BenchFinished(outcome) => {
                    if let Some(sitting) = &self.sitting {
                        let mut run = sitting.conclude((**outcome).clone(), self.conditions());
                        run.id = self.lab.save_run(run.clone());
                        self.ending = Some(Some(run));
                    }
                }
            }
        }
        shots
    }

    /// Une image de plus de l'épreuve en cours, ou sa fin.
    fn follow_bench(&mut self, seconds: f64) {
        let Some(sitting) = &mut self.sitting else { return };
        match self.sim.bench() {
            Some(bench) if bench.step == BenchStep::WaitingForBot => {}
            Some(bench) => {
                sitting.frame(seconds);
                if self.loading && bench.step != BenchStep::Settling && !std::mem::replace(&mut sitting.warned, true) {
                    self.lab.log(TOO_EARLY);
                }
            }
            None => {
                let back_to_interface = sitting.from_interface;
                self.sitting = None;
                // Arrêtée avant d'avoir rien mesuré, elle finit sans résultat.
                self.ending.get_or_insert(None);
                self.bench = None;
                if back_to_interface {
                    self.hand_over(false);
                }
            }
        }
    }

    fn cut(&mut self, frame: u64, now: f64) -> Option<Cut> {
        let cutting = self.server.view(self.screen, focal(self.screen[1]))?;
        self.sim.image_sent(frame, cutting.image);
        let view = self.sim.view();
        let truth = self.sim.settings().rules.truth.then(|| self.sim.truth(cutting.image));
        let label = Label {
            id: frame,
            time: now,
            captured_at: now,
            image: cutting.image,
            yaw: view.yaw.to_degrees(),
            pitch: view.pitch.to_degrees(),
            armed: self.sim.armed(),
            truth,
        };
        Some(Cut { cutting, label })
    }

    fn picture(&mut self, now: f64, shots: Vec<ShotTrace>) -> Picture {
        let hands = self.arms.holding(&self.sim.settings().loadout, now);
        Picture { hands: Some(hands), shots, ..picture_of(&self.sim, now) }
    }

    /// Dans la vitrine, les personnages bougent : celui dont le réticule approche, et sa forme en pose neutre, si c'est
    /// l'heure de le remettre dans la pose où on le voit.
    pub fn approached(&mut self) -> Option<(usize, Arc<Shape>)> {
        if self.sim.settings().stage != Stage::Showcase || self.last_step < self.next_shape {
            return None;
        }
        self.next_shape = self.last_step + SHAPE_EVERY;
        let index = nearest(self.sim.view(), self.sim.targets().iter().map(|target| target.position))?;
        Some((index, self.neutral.get(index)?.clone()))
    }

    /// Où en sont les modèles que montre la scène, et ce qui n'a pas pu l'être.
    pub fn hear_scene(&mut self, loading: bool, troubles: Vec<String>) {
        self.loading = loading;
        for trouble in troubles {
            self.lab.log(trouble);
        }
    }

    pub fn set_shape(&mut self, target: usize, shape: Shape) {
        self.sim.set_shape(target, Arc::new(shape));
    }

    // ------------------------------------------------------------------------------------------ de temps en temps

    fn upkeep(&mut self, now: f64) {
        if now >= self.next_look {
            self.next_look = now + LOOK_EVERY;
            self.look_at_bot();
            let seconds = now - self.pace.since;
            self.pace = Pace { frames: 0, since: now, fps: (f64::from(self.pace.frames) / seconds) as f32 };
        }
        if now >= self.next_publish {
            self.next_publish = now + PUBLISH_EVERY;
            self.publish();
        }
        if now >= self.next_record {
            self.next_record = now + RECORD_EVERY;
            self.record();
        }
    }

    /// Regarde qui est connecté, et relève ses latences.
    fn look_at_bot(&mut self) {
        self.bot = self.server.status();
        self.sim.bot_connected(self.bot.as_ref().map(|bot| bot.name.as_str()));
        if let Some(sitting) = &mut self.sitting {
            sitting.note(self.bot.clone());
        }
        for line in self.server.take_log() {
            self.lab.log(line);
        }
    }

    fn publish(&mut self) {
        self.bench = self.sim.bench();
        let snapshot = GameSnapshot {
            playing: self.playing,
            fps: self.pace.fps,
            stats: self.sim.stats(),
            bench: self.bench.clone(),
            recording: self.sim.recording_seconds(),
            ..snapshot(&self.sim, self.screen, &self.gpu)
        };
        self.desk.publish(Published { snapshot, armed: self.sim.armed(), refused: self.sim.commands().refused });
    }

    fn record(&mut self) {
        for chunk in self.sim.take_recording() {
            self.lab.record(chunk);
        }
    }

    fn conditions(&self) -> RunConditions {
        RunConditions {
            game_version: env!("CARGO_PKG_VERSION").into(),
            rules: self.sim.settings().rules,
            view: self.screen,
            gpu: self.gpu.clone(),
            fps: self.pace.fps,
            region: None,
            image: None,
            latency: None,
        }
    }

    // ------------------------------------------------------------------------------------------ ce qu'on demande au jeu

    fn obey(&mut self, command: GameCommand) -> Result<(), String> {
        let measuring = self.is_measuring();
        match &command {
            GameCommand::Resume => {
                self.hand_over(true);
                return Ok(());
            }
            // L'interface par-dessus le jeu fausserait ce qu'on mesure.
            GameCommand::Pause | GameCommand::SetBotParam { .. } | GameCommand::ResetBotParams if measuring => {
                return Err(Refused::BenchRunning.to_string());
            }
            GameCommand::Pause => {
                self.hand_over(false);
                return Ok(());
            }
            GameCommand::Quit => {
                self.quitting = true;
                return Ok(());
            }
            GameCommand::SetBotParam { id, value } => return self.set_bot_param(id, value),
            GameCommand::ResetBotParams => {
                let bot = self.server.status().ok_or(NOBODY)?;
                self.keep_bot_params(&bot.name, BTreeMap::new());
                return Ok(());
            }
            GameCommand::SetNetwork(network) => {
                self.server.set_remote(network.remote_bots).map_err(|error| error.to_string())?;
            }
            _ => {}
        }
        let armed = if let GameCommand::Arm(armed) = command { Some(armed) } else { None };
        let by_person = match &command {
            GameCommand::StartBench { bench, oracle } => {
                Some(!oracle && self.bot.is_none() && matches!(bench, BenchConfig::Aim(_)))
            }
            _ => None,
        };
        self.sim.apply(command).map_err(|refused| refused.to_string())?;
        self.armed = armed.unwrap_or(self.armed);
        if let Some(by_person) = by_person {
            self.sitting = Some(Sitting::begin(by_person, !self.playing));
            self.ending = None;
            self.hand_over(true);
        }
        self.settings_changed();
        self.publish();
        Ok(())
    }

    fn settings_changed(&mut self) {
        self.server.set_rules(self.sim.settings().rules);
        if *self.sim.own_settings() != self.kept {
            self.kept = self.sim.own_settings().clone();
            self.server.set_params(&self.kept.bot_params);
            self.lab.save_settings(self.kept.clone());
        }
    }

    fn set_bot_param(&mut self, id: &str, value: &ParamValue) -> Result<(), String> {
        let bot = self.server.status().ok_or(NOBODY)?;
        let spec = bot.params.iter().find(|spec| spec.id == id);
        let spec = spec.ok_or_else(|| format!("« {} » n'a pas de réglage « {id} ».", bot.name))?;
        let value = spec.accept(value).ok_or_else(|| format!("« {} » n'accepte pas cette valeur.", spec.label))?;
        // Seules les valeurs choisies sont gardées : les autres suivent le programme quand il change les siennes.
        let mut chosen = self.kept.bot_params.get(&bot.name).cloned().unwrap_or_default();
        chosen.insert(id.to_owned(), value);
        self.keep_bot_params(&bot.name, chosen);
        Ok(())
    }

    fn keep_bot_params(&mut self, bot: &str, chosen: BTreeMap<String, ParamValue>) {
        self.sim.keep_bot_params(bot, chosen);
        self.settings_changed();
    }

    /// Une touche vient d'être enfoncée, en jeu.
    fn stroke(&mut self, key: &str) {
        let bindings = &self.sim.settings().controls.bindings;
        let does = |action| is_bound(bindings, action, key);
        let (arm, reset, inspect) = (does(Action::AssistToggle), does(Action::ResetTargets), does(Action::Inspect));
        // Pendant une épreuve, ces deux-là sont refusées : la touche ne fait rien.
        if arm {
            let _ = self.obey(GameCommand::Arm(!self.armed));
        }
        if reset {
            let _ = self.obey(GameCommand::Reset);
        }
        if inspect {
            self.arms.play(Gesture::Inspect, self.last_step);
        }
        let of_the_bot = |bot: &BotStatus| bot.params.iter().any(|spec| spec.key.as_deref() == Some(key));
        if self.bot.as_ref().is_some_and(of_the_bot)
            && let Some(bot) = self.server.status()
        {
            for spec in bot.params.iter().filter(|spec| spec.key.as_deref() == Some(key)) {
                if let Some(value) = bot.values.get(&spec.id).and_then(|value| spec.next(value)) {
                    let _ = self.obey(GameCommand::SetBotParam { id: spec.id.clone(), value });
                }
            }
        }
    }

    // ------------------------------------------------------------------------------------------ qui a la main

    /// Le joueur joue, ou l'interface s'ouvre.
    fn hand_over(&mut self, playing: bool) {
        if self.playing != playing {
            self.playing = playing;
            self.sim.set_playing(playing);
            self.hands.let_go();
            self.record();
        }
    }

    /// Arrête l'épreuve en cours, sinon ouvre ou ferme l'interface.
    pub fn escape(&mut self) {
        if let Some(sitting) = &mut self.sitting {
            sitting.from_interface = true;
            // Accepté à coup sûr : arrêter une épreuve l'est toujours.
            let _ = self.obey(GameCommand::StopBench);
        } else {
            self.hand_over(!self.playing);
        }
    }

    /// Une touche du clavier s'enfonce, Échap comprise.
    pub fn press_key(&mut self, key: &str) {
        if key == ESCAPE {
            self.escape();
        } else if self.playing {
            self.hands.press(key);
        }
    }

    /// Un bouton de la souris s'enfonce au-dessus de la partie. Celui qui y fait entrer ne fait que cela : il ne tire pas.
    pub fn press_button(&mut self, button: &str) {
        if self.playing {
            self.hands.press(button);
        } else {
            self.hand_over(true);
        }
    }

    /// La fenêtre n'est plus devant : on ne joue plus. Une épreuve que passe un programme continue sans nous.
    pub fn leave(&mut self) {
        if !self.is_measuring() {
            self.hand_over(false);
        }
    }

    /// Une épreuve se joue, et ce n'est pas le joueur qui la passe.
    fn is_measuring(&self) -> bool {
        self.sitting.as_ref().is_some_and(|sitting| !sitting.by_person)
    }

    /// L'épreuve qui vient de finir : son résultat, ou rien si elle n'a rien mesuré.
    pub fn take_ending(&mut self) -> Option<Option<Run>> {
        self.ending.take()
    }

    /// Ce que le joueur voit par-dessus la partie.
    pub fn hud(&self, card: Option<Card>) -> Hud {
        let now = self.last_step;
        let drawings = self.server.drawing().and_then(|drawing| {
            // L'image qu'il regardait est trop vieille pour qu'on sache encore où elle regardait : il s'est arrêté.
            let frame = self.sim.frame(drawing.frame)?;
            let (view, screen) = (self.sim.view(), self.screen);
            Some(drawing.shapes.iter().filter_map(|shape| place(shape, frame, view, screen)).collect())
        });
        Hud {
            crosshair: self.sim.settings().display.crosshair,
            marker: self.marker.map(|marker| (marker.strike, (now - marker.at) as f32)),
            fps: self.pace.fps,
            stats: self.sim.stats(),
            bot: self.bot.as_ref().map(|bot| Bot {
                name: bot.name.clone(),
                armed: self.sim.armed(),
                latency: bot.latency.map(|latency| latency.total),
            }),
            recording: self.sim.recording_seconds(),
            loading: self.loading,
            drawings: drawings.unwrap_or_default(),
            bench: self.bench.clone(),
            card,
        }
    }

    /// Images par seconde au plus : ce que le joueur a demandé. Moins encore quand elles ne servent à personne, l'interface
    /// ouverte et aucun programme connecté : la carte graphique se repose.
    pub fn max_fps(&self) -> Option<u32> {
        let asked = self.display().max_fps;
        let idle = !self.playing && self.bot.is_none() && self.sitting.is_none();
        if idle { Some(asked.unwrap_or(IDLE_FPS).min(IDLE_FPS)) } else { asked }
    }

    pub fn display(&self) -> &Display {
        &self.sim.own_settings().display
    }

    /// Le joueur a mis lui-même la fenêtre en plein écran, ou l'en a sortie.
    #[cfg(target_os = "macos")]
    pub fn note_fullscreen(&mut self, fullscreen: bool) {
        let display = Display { fullscreen, ..self.display().clone() };
        if let Err(why) = self.obey(GameCommand::SetDisplay(display)) {
            self.lab.log(why);
        }
    }

    /// Le jeu se ferme : une épreuve en cours s'arrête là, et tout ce qui se garde est confié au labo.
    pub fn close(mut self) {
        if self.sitting.is_some() {
            let _ = self.obey(GameCommand::StopBench);
            self.step(self.screen);
        }
        self.hand_over(false);
        self.record();
        self.lab.detach_game();
    }

    /// Le pont, pour qui a des images à lui remettre.
    pub fn server(&self) -> Arc<Server> {
        self.server.clone()
    }

    /// Passe cette épreuve tout de suite.
    pub fn sit(&mut self, trial: Trial) -> Result<(), GameError> {
        let Trial { bench, oracle } = trial;
        self.obey(GameCommand::StartBench { bench, oracle }).map_err(GameError::Trial)
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn is_quitting(&self) -> bool {
        self.quitting
    }
}

/// Le personnage que le réticule va peut-être toucher : le plus près de lui, s'il en est à moins de [`NEAR`].
fn nearest(view: View, feet: impl Iterator<Item = Vec3>) -> Option<usize> {
    let ahead = view.forward().with_y(0.0).normalize_or_zero();
    let gaps = feet.map(|feet| {
        let way = (feet - view.eye).with_y(0.0);
        if way.dot(ahead) > 0.0 { way.reject_from(ahead).length() } else { f32::INFINITY }
    });
    gaps.enumerate().filter(|(_, gap)| *gap < NEAR).min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(index, _)| index)
}

/// Le terrain et ses cibles, sans rien du joueur.
pub fn picture_of(sim: &Sim, now: f64) -> Picture {
    let stage = sim.settings().stage;
    let figures = sim.targets().iter().map(|target| Figure {
        agent: target.agent.clone(),
        position: target.position,
        yaw: target.yaw,
        shown: target.shown,
        pose: if stage == Stage::Showcase { Pose::Idle } else { Pose::Neutral },
        tilt: target.tilt,
        sink: target.sink,
        since_hit: target.last_hit.map(|hit| (now - hit.at) as f32),
    });
    Picture {
        now,
        view: sim.view(),
        stage,
        walls: sim.walls().to_vec(),
        figures: figures.collect(),
        hands: None,
        shots: Vec::new(),
    }
}

const TOO_EARLY: &str = "L'épreuve a commencé avant que tous les modèles soient chargés : ses premiers essais ont montré \
                         un mannequin. Recommence-la.";
const NOBODY: &str = "Aucun programme de visée n'est connecté.";

/// L'état du jeu avant la première image.
fn snapshot(sim: &Sim, view: [u32; 2], gpu: &str) -> GameSnapshot {
    GameSnapshot {
        settings: sim.settings().clone(),
        playing: false,
        view,
        vertical_fov: VERTICAL_FOV_DEGREES,
        gpu: gpu.to_owned(),
        fps: 0.0,
        stats: sim.stats(),
        bot: None,
        bench: None,
        recording: None,
        bot_addresses: Vec::new(),
    }
}
