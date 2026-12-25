//! La simulation : elle reçoit ce que font le joueur et le programme de visée, et dit ce qui en résulte.
//!
//! Un pas couvre le temps écoulé depuis le précédent, et tout s'y passe à son instant exact : une commande reçue au
//! milieu du pas tire avec la vue et les cibles de cet instant-là. Le découpage du temps en pas n'a donc aucun effet sur le
//! résultat, et le jeu peut faire un pas quand il veut : à chaque image, ou à chaque clic pour le dater exactement.
//!
//! ```
//! use aimlabs_core::roster::Roster;
//! use aimlabs_core::settings::Settings;
//! use aimlabs_core::sim::{Event, Held, Pressed, Sim, Step};
//! use glam::Vec2;
//!
//! let mut sim = Sim::new(Roster::default(), Settings::default());
//! sim.set_playing(true);
//! for image in 1..=100 {
//!     let report = sim.step(Step {
//!         now: f64::from(image) / 240.0,
//!         mouse: Vec2::new(0.5, 0.0),
//!         held: Held { forward: true, ..Held::default() },
//!         pressed: Pressed { fire: image == 50, ..Pressed::default() },
//!         commands: &[],
//!     });
//!     // Dessiner `sim.view()`, `sim.targets()`, `sim.walls()` donne l'image numéro `report.frame`.
//!     for event in &report.events {
//!         assert!(matches!(event, Event::Shot(_)));
//!     }
//! }
//! assert_eq!(sim.stats().shots, 1);
//! ```

mod acting;
mod benching;
mod types;

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::DVec2;

use crate::arena::Director;
use crate::behavior::{Conditions, Recorder, RecordingChunk};
use crate::bench::{BenchPlayer, Interruption, Running};
use crate::bot::{ImageGeometry, Truth};
use crate::control::{BenchSnapshot, GameCommand, Stats};
use crate::frames::Frames;
use crate::params::ParamValue;
use crate::player::{Stance, counts_to_turn};
use crate::roster::Roster;
use crate::settings::{Settings, Stage, WindowPlace};
use crate::shape::Shape;
use crate::stage;
use crate::world::World;

pub use crate::frames::Frame;
pub use crate::scene::{Hit, LastHit, Target, Wall};
pub use crate::view::View;
pub use types::*;

/// Secondes avant qu'une cible abattue ne se relève, et dans l'arène.
const RESPAWN: f64 = 3.0;
const ARENA_RESPAWN: f64 = 1.2;

/// La partie : le terrain, le joueur, le programme de visée, l'épreuve en cours. Tout ce que le jeu montre vient d'ici.
pub struct Sim {
    roster: Roster,
    settings: Settings,
    /// Pendant une épreuve, les réglages de la personne : ils reviennent à la fin.
    set_aside: Option<Settings>,
    world: World,
    /// Dans l'arène, ce qui fait jouer la cible.
    director: Option<Director>,
    bench: Option<Running>,
    /// Une épreuve ne commence pas encore : ses modèles se chargent.
    held: bool,
    /// Le premier pas a eu lieu : l'horloge du jeu est connue.
    started: bool,
    playing: bool,
    armed: bool,
    /// Le nom du programme connecté.
    bot: Option<String>,
    commands: CommandCount,
    stats: Stats,
    frames: Frames,
    recorder: Recorder,
    /// Le bouton de tir est enfoncé, que l'arme soit prête ou non : ce que l'enregistreur note.
    button: bool,
    events: Vec<Event>,
}

impl Sim {
    /// Prépare le terrain que demandent les réglages. L'interface est ouverte : le joueur n'agit qu'après
    /// [`Sim::set_playing`].
    pub fn new(roster: Roster, settings: Settings) -> Self {
        let mut sim = Self {
            roster,
            settings,
            set_aside: None,
            world: World::new(),
            director: None,
            bench: None,
            held: false,
            started: false,
            playing: false,
            armed: false,
            bot: None,
            commands: CommandCount::default(),
            stats: Stats::default(),
            frames: Frames::default(),
            recorder: Recorder::default(),
            button: false,
            events: Vec::new(),
        };
        sim.world.gun.weapon = sim.roster.weapon(&sim.settings.loadout.weapon);
        sim.set_up_stage();
        sim
    }

