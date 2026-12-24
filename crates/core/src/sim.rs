//! La simulation : elle reçoit ce que font le joueur et le programme de visée, et dit ce qui en résulte.
//!
//! Un pas couvre le temps écoulé depuis le précédent, et tout s'y passe à son instant exact : une commande reçue au
//! milieu du pas tire avec la vue et les cibles de cet instant-là. Le découpage du temps en pas n'a donc aucun effet sur le
//! résultat, et le jeu peut faire un pas quand il veut : à chaque image, ou à chaque clic pour le dater exactement.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{Vec2, Vec3};

use crate::behavior::RecordingChunk;
use crate::bench::BenchOutcome;
use crate::bot::{BotCommand, ImageGeometry, TimedCommand, Truth};
use crate::control::{BenchSnapshot, GameCommand, Stats};
use crate::frames::Frames;
use crate::hit::Zone;
use crate::motion::Motion;
use crate::params::ParamValue;
use crate::player::{Stance, counts_to_turn};
use crate::roster::Roster;
use crate::scene::{Down, Scene};
use crate::settings::{RangeSettings, Settings, Stage};
use crate::shape::Shape;
use crate::view::angles_of;
use crate::world::World;

pub use crate::frames::Frame;
pub use crate::scene::{Hit, LastHit, Target, Wall};
pub use crate::view::View;

/// Secondes avant qu'une cible abattue ne se relève.
const RESPAWN: f64 = 3.0;

/// La vitrine : à combien de mètres sont alignés les personnages, et l'écart entre deux.
const LINE_DISTANCE: f32 = 12.0;
const LINE_SPACING: f32 = 2.0;

