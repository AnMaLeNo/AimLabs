//! L'exécuteur : il joue l'un après l'autre les essais que décrit une épreuve, et note ce qui s'y passe.
//!
//! Un essai a trois temps. On place les personnages et on attend ; au signal, la cible bouge, apparaît, ou le joueur simulé
//! se met en mouvement, et on observe ; puis on laisse un moment aux décisions qui étaient en route. Chaque balle et
//! chaque signalement appartiennent ainsi à un essai, et à un seul.

use std::fmt::Debug;
use std::sync::Arc;

use glam::Vec3;

use super::trial::{Bullet, Look, Moment, Observation, Route, Shown, Struck, Trial};
use super::{AimHeight, BenchConfig, BenchOutcome, BenchPlayer, BenchResult, Headline};
use crate::arena::Arena;
use crate::control::{BenchSnapshot, BenchStep};
use crate::frames::Frame;
use crate::motion::Motion;
use crate::pilot::{Order, Pilot, REPORT, offset};
use crate::player::{Stance, counts_to_turn};
use crate::scene::{Hit, Scene, Target};
use crate::shape::Shape;
use crate::sim::Shot;
use crate::world::World;

/// Secondes laissées au début pour que tout se stabilise.
const SETTLING: f64 = 3.0;
/// Secondes entre deux relevés de l'écart au milieu de la cible, pendant un suivi.
const SURVEY: f64 = 0.005;

/// Une épreuve : la suite des essais, et ce qu'on en retient.
pub(super) trait Program: Debug + Send + Sync {
    /// L'essai suivant. Rien : l'épreuve est finie.
    fn next(&mut self) -> Option<Trial>;
    fn record(&mut self, trial: &Trial, seen: &Observation);
    fn tally(&self) -> Tally;
    fn result(&self) -> (BenchResult, Headline);
}

/// Où en est une épreuve.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct Tally {
    pub done: u32,
    pub succeeded: u32,
    pub total: u32,
    /// Durée prévue de ce qui reste, en secondes.
    pub remaining: f64,
}

/// Ce dont une épreuve a besoin pour se jouer.
#[derive(Debug)]
pub(super) struct Script {
    pub program: Box<dyn Program>,
    /// La cible, puis l'autre personne s'il en faut une.
    pub cast: Vec<(String, Arc<Shape>)>,
    /// La main qui bouge la vue quand un essai le demande.
    pub pilot: Pilot,
    /// On ne juge que la vue : les tirs ne sont pas permis.
    pub unarmed: bool,
}

#[derive(Debug)]
pub(crate) struct Running {
    bench: BenchConfig,
    player: BenchPlayer,
    script: Script,
    /// L'arrivée de celui qui la passe.
    started_at: Option<f64>,
    phase: Phase,
    /// Fin de la phase en cours.
    until: f64,
    /// La première attente, plus longue.
    settling: bool,
    trial: Option<Trial>,
    seen: Observation,
    /// Les murs en place, ou `None` avant le premier essai.
    set: Option<Option<Arena>>,
    gesture_at: f64,
    /// Numéro du prochain envoi de la souris simulée.
    next_report: u64,
    next_survey: f64,
    /// Ce qui séparait la main de l'axe du corps à l'envoi précédent, en radians.
    axis_ahead: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Le programme n'est pas connecté, ou la personne a ouvert l'interface.
    Paused,
    Waiting,
    Watching,
    Resting,
}

impl Running {
    pub(super) fn new(bench: BenchConfig, player: BenchPlayer, mut script: Script) -> Self {
        let trial = script.program.next();
        Self {
            bench,
            player,
            script,
            started_at: None,
            phase: Phase::Paused,
            until: f64::INFINITY,
            settling: true,
            trial,
            seen: Observation::default(),
            set: None,
            gesture_at: f64::INFINITY,
            next_report: 0,
            next_survey: f64::INFINITY,
            axis_ahead: None,
        }
    }

    pub fn player(&self) -> BenchPlayer {
        self.player
    }

    pub fn unarmed(&self) -> bool {
        self.script.unarmed
    }