    /// Suit une demande de l'interface. Celles qui ne concernent que le jeu (reprendre, quitter, réglages d'un
    /// programme) sont acceptées sans effet.
    pub fn apply(&mut self, command: GameCommand) -> Result<(), Refused> {
        match command {
            GameCommand::SetStage(_)
            | GameCommand::SetRange(_)
            | GameCommand::SetArena(_)
            | GameCommand::SetLoadout(_)
            | GameCommand::SetRules(_)
            | GameCommand::Reset
            | GameCommand::Arm(_)
            | GameCommand::StartBench { .. }
                if self.bench.is_some() =>
            {
                return Err(Refused::BenchRunning);
            }
            GameCommand::SetStage(stage) => {
                if self.settings.stage != stage {
                    self.settings.stage = stage;
                    self.set_up_stage();
                }
            }
            GameCommand::SetRange(range) => {
                let same_target = self.settings.range.target == range.target;
                self.settings.range = range;
                if self.settings.stage == Stage::Range {
                    if same_target {
                        self.world.scene.targets[0].motion = stage::lap(&self.settings.range, self.world.now);
                        self.world.look();
                    } else {
                        self.set_up_stage();
                    }
                }
            }
            GameCommand::SetArena(arena) => {
                self.settings.arena = arena;
                if self.settings.stage == Stage::Arena {
                    self.set_up_stage();
                }
            }
            GameCommand::SetLoadout(loadout) => {
                if self.settings.loadout.weapon != loadout.weapon {
                    self.world.gun.take(self.roster.weapon(&loadout.weapon), self.world.now);
                }
                self.settings.loadout = loadout;
            }
            GameCommand::SetRules(rules) => self.settings.rules = rules,
            GameCommand::SetControls(controls) => self.change(|settings| settings.controls = controls.clone()),
            GameCommand::SetDisplay(display) => self.change(|settings| settings.display = display.clone()),
            GameCommand::SetNetwork(network) => self.change(|settings| settings.network = network.clone()),
            GameCommand::SetRecording(recording) => self.change(|settings| settings.recording = recording),
            GameCommand::Reset => self.reset(),
            GameCommand::Arm(armed) => self.armed = armed,
            GameCommand::StartBench { bench, player } => self.start_bench(bench, player)?,
            GameCommand::StopBench => self.end_bench(Some(Interruption::Stopped)),
            GameCommand::Resume
            | GameCommand::Pause
            | GameCommand::Quit
            | GameCommand::SetBotParam { .. }
            | GameCommand::ResetBotParams => {}
        }
        self.follow_recording();
        Ok(())
    }

    /// Le joueur joue, ou l'interface est ouverte : alors il n'agit plus, mais le monde et le programme continuent.
    pub fn set_playing(&mut self, playing: bool) {
        if playing == self.playing {
            return;
        }
        self.playing = playing;
        self.world.gun.trigger = false;
        self.world.player.keys = Held::default();
        self.button = false;
        self.call_roll();
        self.follow_recording();
    }

    /// Un programme de visée vient de se connecter (son nom), ou de partir (rien). Une épreuve qu'il passait s'arrête.
    pub fn bot_connected(&mut self, name: Option<&str>) {
        if name == self.bot.as_deref() {
            return;
        }
        let left = std::mem::replace(&mut self.bot, name.map(str::to_owned));
        self.commands = CommandCount::default();
        self.world.gun.planned = None;
        if let Some(name) = left.filter(|_| self.bench.as_ref().is_some_and(|bench| bench.player() == BenchPlayer::Bot))
        {
            self.end_bench(Some(Interruption::BotLeft { name }));
        }
        self.call_roll();
        self.follow_recording();
    }

