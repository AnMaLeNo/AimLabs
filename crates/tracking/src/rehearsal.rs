//! Répéter une épreuve en temps simulé : la vraie simulation, un œil calculé à la place du détecteur, et le retard d'un
//! vrai programme. Ce qui prend deux minutes dans le jeu se joue ici en quelques secondes, sans carte graphique, et donne
//! deux fois le même résultat.

use aimlabs_bridge::{Angles, BotCommand, ImageGeometry, TimedCommand, Viewpoint, Zone};
use aimlabs_core::bench::{BenchConfig, BenchOutcome, BenchPlayer};
use aimlabs_core::control::GameCommand;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::Settings;
use aimlabs_core::shape::Shape;
use aimlabs_core::sim::{Event, Held, Pressed, Sim, Step, Target, Wall};
use glam::{Quat, Vec3};
use rand::{RngExt, SeedableRng};
use rand_pcg::Pcg64Mcg;

use crate::people::Sighting;

/// Lignes balayées pour trouver l'étendue d'un corps, celle de sa tête, et rayons par ligne.
const BODY_ROWS: u32 = 8;
const HEAD_ROWS: u32 = 5;
const COLUMNS: u32 = 24;
/// Un détecteur ne reconnaît pas quelqu'un à moins de pixels.
const SMALLEST: f32 = 6.0;

/// Ce que voit le programme, et au bout de combien de temps il répond.
#[derive(Debug, Clone, Copy)]
pub struct Conditions {
    pub image: ImageGeometry,
    /// Secondes entre deux images qu'il regarde, à un tiers près en plus ou en moins.
    pub period: f64,
    /// Secondes de l'instant que montre une image à l'arrivée de la décision prise sur elle.
    pub latency: f64,
    /// De combien l'œil se trompe, en pixels (écart type).
    pub noise: f32,
}

/// Une image, lue par l'œil.
#[derive(Debug, Clone)]
pub struct Look {
    pub frame: u64,
    pub time: f64,
    pub view: Viewpoint,
    pub people: Vec<Sighting>,
    /// Ce qui est sous le réticule.
    pub center: Option<Zone>,
    pub armed: bool,
    /// L'arme est prête à tirer.
    pub ready: bool,
}

/// Joue l'épreuve jusqu'au bout. `think` reçoit chaque image et rend les décisions du programme.
///
/// # Panics
/// Si l'épreuve ne peut pas se jouer.
pub fn rehearse(
    bench: BenchConfig,
    roster: &Roster,
    conditions: Conditions,
    mut think: impl FnMut(&Look) -> Vec<BotCommand>,
) -> BenchOutcome {
    let mut sim = Sim::new(roster.clone(), Settings::default());
    sim.set_playing(true);
    sim.bot_connected(Some("répétition"));
    sim.apply(GameCommand::StartBench { bench, player: BenchPlayer::Bot }).expect("une épreuve qui peut se jouer");

    let mut chance = Pcg64Mcg::seed_from_u64(1);
    let mut now = 0.0;
    let mut on_the_way: Vec<TimedCommand> = Vec::new();
    // Le plus souvent rien n'a bougé depuis l'image d'avant : pas besoin de regarder à nouveau.
    let mut scene = None;
    let mut seen = Vec::new();
    loop {
        now += conditions.period * chance.random_range(0.67..1.33);
        let (arrived, late) = on_the_way.into_iter().partition(|command| command.at <= now);
        on_the_way = late;
        let commands: Vec<TimedCommand> = arrived;
        let (held, pressed) = (Held::default(), Pressed::default());
        let report = sim.step(Step { now, mouse: glam::Vec2::ZERO, held, pressed, commands: &commands });
        for event in report.events {
            if let Event::BenchFinished(outcome) = event {
                return *outcome;
            }
        }
        sim.image_sent(report.frame, conditions.image);
        let view = sim.view();
        let aim = Angles { yaw: view.yaw.to_degrees(), pitch: view.pitch.to_degrees() };
        let eye = Eye { sim: &sim, roster, view: Viewpoint { image: conditions.image, aim }, from: view.eye };
        let places: Vec<_> = sim.targets().iter().map(|target| (target.position, target.yaw, target.shown)).collect();
        if scene.as_ref() != Some(&(aim, places.clone())) {
            seen = (0..places.len()).filter_map(|index| eye.look_at(index)).collect();
            scene = Some((aim, places));
        }
        let mut blur = |value: f32| value + conditions.noise * gaussian(&mut chance);
        let people = seen.iter().map(|seen: &Sighting| Sighting {
            body: seen.body.map(&mut blur),
            head: seen.head.map(|[x, y, half_width, half_height]| [blur(x), blur(y), half_width, half_height]),
            ..*seen
        });
        let look = Look {
            frame: report.frame,
            time: now,
            view: eye.view,
            people: people.collect(),
            center: report.on_target.map(|(_, zone)| zone),
            armed: sim.armed(),
            ready: sim.weapon_is_ready(),
        };
        let at = now + conditions.latency;
        on_the_way.extend(think(&look).into_iter().map(|command| TimedCommand { at, command }));
    }
}

/// Un nombre au hasard, réparti comme les erreurs de mesure : zéro en moyenne, un d'écart type.
fn gaussian(chance: &mut Pcg64Mcg) -> f32 {
    (0..12).map(|_| chance.random_range(-0.5..0.5f32)).sum()
}