    /// Qui passe l'épreuve est là, ou n'y est plus. L'essai interrompu se rejoue en entier.
    pub fn attend(&mut self, present: bool, world: &mut World) {
        if present && self.phase == Phase::Paused {
            self.started_at.get_or_insert(world.now);
            self.place(SETTLING, world);
        } else if !present && self.phase != Phase::Paused {
            world.scene.targets.iter_mut().for_each(|target| target.shown = false);
            world.look();
            self.phase = Phase::Paused;
            self.until = f64::INFINITY;
            self.gesture_at = f64::INFINITY;
            self.next_survey = f64::INFINITY;
            self.script.pilot.obey(Order::Rest, world.now, world.player.view(), Vec3::ZERO);
        }
    }

    /// Le prochain instant où l'épreuve a quelque chose à faire.
    pub fn wake(&self) -> f64 {
        self.until.min(self.gesture_at).min(self.next_survey).min(self.report_at())
    }

    fn report_at(&self) -> f64 {
        if self.script.pilot.moving() { self.next_report as f64 * REPORT } else { f64::INFINITY }
    }

    /// Fait ce qui était prévu pour cet instant. Rend vrai quand l'épreuve est finie.
    pub fn run(&mut self, world: &mut World, degrees_per_count: f32) -> bool {
        let now = world.now;
        if self.report_at() <= now {
            self.move_hand(world, degrees_per_count);
        } else if self.gesture_at <= now {
            self.gesture_at = f64::INFINITY;
            if let Some((_, order)) = self.trial.as_ref().and_then(|trial| trial.gesture) {
                self.command_hand(order, world);
            }
        } else if self.next_survey <= now {
            self.next_survey += SURVEY;
            let error = offset(world.player.view(), aim_point(world)).x.to_degrees().abs();
            self.seen.errors.push((now, error));
        } else {
            match self.phase {
                Phase::Paused => {}
                Phase::Waiting => self.signal(world),
                Phase::Watching => self.stop_watching(world),
                Phase::Resting if !world.gun.ready(now) => self.until = world.gun.ready_at,
                Phase::Resting => return self.next_trial(world),
            }
        }
        false
    }

    // ------------------------------------------------------------------------------------------ le déroulé d'un essai

    /// Met les personnages et la vue en place.
    fn place(&mut self, settling: f64, world: &mut World) {
        let Some(trial) = &self.trial else { return };
        let now = world.now;
        if self.set != Some(trial.arena) {
            let targets = self.script.cast.iter().map(|(agent, shape)| Target {
                shown: false,
                mortal: false,
                ..Target::new(agent, shape.clone(), Motion::Still(Vec3::ZERO))
            });
            let walls = trial.arena.map(|arena| arena.walls()).unwrap_or_default();
            world.rebuild(Scene { walls, targets: targets.collect() });
            self.set = Some(trial.arena);
        }
        for (target, place) in world.scene.targets.iter_mut().zip([trial.before, trial.bystander]) {
            target.shown = place.is_some();
            target.motion = Motion::Still(place.unwrap_or(Vec3::ZERO));
        }
        world.gun.planned = None;
        let hand = match trial.look {
            Look::Free => Order::Rest,
            Look::Toward { yaw, pitch, hand } => {
                world.player.start(Stance::Standing, yaw, pitch);
                hand
            }
            Look::Locked { yaw, pitch } => {
                world.player.start(Stance::Locked, yaw, pitch);
                Order::Rest
            }
        };
        self.phase = Phase::Waiting;
        self.until = now + settling + trial.wait;
        self.settling = settling > 0.0;
        self.seen = Observation { placed_at: now, ..Observation::default() };
        self.axis_ahead = None;
        self.script.pilot.settle();
        self.command_hand(hand, world);
        world.look();
        self.sighted(world);
    }