    /// Avance jusqu'à `step.now`. À appeler à chaque image, avec tout ce qui est arrivé depuis la précédente.
    pub fn step(&mut self, step: Step<'_>) -> Report {
        if !self.started {
            self.started = true;
            self.world.now = step.now;
            if self.bench.is_some() {
                self.call_roll()
            } else {
                self.set_up_stage()
            }
            self.follow_recording();
        }
        let end = step.now.max(self.world.now);
        let degrees_per_count = self.settings.controls.degrees_per_count();
        if self.hand_is_free() {
            let turn = counts_to_turn(step.mouse, degrees_per_count);
            let seconds = end - self.world.now;
            if seconds > 0.0 { self.world.player.turning = turn / seconds } else { self.world.player.turn(turn) }
        }

        let mut commands = step.commands.iter().copied().peekable();
        loop {
            if self.world.take_change() {
                self.recorder.sighted(&self.world);
                if let Some(bench) = &mut self.bench {
                    bench.sighted(&mut self.world);
                }
            }
            // Une commande datée d'avant le pas arrive en retard ; datée d'après, elle a doublé l'image.
            let now = self.world.now;
            let command = commands.peek().map(|command| command.at.clamp(now, end));
            let planned = self.world.gun.planned.map(|at| at.max(now));
            let burst = self.world.gun.next_of_burst().map(|at| at.max(now));
            let rise = self.world.scene.targets.iter().filter_map(|target| Some(target.down?.until)).reduce(f64::min);
            let cue = self.director.as_ref().and_then(Director::wake);
            let bench = self.bench.as_ref().map(Running::wake);
            let next = [command, planned, burst, rise, cue, bench].into_iter().flatten().fold(end, f64::min);
            if !self.world.advance(next) {
                continue;
            }

            // Un tir prévu passe avant tout ce qui arrive au même instant : la main du joueur simulé, qui bouge une fois par
            // milliseconde, lui prendrait la cible.
            if planned == Some(next) {
                self.fire_as_planned();
            } else if bench.is_some_and(|at| at <= next) {
                let bench = self.bench.as_mut();
                if bench.is_some_and(|bench| bench.run(&mut self.world)) {
                    self.end_bench(None);
                }
            } else if command == Some(next) {
                if let Some(timed) = commands.next() {
                    self.obey(timed.command);
                }
            } else if burst == Some(next) {
                self.shoot(Shooter::Player);
            } else if rise.is_some_and(|at| at <= next) {
                self.stand_up();
            } else if cue.is_some_and(|at| at <= next) {
                if let Some(director) = &mut self.director {
                    director.run(self.world.now, &mut self.world.scene.targets[0]);
                    self.world.look();
                }
            } else {
                break;
            }
        }
        self.world.player.turning = DVec2::ZERO;
        if self.hand_is_free() {
            self.take_keys(step.held, step.pressed);
            self.recorder.look(&self.world, step.mouse);
        }

        let on_target = self.world.sight.under;
        let frame = self.frames.push(self.world.now, self.world.player.view(), on_target);
        if let Some(bench) = &mut self.bench {
            bench.framed(&frame);
        }
        Report { frame: frame.id, on_target, events: std::mem::take(&mut self.events) }
    }

    /// Les réglages en vigueur : pendant une épreuve, le terrain, l'arme et la cible sont les siens.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Les réglages de la personne, ceux que le disque garde : une épreuve en cours n'y change rien.
    pub fn own_settings(&self) -> &Settings {
        self.set_aside.as_ref().unwrap_or(&self.settings)
    }

    /// Retient les valeurs choisies pour ce programme : elles font partie des réglages.
    pub fn keep_bot_params(&mut self, bot: &str, values: BTreeMap<String, ParamValue>) {
        self.change(|settings| {
            settings.bot_params.insert(bot.to_owned(), values.clone());
        });
    }

    /// Retient où est la fenêtre du jeu : elle s'y rouvrira.
    pub fn keep_window(&mut self, window: WindowPlace) {
        self.change(|settings| settings.window = Some(window));
    }

    /// Ce que l'enregistreur a écrit depuis le dernier appel, à ajouter au fichier de la partie. À appeler de temps en
    /// temps (à la pause, par exemple), et avant de quitter.
    pub fn take_recording(&mut self) -> Vec<RecordingChunk> {
        self.recorder.take()
    }

    /// Temps joué dans la partie en cours d'enregistrement, en secondes.
    pub fn recording_seconds(&self) -> Option<f32> {
        self.recorder.seconds(self.world.now)
    }

    /// Les compteurs, depuis la dernière remise à zéro ou le dernier changement de terrain.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// L'épreuve en cours.
    pub fn bench(&self) -> Option<BenchSnapshot> {
        self.bench.as_ref().map(Running::snapshot)
    }

    /// Ce que montre l'image de l'état présent : l'œil et son orientation.
    pub fn view(&self) -> View {
        self.world.player.view()
    }

    /// Les cibles du terrain. Un indice désigne la même tant que [`Sim::stage_revision`] ne change pas.
    pub fn targets(&self) -> &[Target] {
        &self.world.scene.targets
    }

    /// Les murs du terrain. Il n'y en a que dans l'arène.
    pub fn walls(&self) -> &[Wall] {
        &self.world.scene.walls
    }

    /// Change quand les murs ou les cibles sont refaits : le rendu les recrée.
    pub fn stage_revision(&self) -> u64 {
        self.world.revision
    }

    /// Le programme de visée peut agir.
    pub fn armed(&self) -> bool {
        match &self.bench {
            Some(bench) => bench.player() == BenchPlayer::Bot,
            None => self.armed || self.world.player.keys.assist,
        }
    }

