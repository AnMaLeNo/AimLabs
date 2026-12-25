//! La simulation : elle reçoit ce que font le joueur et le programme de visée, et dit ce qui en résulte.
//!
//! Un pas couvre le temps écoulé depuis le précédent, et tout s'y passe à son instant exact : une commande reçue au
//! milieu du pas tire avec la vue et les cibles de cet instant-là. Le découpage du temps en pas n'a donc aucun effet sur le
//! résultat, et le jeu peut faire un pas quand il veut : à chaque image, ou à chaque clic pour le dater exactement.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{Vec2, Vec3};

use crate::arena::Director;
use crate::behavior::{Conditions, Recorder, RecordingChunk};
use crate::bench::{BenchConfig, BenchOutcome, BenchPlayer, CrossingSuccess, Running};
use crate::bot::{BotCommand, ImageGeometry, TimedCommand, Truth};
use crate::control::{BenchSnapshot, GameCommand, Stats};
use crate::frames::Frames;
use crate::hit::Zone;
use crate::params::ParamValue;
use crate::player::{Stance, counts_to_turn};
use crate::roster::Roster;
use crate::scene::Down;
use crate::settings::{Settings, Stage};
use crate::shape::Shape;
use crate::stage;
use crate::view::angles_of;
use crate::world::World;

pub use crate::frames::Frame;
pub use crate::scene::{Hit, LastHit, Target, Wall};
pub use crate::view::View;

/// Secondes avant qu'une cible abattue ne se relève, et dans l'arène.
const RESPAWN: f64 = 3.0;
const ARENA_RESPAWN: f64 = 1.2;

pub struct Sim {
    roster: Roster,
    settings: Settings,
    /// Pendant une épreuve, les réglages de la personne : ils reviennent à la fin.
    set_aside: Option<Settings>,
    world: World,
    /// Dans l'arène, ce qui fait jouer la cible.
    director: Option<Director>,
    bench: Option<Running>,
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

/// Ce qui s'est passé depuis le pas précédent.
#[derive(Debug, Clone, Copy)]
pub struct Step<'a> {
    /// Secondes depuis le lancement du jeu.
    pub now: f64,
    /// Points de souris reçus pendant le pas, vers la droite et vers le bas. La vue les parcourt à vitesse constante.
    pub mouse: Vec2,
    /// Les touches tenues à l'instant `now`, jusqu'au pas suivant.
    pub held: Held,
    /// Les touches enfoncées pendant le pas, même déjà relâchées. Elles comptent à l'instant `now`.
    pub pressed: Pressed,
    /// Les décisions du programme de visée, chacune à son instant de réception.
    pub commands: &'a [TimedCommand],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Held {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub sprint: bool,
    pub fire: bool,
    /// Arme le programme de visée tant qu'elle est tenue, qu'il soit armé ou non par ailleurs.
    pub assist: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pressed {
    pub fire: bool,
    pub jump: bool,
    pub reload: bool,
}

/// Ce qu'un pas a produit.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Le numéro de l'image qui montrera l'état du monde à la fin du pas.
    pub frame: u64,
    /// La cible sous le réticule à la fin du pas, et la partie du corps.
    pub on_target: Option<(usize, Zone)>,
    /// Ce qui s'est passé, dans l'ordre.
    pub events: Vec<Event>,
}

/// Ce qui fait du bruit, s'affiche ou s'enregistre. Les instants sont ceux de l'horloge du jeu.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Shot(Shot),
    /// Une cible est abattue.
    Down {
        at: f64,
        target: usize,
    },
    /// Une cible abattue se relève.
    Up {
        at: f64,
        target: usize,
    },
    /// L'arme se recharge ; elle ne tire pas pendant ce temps.
    Reload {
        at: f64,
    },
    /// Une épreuve est finie, ou a été arrêtée après avoir mesuré quelque chose.
    BenchFinished(Box<BenchOutcome>),
}

/// Une balle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shot {
    pub at: f64,
    pub by: Shooter,
    /// De l'œil…
    pub from: Vec3,
    /// … à ce qu'elle a rencontré, ou au bout de sa portée.
    pub to: Vec3,
    pub hit: Hit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shooter {
    Player,
    /// Le programme de visée, ou le jeu quand il passe lui-même une épreuve.
    Bot,
}