pub struct Sim {
    roster: Roster,
    settings: Settings,
    world: World,
    /// Le premier pas a eu lieu : l'horloge du jeu est connue.
    started: bool,
    playing: bool,
    armed: bool,
    /// Le nom du programme connecté.
    bot: Option<String>,
    commands: CommandCount,
    stats: Stats,
    frames: Frames,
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
            world: World::new(),
            started: false,
            playing: false,
            armed: false,
            bot: None,
            commands: CommandCount::default(),
            stats: Stats::default(),
            frames: Frames::default(),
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
                        self.world.scene.targets[0].motion = lap(&self.settings.range, self.world.now);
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
            GameCommand::SetControls(controls) => self.settings.controls = controls,
            GameCommand::SetDisplay(display) => self.settings.display = display,
            GameCommand::SetNetwork(network) => self.settings.network = network,
            GameCommand::SetRecording(recording) => self.settings.recording = recording,
            GameCommand::Reset => self.reset(),
            GameCommand::Arm(armed) => {
                self.armed = armed;
                self.world.gun.planned = None;
            }
            GameCommand::StartBench { .. } => {
                return Err(Refused::Invalid("Les épreuves ne sont pas encore là.".into()));
            }
            GameCommand::StopBench
            | GameCommand::Resume
            | GameCommand::Pause
            | GameCommand::Quit
            | GameCommand::SetBotParam { .. }
            | GameCommand::ResetBotParams => {}
        }
        Ok(())
    }

    /// Le joueur joue, ou l'interface est ouverte : alors il n'agit plus, mais le monde et le programme continuent.
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        self.world.gun.trigger = false;
        self.world.player.keys = Held::default();
    }

    /// Un programme de visée vient de se connecter (son nom), ou de partir (rien).
    pub fn bot_connected(&mut self, name: Option<&str>) {
        self.bot = name.map(str::to_owned);
        self.commands = CommandCount::default();
        self.world.gun.planned = None;
    }

    pub fn step(&mut self, step: Step<'_>) -> Report {
        if !self.started {
            self.started = true;
            self.world.now = step.now;
            self.set_up_stage();
        }
        let end = step.now.max(self.world.now);
        let turn = counts_to_turn(step.mouse, self.settings.controls.degrees_per_count());
        if self.playing {
            let seconds = end - self.world.now;
            if seconds > 0.0 { self.world.player.turning = turn / seconds } else { self.world.player.turn(turn) }
        }

        let mut commands = step.commands.iter().copied().peekable();
        loop {
            // Une commande datée d'avant le pas arrive en retard ; datée d'après, elle a doublé l'image.
            let command = commands.peek().map(|command| command.at.clamp(self.world.now, end));
            let planned = self.world.gun.planned.map(|at| at.max(self.world.now));
            let burst = self.world.gun.next_of_burst().map(|at| at.max(self.world.now));
            let rise = self.world.scene.targets.iter().filter_map(|target| Some(target.down?.until)).reduce(f64::min);
            let next = [command, planned, burst, rise].into_iter().flatten().fold(end, f64::min);
            if !self.world.advance(next) {
                continue;
            }
            if command == Some(next) {
                if let Some(timed) = commands.next() {
                    self.obey(timed.command);
                }
            } else if planned == Some(next) {
                self.world.gun.planned = None;
                self.shoot(Shooter::Bot);
            } else if burst == Some(next) {
                self.shoot(Shooter::Player);
            } else if rise == Some(next) {
                self.stand_up();
            } else {
                break;
            }
        }
        self.world.player.turning = glam::DVec2::ZERO;
        if self.playing {
            self.take_keys(step.held, step.pressed);
        }

        let on_target = self.world.sight.under;
        let frame = self.frames.push(self.world.now, self.world.player.view(), on_target);
        Report { frame: frame.id, on_target, events: std::mem::take(&mut self.events) }
    }

    /// Les réglages en vigueur : pendant une épreuve, le terrain, l'arme et la cible sont les siens.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Les réglages de la personne, ceux que le disque garde : une épreuve en cours n'y change rien.
    pub fn own_settings(&self) -> &Settings {
        &self.settings
    }

    /// Retient les valeurs choisies pour ce programme : elles font partie des réglages.
    pub fn keep_bot_params(&mut self, bot: &str, values: BTreeMap<String, ParamValue>) {
        self.settings.bot_params.insert(bot.to_owned(), values);
    }

    /// Ce que l'enregistreur a écrit depuis le dernier appel, à ajouter au fichier de la partie. À appeler de temps en
    /// temps (à la pause, par exemple), et avant de quitter.
    pub fn take_recording(&mut self) -> Vec<RecordingChunk> {
        Vec::new()
    }

    /// Durée de la partie en cours d'enregistrement, en secondes.
    pub fn recording_seconds(&self) -> Option<f32> {
        None
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// L'épreuve en cours.
    pub fn bench(&self) -> Option<BenchSnapshot> {
        None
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
        self.armed || self.world.player.keys.assist
    }

    pub fn commands(&self) -> CommandCount {
        self.commands
    }

    /// Ce que montrait une des dernières images : son instant, sa vue, ce qui était sous le réticule.
    pub fn frame(&self, id: u64) -> Option<&Frame> {
        self.frames.get(id)
    }

    /// À appeler quand une image part vers le programme : un point qu'il désigne s'y rapporte.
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
        }
    }

    // ------------------------------------------------------------------------------------------ le terrain

    fn set_up_stage(&mut self) {
        let now = self.world.now;
        let scene = match self.settings.stage {
            Stage::Showcase => showcase(&self.roster),
            Stage::Range | Stage::Arena => {
                let range = &self.settings.range;
                let target = Target::new(&range.target, self.roster.shape(&range.target), lap(range, now));
                Scene { walls: Vec::new(), targets: vec![target] }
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
        self.world.look();
    }

    /// Relève les cibles dont c'est l'heure.
    fn stand_up(&mut self) {
        let now = self.world.now;
        for (index, target) in self.world.scene.targets.iter_mut().enumerate() {
            if target.down.is_some_and(|down| down.until <= now) {
                target.stand_up();
                self.events.push(Event::Up { at: now, target: index });
            }
        }
        self.world.look();
    }

    // ------------------------------------------------------------------------------------------ le joueur, le programme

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
            self.shoot(Shooter::Player);
        }
        self.world.gun.trigger = held.fire && (self.world.gun.trigger || pressed.fire);
    }

    fn obey(&mut self, command: BotCommand) {
        self.commands.received += 1;
        let rules = self.settings.rules;
        let allowed = self.armed()
            && match command {
                BotCommand::Turn { .. } | BotCommand::AimAt { .. } => {
                    rules.look && self.world.player.stance != Stance::Locked
                }
                BotCommand::Fire | BotCommand::FireAt { .. } | BotCommand::HoldFire => rules.fire,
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
            BotCommand::Fire => self.shoot(Shooter::Bot),
            BotCommand::FireAt { frame, after_us } => {
                self.world.gun.planned = Some(self.frames.get(frame)?.at + f64::from(after_us) * 1e-6);
            }
            BotCommand::HoldFire => self.world.gun.planned = None,
            BotCommand::Mark { frame } => {
                self.frames.get(frame)?;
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
        let to = view.eye + view.forward() * distance;
        self.world.player.kick();
        self.stats.shots += 1;
        self.events.push(Event::Shot(Shot { at: now, by, from: view.eye, to, hit }));
        if let Hit::Target { index, zone } = hit {
            self.wound(index, zone, to);
        }
        self.world.look();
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
            target.down = Some(Down { since: now, until: now + RESPAWN });
            self.stats.kills += 1;
            self.events.push(Event::Down { at: now, target: index });
        }
    }
}

fn showcase(roster: &Roster) -> Scene {
    let left = (roster.agents.len().saturating_sub(1)) as f32 / 2.0 * LINE_SPACING;
    let targets = roster.agents.iter().enumerate().map(|(index, (agent, shape))| {
        let place = Vec3::new(index as f32 * LINE_SPACING - left, 0.0, -LINE_DISTANCE);
        Target { faces_start: false, ..Target::new(agent, shape.clone(), Motion::Still(place)) }
    });
    Scene { walls: Vec::new(), targets: targets.collect() }
}

fn lap(range: &RangeSettings, since: f64) -> Motion {
    Motion::Lap {
        path: range.path,
        size: range.size,
        speed: range.speed,
        centre: Vec3::new(0.0, 0.0, -range.distance),
        since,
    }
}