    /// L'arme tirerait : elle n'est ni en train de se réarmer, ni de se recharger.
    pub fn weapon_is_ready(&self) -> bool {
        self.world.gun.ready(self.world.now)
    }

    /// Combien de commandes le programme connecté a envoyées, et combien n'ont rien fait.
    pub fn commands(&self) -> CommandCount {
        self.commands
    }

    /// Ce que montrait une des dernières images : son instant, sa vue, ce qui était sous le réticule.
    pub fn frame(&self, id: u64) -> Option<&Frame> {
        self.frames.get(id)
    }

    /// À appeler quand une image se prépare pour le programme, avec sa géométrie : un point qu'il y désignera
    /// ([`BotCommand::AimAt`](crate::bot::BotCommand::AimAt)) s'y rapporte.
    pub fn image_sent(&mut self, frame: u64, image: ImageGeometry) {
        if let Some(frame) = self.frames.get_mut(frame) {
            frame.image = Some(image);
        }
    }

    /// Où sont les cibles sur une image de l'état présent.
    pub fn truth(&self, image: ImageGeometry) -> Truth {
        self.world.scene.truth(self.view(), image)
    }

    /// Largeur de l'écran divisée par sa hauteur : une cible hors de l'écran n'est pas en vue. 16/9 par défaut.
    pub fn set_aspect(&mut self, aspect: f32) {
        self.world.set_aspect(aspect);
    }

    /// Donne à une cible une nouvelle forme, celle de la pose où elle est dessinée.
    pub fn set_shape(&mut self, target: usize, shape: Arc<Shape>) {
        if let Some(target) = self.world.scene.targets.get_mut(target) {
            target.shape = shape;
            self.world.look();
        }
    }

    /// Dit à l'enregistreur s'il doit noter, et dans quelles conditions on joue. Une épreuve n'est pas une partie.
    fn follow_recording(&mut self) {
        let recording = self.settings.recording && self.started && self.bench.is_none();
        let conditions = recording.then(|| Conditions {
            stage: self.settings.stage,
            weapon: self.settings.loadout.weapon.clone(),
            automatic: self.world.gun.weapon.automatic,
            bot: self.bot.clone(),
            degrees_per_count: self.settings.controls.degrees_per_count(),
        });
        self.recorder.follow(conditions, self.playing, &self.world);
    }

    // ------------------------------------------------------------------------------------------ le terrain

    /// Change un réglage qui ne touche pas à la partie : pendant une épreuve aussi, et pour de bon.
    fn change(&mut self, edit: impl Fn(&mut Settings)) {
        edit(&mut self.settings);
        if let Some(settings) = &mut self.set_aside {
            edit(settings);
        }
    }

    /// Refait le terrain et ramène le joueur au départ.
    fn set_up_stage(&mut self) {
        let now = self.world.now;
        self.director = None;
        let scene = match self.settings.stage {
            Stage::Showcase => stage::showcase(&self.roster),
            Stage::Range => stage::range(&self.roster, &self.settings.range, now),
            Stage::Arena => {
                let settings = &self.settings.arena;
                let (scene, arena) = stage::arena(&self.roster, settings);
                // Sans graine choisie, l'instant en est une : il n'est jamais deux fois le même au milliardième près.
                let seed = settings.seed.map_or(now.to_bits(), u64::from);
                self.director = Some(Director::new(arena, &settings.acts, seed, now));
                scene
            }
        };
        self.world.player.start(Stance::Free, 0.0, 0.0);
        self.world.rebuild(scene);
        self.recorder.cut(&self.world);
        self.stats = Stats::default();
    }

    fn reset(&mut self) {
        self.stats = Stats::default();
        self.world.player.start(Stance::Free, 0.0, 0.0);
        for target in &mut self.world.scene.targets {
            target.stand_up();
        }
        if let Some(director) = &mut self.director {
            director.target_up(self.world.now);
        }
        self.world.look();
        self.recorder.cut(&self.world);
    }

    /// Relève les cibles dont c'est l'heure.
    fn stand_up(&mut self) {
        let now = self.world.now;
        for (index, target) in self.world.scene.targets.iter_mut().enumerate() {
            if target.down.is_some_and(|down| down.until <= now) {
                target.stand_up();
                self.events.push(Event::Up { at: now, target: index });
                if let Some(director) = &mut self.director {
                    director.target_up(now);
                }
            }
        }
        self.world.look();
    }
}