/// Les commandes du programme connecté.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommandCount {
    pub received: u32,
    /// Celles que les règles, l'assistance désarmée ou l'épreuve en cours ont empêchées.
    pub refused: u32,
}

/// Pourquoi une demande ne peut pas être suivie : une phrase à montrer telle quelle.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("Une épreuve est en cours : arrête-la d'abord.")]
    BenchRunning,
    #[error("{0}")]
    Invalid(String),
}

impl Sim {
    pub fn new(roster: Roster, settings: Settings) -> Self {
        let mut sim = Self {
            roster,
            settings,
            set_aside: None,
            world: World::new(),
            director: None,
            bench: None,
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
            GameCommand::Arm(armed) => {
                self.armed = armed;
                self.world.gun.planned = None;
            }
            GameCommand::StartBench { bench, oracle } => self.start_bench(bench, oracle)?,
            GameCommand::StopBench => self.end_bench(true),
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
        self.playing = playing;
        self.world.gun.trigger = false;
        self.world.player.keys = Held::default();
        self.button = false;
        self.call_roll();
        self.follow_recording();
    }

    /// Un programme de visée vient de se connecter (son nom), ou de partir (rien). Une épreuve qu'il passait s'arrête.
    pub fn bot_connected(&mut self, name: Option<&str>) {
        let was_there = self.bot.is_some();
        self.bot = name.map(str::to_owned);
        self.commands = CommandCount::default();
        self.world.gun.planned = None;
        if was_there && self.bench.as_ref().is_some_and(|bench| bench.player() == BenchPlayer::Bot) {
            self.end_bench(true);
        }
        self.call_roll();
        self.follow_recording();
    }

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
            self.world.advance(next);
            if self.world.now < next {
                continue;
            }

            if bench.is_some_and(|at| at <= next) {
                let bench = self.bench.as_mut();
                if bench.is_some_and(|bench| bench.run(&mut self.world, degrees_per_count)) {
                    self.end_bench(false);
                }
            } else if command == Some(next) {
                if let Some(timed) = commands.next() {
                    self.obey(timed.command);
                }
            } else if planned == Some(next) {
                self.world.gun.planned = None;
                self.click();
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
        self.world.player.turning = glam::DVec2::ZERO;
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

    /// Ce que l'enregistreur a écrit depuis le dernier appel, à ajouter au fichier de la partie. À appeler de temps en
    /// temps (à la pause, par exemple), et avant de quitter.
    pub fn take_recording(&mut self) -> Vec<RecordingChunk> {
        self.recorder.take()
    }

    /// Temps joué dans la partie en cours d'enregistrement, en secondes.
    pub fn recording_seconds(&self) -> Option<f32> {
        self.recorder.seconds(self.world.now)
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// L'épreuve en cours.
    pub fn bench(&self) -> Option<BenchSnapshot> {
        self.bench.as_ref().map(Running::snapshot)
    }

    pub fn view(&self) -> View {
        self.world.player.view()
    }

    /// Les cibles du terrain. Un indice désigne la même tant que [`Sim::stage_revision`] ne change pas.
    pub fn targets(&self) -> &[Target] {
        &self.world.scene.targets
    }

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

    pub fn commands(&self) -> CommandCount {
        self.commands
    }

    /// Ce que montrait une des dernières images : son instant, sa vue, ce qui était sous le réticule.
    pub fn frame(&self, id: u64) -> Option<&Frame> {
        self.frames.get(id)
    }

    /// À appeler quand une image part vers le programme : un point qu'il y désigne et une cible qu'il y signale se jugent
    /// d'après elle.
    pub fn image_sent(&mut self, frame: u64, image: ImageGeometry) {
        if let Some(frame) = self.frames.get_mut(frame) {
            frame.image = Some(image);
            if let Some(bench) = &mut self.bench {
                bench.image_sent(frame);
            }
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
        self.stats = Stats::default();
    }

    fn reset(&mut self) {
        self.stats = Stats::default();
        for target in &mut self.world.scene.targets {
            target.stand_up();
        }
        if let Some(director) = &mut self.director {
            director.target_up(self.world.now);
        }
        self.world.look();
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

    // ------------------------------------------------------------------------------------------ les épreuves

    fn start_bench(&mut self, bench: BenchConfig, oracle: bool) -> Result<(), Refused> {
        bench.check().map_err(Refused::Invalid)?;
        // Tirer sans viser est l'affaire d'un programme : on l'attend. Viser, une personne le fait aussi bien.
        let player = match bench {
            _ if oracle => BenchPlayer::Oracle,
            BenchConfig::Aim(_) if self.bot.is_none() => BenchPlayer::Human,
            _ => BenchPlayer::Bot,
        };
        let rules = self.settings.rules;
        let (aims, fires) = match &bench {
            BenchConfig::Crossing(config) => (false, config.success != CrossingSuccess::Seen),
            BenchConfig::Situations(_) => (false, true),
            BenchConfig::Aim(_) => (true, true),
        };
        if player == BenchPlayer::Bot && ((aims && !rules.look) || (fires && !rules.fire)) {
            let forbidden = if fires && !rules.fire { "tirer" } else { "tourner la vue" };
            let message = format!("Les règles interdisent au programme de {forbidden} : cette épreuve le lui demande.");
            return Err(Refused::Invalid(message));
        }

        self.set_aside = Some(self.settings.clone());
        self.settings.loadout.weapon = bench.weapon().to_owned();
        if matches!(bench, BenchConfig::Situations(_)) {
            self.settings.stage = Stage::Arena;
            self.settings.arena.target = bench.target().to_owned();
        } else {
            self.settings.stage = Stage::Range;
            self.settings.range.target = bench.target().to_owned();
        }
        self.director = None;
        self.stats = Stats::default();
        self.world.player.start(Stance::Standing, 0.0, 0.0);
        self.world.gun.take(self.roster.weapon(bench.weapon()), self.world.now);
        self.bench = Some(Running::prepare(bench, player, &self.roster, self.world.now));
        self.call_roll();
        Ok(())
    }

    fn end_bench(&mut self, interrupted: bool) {
        let Some(bench) = self.bench.take() else { return };
        let outcome = bench.outcome(self.world.now, interrupted);
        self.events.extend(outcome.map(|outcome| Event::BenchFinished(Box::new(outcome))));
        if let Some(settings) = self.set_aside.take() {
            self.settings = settings;
        }
        self.world.gun.take(self.roster.weapon(&self.settings.loadout.weapon), self.world.now);
        self.set_up_stage();
        self.follow_recording();
    }

    /// Dit à l'épreuve si celui qui la passe est là.
    fn call_roll(&mut self) {
        if let Some(bench) = &mut self.bench {
            let present = match bench.player() {
                BenchPlayer::Human => self.playing,
                BenchPlayer::Bot => self.bot.is_some(),
                BenchPlayer::Oracle => true,
            };
            bench.attend(self.started && present, &mut self.world);
        }
    }

    // ------------------------------------------------------------------------------------------ le joueur, le programme

    /// La souris et le clavier agissent : on joue, et aucune épreuve n'est aux mains de quelqu'un d'autre.
    fn hand_is_free(&self) -> bool {
        self.playing && self.bench.as_ref().is_none_or(|bench| bench.player() == BenchPlayer::Human)
    }

    /// L'état des touches à la fin du pas. Un bouton de tir déjà enfoncé quand la partie reprend ne tire pas : il faut
    /// un appui.
    fn take_keys(&mut self, held: Held, pressed: Pressed) {
        let now = self.world.now;
        self.world.player.keys = held;
        if pressed.jump {
            self.world.player.jump();
        }
        if pressed.reload && self.world.gun.reload(now) {
            self.events.push(Event::Reload { at: now });
        }
        if pressed.fire {
            self.recorder.press(Shooter::Player, &self.world);
            self.shoot(Shooter::Player);
        }
        if (self.button || pressed.fire) && !held.fire {
            self.recorder.release(Shooter::Player, now);
        }
        self.button = held.fire;
        self.world.gun.trigger = held.fire && (self.world.gun.trigger || pressed.fire);
    }

    /// Le programme tire : un appui aussitôt relâché.
    fn click(&mut self) {
        self.recorder.press(Shooter::Bot, &self.world);
        self.shoot(Shooter::Bot);
        self.recorder.release(Shooter::Bot, self.world.now);
    }

    fn obey(&mut self, command: BotCommand) {
        self.commands.received += 1;
        let rules = self.settings.rules;
        let allowed = self.armed()
            && match command {
                BotCommand::Turn { .. } | BotCommand::AimAt { .. } => {
                    rules.look && self.world.player.stance != Stance::Locked
                }
                BotCommand::Fire | BotCommand::FireAt { .. } | BotCommand::HoldFire => {
                    rules.fire && !self.bench.as_ref().is_some_and(Running::unarmed)
                }
                BotCommand::Mark { .. } => true,
            };
        if !allowed || self.carry_out(command).is_none() {
            self.commands.refused += 1;
        }
    }

    /// Rien si la commande cite une image que le registre n'a plus, ou dont il ne sait pas comment elle a été livrée.
    fn carry_out(&mut self, command: BotCommand) -> Option<()> {
        match command {
            BotCommand::Turn { right, up } => {
                let turn = glam::DVec2::new(f64::from(-right), f64::from(up)) * std::f64::consts::PI / 180.0;
                self.world.player.turn(turn);
                self.world.look();
            }
            BotCommand::AimAt { frame, x, y } => {
                let frame = self.frames.get(frame)?;
                let (yaw, pitch) = angles_of(frame.view.rotation() * frame.image?.direction(x, y));
                self.world.player.look(f64::from(yaw), f64::from(pitch));
                self.world.look();
            }
            BotCommand::Fire => self.click(),
            BotCommand::FireAt { frame, after_us } => {
                self.world.gun.planned = Some(self.frames.get(frame)?.at + f64::from(after_us) * 1e-6);
            }
            BotCommand::HoldFire => self.world.gun.planned = None,
            BotCommand::Mark { frame } => {
                let frame = self.frames.get(frame)?;
                if let Some(bench) = &mut self.bench {
                    bench.marked(frame, self.world.now);
                }
            }
        }
        Some(())
    }

    /// Une balle, si l'arme est prête. Une demande qui tombe pendant le réarmement est perdue, au lieu d'attendre : la
    /// balle partirait à un instant que personne n'a choisi, quand la cible n'est peut-être plus là. Qui veut tirer dès
    /// que possible redemande à l'image suivante, ou prévoit l'instant.
    fn shoot(&mut self, by: Shooter) {
        let now = self.world.now;
        if !self.world.gun.ready(now) {
            return;
        }
        self.world.gun.fired(now);
        let view = self.view();
        let (distance, hit) = self.world.scene.trace(view.eye, view.forward());
        let shot = Shot { at: now, by, from: view.eye, to: view.eye + view.forward() * distance, hit };
        self.world.player.kick();
        self.stats.shots += 1;
        self.events.push(Event::Shot(shot));
        self.recorder.shot(&shot);
        if let Hit::Target { index, zone } = hit {
            self.wound(index, zone, shot.to);
        }
        self.world.look();
        if let Some(bench) = &mut self.bench {
            bench.shot(&shot, &mut self.world);
        }
    }

    fn wound(&mut self, index: usize, zone: Zone, point: Vec3) {
        let now = self.world.now;
        self.stats.hits += 1;
        self.stats.headshots += u32::from(zone == Zone::Head);
        let target = &mut self.world.scene.targets[index];
        target.last_hit = Some(LastHit { at: now, zone, point });
        if !target.mortal {
            return;
        }
        target.health = (target.health - zone.damage()).max(0);
        if target.health == 0 {
            target.alive = false;
            let respawn = if self.settings.stage == Stage::Arena { ARENA_RESPAWN } else { RESPAWN };
            target.down = Some(Down { since: now, until: now + respawn });
            self.stats.kills += 1;
            self.events.push(Event::Down { at: now, target: index });
            if let Some(director) = &mut self.director {
                director.target_down(now);
            }
        }
    }
}