/// Un œil parfait : il lance des rayons.
struct Eye<'a> {
    sim: &'a Sim,
    roster: &'a Roster,
    view: Viewpoint,
    from: Vec3,
}

impl Eye<'_> {
    /// Ce qu'on voit de cette cible dans l'image, sans ce que cachent les murs et les autres.
    fn look_at(&self, index: usize) -> Option<Sighting> {
        let target = &self.sim.targets()[index];
        if !(target.shown && target.alive) {
            return None;
        }
        let shape = self.roster.shape(&target.agent);
        let head = shape.head();
        let body = self.bounds(target, 0.0, shape.height(), 1.1 * shape.half_width())?;
        let seen = self.extent(body, BODY_ROWS, |hit| hit.0 == index)?;
        let [_, _, width, height] = seen;
        let half_head = 0.6 * head.size;
        let around = self.bounds(target, head.center.y - half_head.y, head.center.y + half_head.y, half_head.x)?;
        let head = self.extent(around, HEAD_ROWS, |hit| hit == (index, Zone::Head));
        (width.min(height) >= SMALLEST).then(|| Sighting {
            body: seen,
            head: head.map(|[x, y, width, height]| [x + width / 2.0, y + height / 2.0, width / 2.0, height / 2.0]),
            confidence: 0.95,
        })
    }

    /// Le rectangle de l'image qui contient cette tranche d'un corps : gauche, haut, droite, bas.
    fn bounds(&self, target: &Target, low: f32, high: f32, half_width: f32) -> Option<[f32; 4]> {
        let to_camera = self.view.aim.view().rotation().inverse();
        let place = |sideways: f32, height: f32| {
            let point = to_camera * (target.position + Vec3::Y * height - self.from) + Vec3::X * sideways;
            (point.z < 0.0).then(|| self.view.image.project(point))
        };
        let (from, to) = (place(-half_width, high)?, place(half_width, low)?);
        let (width, height) = (self.view.image.width as f32, self.view.image.height as f32);
        let bounds = [from.x.max(0.0), from.y.max(0.0), to.x.min(width), to.y.min(height)];
        (bounds[0] < bounds[2] && bounds[1] < bounds[3]).then_some(bounds)
    }

    /// Le rectangle (x, y, largeur, hauteur) des points où un rayon rencontre ce qu'on cherche.
    fn extent(&self, bounds: [f32; 4], rows: u32, wanted: impl Fn((usize, Zone)) -> bool) -> Option<[f32; 4]> {
        let [left, top, right, bottom] = bounds;
        let found = |x: f32, y: f32| self.met(x, y).is_some_and(&wanted);
        let step = (right - left) / COLUMNS as f32;
        let height = (bottom - top) / rows as f32;
        let mut extent: Option<[f32; 4]> = None;
        for y in (0..rows).map(|row| top + (row as f32 + 0.5) * height) {
            let mut xs = (0..=COLUMNS).map(|column| left + column as f32 * step);
            let Some(first) = xs.clone().find(|x| found(*x, y)) else { continue };
            let last = xs.rfind(|x| found(*x, y)).unwrap_or(first);
            // Entre deux rayons, le bord se cherche par moitiés.
            let edge = |inside: f32, outside: f32| {
                (0..5).fold([inside, outside], |[inside, outside], _| {
                    let middle = (inside + outside) / 2.0;
                    if found(middle, y) { [middle, outside] } else { [inside, middle] }
                })[0]
            };
            let (from, to) = (edge(first, (first - step).max(left)), edge(last, (last + step).min(right)));
            let row = [from, y - height / 2.0, to, y + height / 2.0];
            extent =
                Some(extent.map_or(row, |[left, top, right, _]| [left.min(row[0]), top, right.max(row[2]), row[3]]));
        }
        extent.map(|[left, top, right, bottom]| [left, top, right - left, bottom - top])
    }

    /// La cible que montre ce point de l'image, et quelle partie de son corps.
    fn met(&self, x: f32, y: f32) -> Option<(usize, Zone)> {
        let direction = self.view.aim.view().rotation() * self.view.image.direction(x, y).normalize();
        let wall = self.sim.walls().iter().filter_map(|wall| distance_to(wall, self.from, direction));
        let nearest_wall = wall.fold(f32::INFINITY, f32::min);
        let hits = self.sim.targets().iter().enumerate().filter(|(_, target)| target.shown && target.alive);
        hits.filter_map(|(index, target)| {
            let (distance, zone) = ray(&self.roster.shape(&target.agent), target, self.from, direction)?;
            (distance < nearest_wall).then_some((distance, (index, zone)))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, hit)| hit)
    }
}

fn ray(shape: &Shape, target: &Target, from: Vec3, direction: Vec3) -> Option<(f32, Zone)> {
    let to_local = Quat::from_rotation_y(-target.yaw);
    shape.ray(to_local * (from - target.position), to_local * direction)
}

/// À quelle distance ce rayon entre dans un mur.
fn distance_to(wall: &Wall, from: Vec3, direction: Vec3) -> Option<f32> {
    let faces = [-0.5, 0.5].map(|side| (wall.center + side * wall.size - from) / direction);
    let (enter, leave) = (faces[0].min(faces[1]).max_element(), faces[0].max(faces[1]).min_element());
    (enter <= leave && leave > 0.0).then_some(enter)
}