    fn signal(&mut self, world: &mut World) {
        let Some(trial) = &self.trial else { return };
        let now = world.now;
        let stops: Vec<(f64, Vec3)> = match &trial.route {
            Route::Places(places) => places.iter().map(|(after, place)| (now + after, *place)).collect(),
            Route::FromReticle { degrees, distance, sideways } => {
                let view = world.player.view();
                let yaw = f64::from(view.yaw) - degrees.to_radians();
                let (sin, cos) = yaw.sin_cos();
                let ahead = Vec3::new(-sin as f32, 0.0, -cos as f32) * *distance as f32;
                let right = Vec3::new(cos as f32, 0.0, -sin as f32);
                sideways.iter().map(|(after, metres)| (now + after, ahead + right * *metres)).collect()
            }
        };
        let target = &mut world.scene.targets[0];
        if !stops.is_empty() {
            target.motion = Motion::Legs(stops);
        }
        target.shown = true;

        self.phase = Phase::Watching;
        self.until = now + trial.watch;
        self.gesture_at = trial.gesture.map_or(f64::INFINITY, |(after, _)| now + after);
        if matches!(trial.step, BenchStep::Tracking { .. }) {
            self.next_survey = now;
        }
        if self.oracle_shoots() {
            world.gun.planned = trial.perfect_shot.map(|after| now + after);
        }
        world.look();
        self.seen.signal = now;
        self.seen.angle = offset(world.player.view(), aim_point(world)).length().to_degrees();
        self.sighted(world);
    }

    fn stop_watching(&mut self, world: &mut World) {
        let Some(trial) = &self.trial else { return };
        self.phase = Phase::Resting;
        self.until = world.now + trial.rest;
        self.gesture_at = f64::INFINITY;
        self.next_survey = f64::INFINITY;
        if let Some(moment) = self.seen.on_target.last_mut() {
            moment.to = moment.to.min(world.now);
        }
        // Une cible qui traverse reste au bout de son trajet, d'où elle repartira ; les autres disparaissent.
        if !matches!(trial.look, Look::Locked { .. }) {
            world.scene.targets[0].shown = false;
            self.script.pilot.obey(Order::Rest, world.now, world.player.view(), Vec3::ZERO);
            world.look();
        }
    }

    fn next_trial(&mut self, world: &mut World) -> bool {
        if let Some(trial) = self.trial.take() {
            self.script.program.record(&trial, &self.seen);
        }
        self.trial = self.script.program.next();
        self.place(0.0, world);
        self.trial.is_none()
    }

    // ------------------------------------------------------------------------------------------ la main

    fn command_hand(&mut self, order: Order, world: &World) {
        self.script.pilot.obey(order, world.now, world.player.view(), aim_point(world));
        self.next_report = (world.now / REPORT).floor() as u64 + 1;
    }

    fn move_hand(&mut self, world: &mut World, degrees_per_count: f32) {
        self.next_report += 1;
        let target = aim_point(world);
        let counts = self.script.pilot.report(world.now, world.player.view(), target, degrees_per_count);
        world.player.turn(counts_to_turn(counts, degrees_per_count));
        world.look();

        if self.phase == Phase::Watching {
            let ahead = offset(world.player.view(), target).x - self.script.pilot.unsent().x;
            if let Some(before) = self.axis_ahead.filter(|before| before * ahead <= 0.0 && *before != ahead) {
                let part = before / (before - ahead);
                let speed = (before - ahead).abs().to_degrees() / REPORT;
                self.seen.axis.get_or_insert((world.now - REPORT * (1.0 - part), speed));
            }
            self.axis_ahead = Some(ahead);
        }
    }

    // ------------------------------------------------------------------------------------------ ce qu'on observe

    /// Ce que voit le joueur vient de changer.
    pub fn sighted(&mut self, world: &mut World) {
        let now = world.now;
        let on_target = matches!(world.sight.under, Some((0, _)));
        let was_on = self.seen.on_target.last().is_some_and(|moment| moment.to == f64::INFINITY);
        if on_target && !was_on && self.phase != Phase::Resting {
            self.seen.on_target.push(Moment { from: now, to: f64::INFINITY });
            let at_once = self.trial.as_ref().is_some_and(|trial| trial.perfect_shot.is_none());
            if self.oracle_shoots() && self.phase == Phase::Watching && at_once && self.seen.first_hit().is_none() {
                world.gun.planned = Some(now);
            }
        } else if let Some(moment) = self.seen.on_target.last_mut().filter(|_| was_on && !on_target) {
            moment.to = now;
        }
        if self.seen.seen_at.is_none() {
            let shown = world.scene.targets.first().is_some_and(|target| target.shown).then_some(now);
            self.seen.seen_at = world.sight.in_view.first().copied().unwrap_or(shown);
        }
    }

    pub fn shot(&mut self, shot: &Shot, world: &mut World) {
        if self.phase == Phase::Paused || (self.phase == Phase::Waiting && self.settling) {
            return;
        }
        let hit = match shot.hit {
            Hit::Target { index: 0, zone } => Struck::Target(zone),
            Hit::Target { .. } => Struck::SomeoneElse,
            Hit::Scenery { .. } | Hit::Nothing => Struck::Nobody,
        };
        self.seen.shots.push(Bullet { at: shot.at, hit });
        let over = self.trial.as_ref().is_some_and(|trial| trial.until_hit) && matches!(hit, Struck::Target(_));
        if over && self.phase == Phase::Watching {
            self.stop_watching(world);
        }
    }

    fn oracle_shoots(&self) -> bool {
        self.player == BenchPlayer::Oracle && !self.script.unarmed
    }

    /// Le jeu passe l'épreuve lui-même : il voit chaque image, et la signale quand il le faut.
    pub fn framed(&mut self, frame: &Frame) {
        if self.player == BenchPlayer::Oracle {
            self.image_sent(frame);
            if matches!(frame.on_target, Some((0, _))) {
                self.marked(frame, frame.at);
            }
        }
    }

    /// Une image part vers le programme. Le registre dit ce qu'elle montrait vraiment.
    pub fn image_sent(&mut self, frame: &Frame) {
        let images = &mut self.seen.images;
        let new = images.last().is_none_or(|last| last.frame < frame.id);
        if new && self.phase != Phase::Paused && frame.at >= self.seen.placed_at {
            let on_target = matches!(frame.on_target, Some((0, _)));
            images.push(Shown { frame: frame.id, at: frame.at, on_target, marked_at: None });
        }
    }

    /// Le programme signale la cible sur cette image.
    pub fn marked(&mut self, frame: &Frame, now: f64) {
        self.image_sent(frame);
        if let Ok(index) = self.seen.images.binary_search_by_key(&frame.id, |image| image.frame) {
            self.seen.images[index].marked_at.get_or_insert(now);
        }
    }

    // ------------------------------------------------------------------------------------------ ce qu'on en dit

    pub fn snapshot(&self) -> BenchSnapshot {
        let tally = self.script.program.tally();
        let step = match (self.phase, &self.trial) {
            (Phase::Paused, _) if self.player == BenchPlayer::Bot => BenchStep::WaitingForBot,
            (Phase::Paused, _) | (_, None) => BenchStep::Settling,
            (Phase::Waiting, _) if self.settling => BenchStep::Settling,
            (_, Some(trial)) => trial.step.clone(),
        };
        BenchSnapshot {
            bench: self.bench.clone(),
            progress: tally.done as f32 / tally.total.max(1) as f32,
            remaining_seconds: Some(tally.remaining as f32),
            step,
            done: tally.done,
            succeeded: tally.succeeded,
        }
    }

    /// Ce que l'épreuve a mesuré. Rien si elle est arrêtée avant son premier essai.
    pub fn outcome(&self, now: f64, interrupted: bool) -> Option<BenchOutcome> {
        let (result, headline) = self.script.program.result();
        (self.script.program.tally().done > 0).then(|| BenchOutcome {
            bench: self.bench.clone(),
            player: self.player,
            seconds: self.started_at.map_or(0.0, |started_at| now - started_at) as f32,
            result,
            headline,
            interrupted,
        })
    }
}

/// Le milieu de la poitrine de la cible : ce que vise une main.
fn aim_point(world: &World) -> Vec3 {
    let target = world.scene.targets.first();
    target.map_or(Vec3::ZERO, |target| target.to_world(target.shape.aim_point(AimHeight::Chest)))
}
