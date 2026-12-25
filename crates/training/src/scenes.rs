//! Les scènes dont le détecteur apprend, et celles où on le juge. Elles sont tirées au sort, mais un même numéro donne
//! toujours la même.
//!
//! L'arène et la vitrine viennent de la simulation elle-même : si le jeu déplace un mur, les leçons suivent.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use aimlabs_assets::Catalog;
use aimlabs_assets::catalog::Held;
use aimlabs_core::roster::Roster;
use aimlabs_core::settings::{Settings, Stage};
use aimlabs_core::sim::{Sim, Wall};
use aimlabs_core::view::{angles_of, focal};
use aimlabs_scene::{Figure, Gesture, Hands, Look, Pose, StudioScene};
use glam::{Quat, Vec2, Vec3};
use rand::RngExt;
use rand::seq::IndexedRandom;
use rand_pcg::Pcg32;

/// Le nombre de lignes des écrans : ceux du commerce, puis ce qu'il en reste quand un programme de visée demande au jeu de
/// réduire son image, deux ou trois fois d'ordinaire. Une image réduite n'est pas tout à fait celle d'un écran moins fin, mais
/// un modèle s'y trompe autant sur l'une que sur l'autre.
const SCREENS: [f32; 2] = [720.0, 2160.0];
const REDUCED: [f32; 2] = [240.0, 1080.0];
/// À quelles distances de l'œil on apprend à voir quelqu'un, en mètres.
const NEAREST: f32 = 2.5;
const FARTHEST: f32 = 110.0;
/// Le milieu d'une tête et le sommet d'un crâne, à peu près, en mètres au-dessus des pieds.
const HEAD: f32 = 1.86;
const TALL: f32 = 2.0;
/// Une cible abattue qui penche plus que cela, en radians, ne passe plus pour quelqu'un debout.
const FALLEN: f32 = 0.35;
/// De combien une cible abattue s'enfonce dans le sol, en mètres.
const SINK: f32 = 0.6;

/// Les suites de tirages : une image d'examen ne ressemble à aucune leçon.
const LESSONS: u64 = 1;
const EXAMS: u64 = 2;
const DESERTED: u64 = 3;

/// Ce que les scènes peuvent montrer.
pub struct World {
    agents: Vec<String>,
    /// Les armes qui se tiennent, et leurs gestes.
    weapons: Vec<(String, Held)>,
    /// La hauteur des yeux du joueur.
    eyes: f32,
    /// Les murs de l'arène et, plus loin, la ligne où marche la cible : à combien de mètres du départ.
    walls: Vec<Wall>,
    lane: f32,
    /// Où sont les personnages dans la vitrine.
    showcase: Vec<Figure>,
}

/// Où se passe un examen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Le stand : la cible est à découvert.
    Range,
    /// L'arène : elle dépasse d'un mur.
    Arena,
}

/// Un terrain et ceux qui y sont, avant de savoir où regarde le joueur.
#[derive(Default)]
struct Set {
    eye: Vec3,
    walls: Vec<Wall>,
    people: Vec<Figure>,
    /// Le numéro de celui que le joueur vise.
    subject: usize,
}

/// Cette cible a été abattue : une balle ne la touche plus, et le détecteur ne doit plus la voir.
pub(crate) fn is_down(figure: &Figure) -> bool {
    figure.tilt > FALLEN
}

impl World {
    pub fn new(catalog: &Catalog) -> Self {
        let agents: Vec<String> = catalog.agents.keys().cloned().collect();
        let held = catalog.weapons.iter().filter_map(|(weapon, known)| Some((weapon.clone(), known.held.clone()?)));
        // Leur forme ne compte pas : on ne tire sur personne.
        let shape = Roster::default().shape("");
        let roster =
            Roster { agents: agents.iter().map(|agent| (agent.clone(), shape.clone())).collect(), ..Roster::default() };
        let game = |stage| Sim::new(roster.clone(), Settings { stage, ..Settings::default() });
        let (arena, showcase) = (game(Stage::Arena), game(Stage::Showcase));
        let standing = |target: &aimlabs_core::sim::Target| Figure {
            pose: Pose::Idle,
            ..standing(target.agent.clone(), target.position, target.yaw)
        };
        Self {
            weapons: held.collect(),
            agents,
            eyes: arena.view().eye.y,
            walls: arena.walls().to_vec(),
            lane: -arena.targets()[0].position.z,
            showcase: showcase.targets().iter().map(standing).collect(),
        }
    }

    /// Tout ce que le jeu peut montrer sur un carré de `side` pixels pris n'importe où sur l'écran, et de quoi ne pas s'y
    /// perdre : des gens de toutes les tailles, entiers, cachés en partie ou coupés par le bord, sous toutes les lumières, et
    /// souvent personne ; les mains du joueur, qui n'en sont pas.
    pub fn lesson(&self, number: u64, side: u32) -> StudioScene {
        let dice = &mut Dice(Pcg32::new(number, LESSONS));
        let distance = dice.spread(NEAREST, FARTHEST);
        let mut set = match dice.below(20) {
            0..6 => self.range(dice, distance, 1.0),
            6..12 => self.arena(dice, distance.max(4.0), 1.0),
            12 => self.showcase(dice),
            _ => self.crowd(dice, distance),
        };
        if dice.chance(0.1) {
            set.people.clear();
        }
        for person in &mut set.people {
            dice.hurt(person);
        }
        let [from, to] = if dice.chance(0.5) { REDUCED } else { SCREENS };
        let lines = dice.spread(from, to) as u32;
        let focal = focal(lines);
        // Un programme de visée peut demander tout l'écran, et pas seulement les abords du réticule.
        let center = if dice.chance(0.5) { Vec2::ZERO } else { dice.place_on_screen(lines, side) };
        // Quelqu'un est près du milieu de l'image, ou bien, comme quand on joue, près du réticule, où qu'il soit.
        let near = if dice.chance(0.5) { center } else { Vec2::ZERO };
        let subject = set.people.get(set.subject).filter(|_| dice.chance(0.9));
        let [yaw, pitch] = match subject {
            Some(person) => {
                let away = set.eye.distance(person.position);
                let (height, offset) = match dice.below(20) {
                    0..9 => (HEAD, dice.disc((0.35 * focal / away).max(4.0))),
                    9..14 => (dice.between(0.0, TALL), dice.disc((0.5 * focal / away).max(4.0))),
                    _ => (dice.between(0.0, TALL), dice.square(0.55 * side as f32)),
                };
                toward(set.eye, point_of(person, height), (near + offset) / focal)
            }
            None => [dice.between(-PI, PI), dice.between(-0.6, 0.4)],
        };
        let look = if dice.chance(0.4) { Look::default() } else { dice.look() };
        // Les mains au repos sont ce qu'on voit le plus ; leurs gestes les amènent au milieu de l'écran.
        let gestures = [Gesture::Idle, Gesture::Idle, Gesture::Fire, Gesture::Reload, Gesture::Equip, Gesture::Inspect];
        let gestures = if dice.chance(0.8) { &gestures[..] } else { &[] };
        StudioScene { center, ..self.shoot(dice, set, focal, [yaw, pitch], gestures, look) }
    }

    /// Le jeu tel qu'on y joue sur un écran de `lines` lignes : une cible à une distance de `from` à `to` mètres, le réticule
    /// près de sa tête.
    pub fn exam(&self, number: u64, [from, to]: [f32; 2], place: Place, lines: u32) -> StudioScene {
        let dice = &mut Dice(Pcg32::new(number, EXAMS));
        let distance = dice.spread(from, to);
        let set = match place {
            Place::Range => self.range(dice, distance, 0.1),
            Place::Arena => self.arena(dice, distance, 0.1),
        };
        let focal = focal(lines);
        let person = &set.people[set.subject];
        let offset = dice.disc((0.3 * focal / distance).max(3.0));
        let view = toward(set.eye, point_of(person, HEAD), offset / focal);
        let gestures = [Gesture::Idle, Gesture::Idle, Gesture::Fire, Gesture::Fire, Gesture::Reload];
        self.shoot(dice, set, focal, view, &gestures, Look::default())
    }

    /// Combien de mains différentes peut avoir le joueur : celles de chaque personnage, avec chaque arme.
    pub fn pairs(&self) -> usize {
        self.agents.len() * self.weapons.len()
    }

    /// Le même jeu, sans personne : le joueur regarde ailleurs. Il a chacune de ces mains à son tour, une fois sur deux au
    /// repos.
    pub fn deserted(&self, number: u64, lines: u32) -> StudioScene {
        let dice = &mut Dice(Pcg32::new(number, DESERTED));
        let distance = dice.spread(4.0, 40.0);
        let mut set = if dice.chance(0.5) { self.arena(dice, distance, 0.5) } else { self.range(dice, distance, 0.5) };
        set.people.clear();
        let view = [dice.between(-0.6, 0.6), dice.between(-0.2, 0.1)];
        let scene = self.shoot(dice, set, focal(lines), view, &[], Look::default());
        let pair = number as usize % self.pairs();
        let (agent, weapon) = (&self.agents[pair / self.weapons.len()], &self.weapons[pair % self.weapons.len()]);
        let moving = [Gesture::Fire, Gesture::Reload, Gesture::Equip, Gesture::Inspect];
        let gestures = if dice.chance(0.5) { &moving[..] } else { &[Gesture::Idle] };
        StudioScene { hands: Some(self.hands(dice, scene.now, agent, weapon, gestures)), ..scene }
    }

    /// Une cible à découvert, à `distance` mètres du joueur. Avec un `stray` nul, il n'a pas bougé du départ et elle lui fait
    /// face ; plus il est près de 1, plus tout peut arriver.
    fn range(&self, dice: &mut Dice, distance: f32, stray: f32) -> Set {
        let eye = self.eye(dice, 20.0 * stray, stray);
        let ahead = if dice.chance(f64::from(stray) / 2.0) { dice.between(-PI, PI) } else { dice.between(-0.4, 0.4) };
        let place = eye.with_y(0.0) + distance * Vec3::new(ahead.sin(), 0.0, -ahead.cos());
        Set { eye, people: vec![self.person(dice, place, eye, stray)], ..Set::default() }
    }

    /// Les murs de l'arène, et la cible qui longe leur ligne, à cheval sur un bord. Avec un `stray` nul, on en voit au moins
    /// une épaule.
    fn arena(&self, dice: &mut Dice, distance: f32, stray: f32) -> Set {
        let mut walls = self.walls.clone();
        let behind = self.lane + walls[0].center.z;
        let eye = self.eye(dice, 4.0 * stray, stray);
        // Les bords qui ne sont pas trop de côté : à combien de mètres de l'axe du regard, et de quel côté on y est à
        // découvert.
        let edges: Vec<(f32, f32)> = walls
            .iter()
            .flat_map(|wall| [-1.0, 1.0].map(|side| (wall.center.x + side * wall.size.x / 2.0 - eye.x, side)))
            .filter(|(edge, _)| edge.abs() < 0.7 * distance)
            .collect();
        let (edge, side) = *dice.pick(&edges);
        // La cible est à `distance` de l'œil, les murs juste devant elle ; pendant une épreuve, elle est parfois devant eux.
        let depth = (distance * distance - edge * edge).sqrt();
        let line = depth + if dice.chance(f64::from(stray) * 0.15) { 1.5 } else { -behind };
        walls.iter_mut().for_each(|wall| wall.center.z = eye.z - line);
        // Là où le bord du mur, vu de l'œil, tombe sur la ligne de la cible.
        let shadow = eye.x + edge * depth / line;
        let out = side * dice.between(-0.2 - 0.6 * stray, 0.5 + 0.3 * stray);
        let place = Vec3::new(shadow + out, 0.0, eye.z - depth);
        Set { eye, walls, people: vec![self.person(dice, place, eye, stray)], subject: 0 }
    }

    /// Tous les personnages en ligne ; ceux qui sont trop loin de l'œil pour tenir dans la même image n'y sont pas.
    fn showcase(&self, dice: &mut Dice) -> Set {
        let watched = dice.pick(&self.showcase).position;
        let mut eye = self.eye(dice, 0.0, 1.0);
        eye.x = watched.x + dice.between(-3.0, 3.0);
        eye.z = watched.z + dice.spread(NEAREST, 30.0);
        let mut people = self.showcase.clone();
        people.sort_by(|a, b| a.position.distance(watched).total_cmp(&b.position.distance(watched)));
        people.truncate(9);
        Set { eye, people, ..Set::default() }
    }

    /// Ce que le jeu ne montre pas encore : plusieurs personnes les unes devant les autres, des murs de toutes les formes.
    fn crowd(&self, dice: &mut Dice, distance: f32) -> Set {
        let mut set = self.range(dice, distance, 1.0);
        let (eye, first) = (set.eye, set.people[0].position);
        let way = (first - eye.with_y(0.0)) / distance;
        let aside = Vec3::new(-way.z, 0.0, way.x);
        for _ in 0..*dice.pick(&[0, 1, 1, 2, 3, 5]) {
            let place = if dice.chance(0.6) {
                first + aside * dice.between(-1.5, 1.5) + way * dice.between(-3.0, 3.0)
            } else {
                let depth = dice.spread(NEAREST, FARTHEST);
                eye.with_y(0.0) + way * depth + aside * dice.between(-0.2, 0.2) * depth
            };
            if place.distance(eye) > NEAREST {
                set.people.push(self.person(dice, place, eye, 1.0));
            }
        }
        if dice.chance(0.4) {
            set.walls.push(dice.screen(eye, first));
        }
        for _ in 0..dice.below(3) {
            let depth = dice.spread((0.7 * distance).max(4.0), 200.0);
            let foot = eye.with_y(0.0) + way * depth + aside * dice.between(-0.25, 0.25) * depth;
            let size = Vec3::new(dice.between(0.3, 6.0), dice.between(0.5, 5.0), dice.between(0.2, 3.0));
            set.walls.push(standing_on(foot, size));
        }
        set
    }

    /// L'œil du joueur, à moins de `reach` mètres du départ ; s'il s'en écarte, il lui arrive de sauter.
    fn eye(&self, dice: &mut Dice, reach: f32, stray: f32) -> Vec3 {
        let ground = dice.disc(reach);
        let jump = if dice.chance(0.1 * f64::from(stray)) { dice.between(0.0, 1.25) } else { 0.0 };
        Vec3::new(ground.x, self.eyes + jump, ground.y)
    }

    /// Quelqu'un, debout à cet endroit. Il fait à peu près face à `eye` ; s'il a le droit de se tourner, dans tous les sens.
    fn person(&self, dice: &mut Dice, place: Vec3, eye: Vec3, stray: f32) -> Figure {
        let facing = (eye.x - place.x).atan2(eye.z - place.z);
        let turn = if dice.chance(f64::from(stray) / 2.0) { dice.between(-PI, PI) } else { dice.between(-0.5, 0.5) };
        let pose = if dice.chance(f64::from(stray) / 4.0) { Pose::Idle } else { Pose::Neutral };
        Figure { pose, ..standing(dice.pick(&self.agents).clone(), place, facing + turn) }
    }

    /// La scène vue d'ici, les bras du joueur au milieu d'un de ces gestes, ou absents.
    fn shoot(
        &self,
        dice: &mut Dice,
        set: Set,
        focal: f32,
        [yaw, pitch]: [f32; 2],
        gestures: &[Gesture],
        look: Look,
    ) -> StudioScene {
        let now = f64::from(dice.between(10.0, 60.0));
        let (agent, weapon) = (dice.pick(&self.agents), dice.pick(&self.weapons));
        let hands = (!gestures.is_empty()).then(|| self.hands(dice, now, agent, weapon, gestures));
        let Set { eye, walls, people: figures, .. } = set;
        // Un couteau en enchaîne trois différents.
        let strikes = dice.below(3) as usize;
        StudioScene { now, eye, yaw, pitch, focal, center: Vec2::ZERO, figures, walls, hands, strikes, look }
    }

    /// Les bras de ce personnage, à un instant quelconque d'un de ces gestes.
    fn hands(
        &self,
        dice: &mut Dice,
        now: f64,
        agent: &str,
        (weapon, held): &(String, Held),
        gestures: &[Gesture],
    ) -> Hands {
        let gesture = *dice.pick(gestures);
        let since = now - f64::from(dice.between(0.0, lasting(held, gesture)));
        Hands { agent: agent.to_owned(), weapon: weapon.clone(), gesture, since }
    }
}

fn standing(agent: String, position: Vec3, yaw: f32) -> Figure {
    let pose = Pose::Neutral;
    Figure { agent, position, yaw, shown: true, pose, tilt: 0.0, sink: 0.0, since_hit: None }
}

fn standing_on(foot: Vec3, size: Vec3) -> Wall {
    Wall { center: foot.with_y(size.y / 2.0), size }
}

/// Un point de l'axe de ce corps, à `height` mètres de ses pieds, qu'il soit debout ou en train de tomber.
fn point_of(figure: &Figure, height: f32) -> Vec3 {
    let axis = Quat::from_rotation_y(figure.yaw) * Quat::from_rotation_x(-figure.tilt) * Vec3::Y;
    figure.position - figure.sink * Vec3::Y + height * axis
}

/// La vue qui montre ce point à `offset` du réticule, en tangentes : à droite et en bas.
fn toward(eye: Vec3, point: Vec3, offset: Vec2) -> [f32; 2] {
    let (yaw, rise) = angles_of(point - eye);
    let Vec2 { x: right, y: down } = offset;
    // De côté, la même vue montre un point moins haut qu'en face.
    let climb = rise.sin() * ((1.0 + offset.length_squared()) / (1.0 + down * down)).sqrt();
    let pitch = down.atan() + climb.clamp(-1.0, 1.0).asin();
    [yaw + right.atan2(down * pitch.sin() + pitch.cos()), pitch]
}

/// Combien de secondes dure un geste avec cette arme. Celui qu'elle n'a pas ne dure qu'un instant.
fn lasting(held: &Held, gesture: Gesture) -> f32 {
    let motion = match gesture {
        Gesture::Idle => Some(&held.idle),
        Gesture::Equip => Some(&held.equip),
        Gesture::Fire => held.fire.first(),
        Gesture::Reload => held.reload.as_ref(),
        Gesture::Inspect => Some(&held.inspect),
    };
    motion.map_or(0.0, |motion| motion.seconds).max(0.1)
}

/// Les tirages au sort.
struct Dice(Pcg32);

impl Dice {
    fn between(&mut self, from: f32, to: f32) -> f32 {
        self.0.random_range(from..to)
    }

    /// Autant de chances entre 5 et 10 qu'entre 50 et 100.
    fn spread(&mut self, from: f32, to: f32) -> f32 {
        self.between(from.ln(), to.ln()).exp()
    }

    fn below(&mut self, count: u32) -> u32 {
        self.0.random_range(0..count)
    }

    fn chance(&mut self, share: f64) -> bool {
        self.0.random_bool(share)
    }

    fn sign(&mut self) -> f32 {
        if self.chance(0.5) { 1.0 } else { -1.0 }
    }

    fn pick<'a, T>(&mut self, among: &'a [T]) -> &'a T {
        among.choose(&mut self.0).expect("il y a toujours un choix")
    }

    /// Un point d'un disque de ce rayon, ou d'un carré de ce demi-côté.
    fn disc(&mut self, radius: f32) -> Vec2 {
        Vec2::from_angle(self.between(0.0, TAU)) * radius * self.between(0.0, 1.0).sqrt()
    }

    fn square(&mut self, half: f32) -> Vec2 {
        Vec2::new(self.between(-1.0, 1.0), self.between(-1.0, 1.0)) * half
    }

    /// Où mettre une image de `side` pixels dans le plus grand carré d'un écran de `lines` lignes : le milieu de l'une, en
    /// pixels depuis celui de l'autre. Le plus souvent en bas, et plutôt à droite : là où sont les mains.
    fn place_on_screen(&mut self, lines: u32, side: u32) -> Vec2 {
        let reach = lines.saturating_sub(side) as f32 / 2.0;
        let [left, top] = [0.4, 0.7].map(|share| if self.chance(share) { 0.0 } else { -1.0 });
        Vec2::new(self.between(left, 1.0), self.between(top, 1.0)) * reach
    }

    /// Ce qui arrive à une cible sur laquelle on tire : elle rougit un instant, ou elle tombe.
    fn hurt(&mut self, figure: &mut Figure) {
        if self.chance(0.1) {
            figure.since_hit = Some(self.between(0.0, 0.2));
        }
        if self.chance(0.08) {
            let fallen = self.between(0.0, 2.0).min(1.0);
            figure.tilt = fallen * fallen * FRAC_PI_2;
            if fallen == 1.0 && self.chance(0.6) {
                figure.sink = self.between(0.0, SINK);
            }
        }
    }

    /// Un mur qui cache en partie quelqu'un, debout en `place`, à cet œil : un muret, l'angle d'un mur, un poteau.
    fn screen(&mut self, eye: Vec3, place: Vec3) -> Wall {
        let way = place - eye.with_y(0.0);
        let share = self.between((1.5 / way.length()).clamp(0.3, 0.9), 0.95);
        let foot = eye.with_y(0.0) + share * way;
        // Les murs sont alignés sur les axes : celui-ci barre celui des deux que la vue suit le plus.
        let along_x = way.x.abs() < way.z.abs();
        let slab = |shift: f32, wide: f32, tall: f32| {
            let (aside, size) =
                if along_x { (Vec3::X, Vec3::new(wide, tall, 0.3)) } else { (Vec3::Z, Vec3::new(0.3, tall, wide)) };
            standing_on(foot + shift * aside, size)
        };
        match self.below(5) {
            0 | 1 => {
                let hidden = self.between(0.4, TALL);
                slab(0.0, self.between(1.5, 6.0), (eye.y + (hidden - eye.y) * share).max(0.1))
            }
            2 | 3 => {
                let wide = self.between(1.0, 4.0);
                slab(self.sign() * (wide / 2.0 + self.between(-0.4, 0.4) * share), wide, self.between(2.3, 4.0))
            }
            _ => slab(self.between(-0.4, 0.4) * share, self.between(0.05, 0.4), 4.0),
        }
    }

    /// L'aspect du jeu, plus ou moins changé.
    fn look(&mut self) -> Look {
        let game = Look::default();
        let mut vary = |color: Vec3, spread: f32| {
            let light = self.between(1.0 - spread, 1.0 + spread);
            let tint = Vec3::from_array([(); 3].map(|()| self.between(1.0 - spread / 2.0, 1.0 + spread / 2.0)));
            color * light * tint
        };
        let (sun, zenith) = (vary(game.sun, 0.4), vary(game.zenith, 0.4));
        let (horizon, ambient, walls) = (vary(game.horizon, 0.4), vary(game.ambient, 0.3), vary(game.walls, 0.6));
        let ground = aimlabs_scene::Ground {
            light: vary(game.ground.light, 0.5),
            dark: vary(game.ground.dark, 0.5),
            lines: vary(game.ground.lines, 0.5),
        };
        let (turn, rise) = (self.between(0.0, TAU), self.between(0.4, 1.3));
        let toward_sun = Vec3::new(turn.sin() * rise.cos(), rise.sin(), turn.cos() * rise.cos());
        let exposure = game.exposure * self.between(0.8, 1.25);
        Look { toward_sun, sun, zenith, horizon, ambient, exposure, ground, walls, ..game }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use aimlabs_core::view::View;
    use aimlabs_detector::train::RANGES;

    use super::*;

    const SIDE: u32 = 256;

    fn world() -> World {
        World::new(&Catalog::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/ka")).unwrap())
    }

    /// Où cette vue montre un point, en tangentes depuis le réticule, à droite et en bas.
    fn shown(eye: Vec3, [yaw, pitch]: [f32; 2], point: Vec3) -> Vec2 {
        let way = View { eye, yaw, pitch, vertical_fov: 0.0 }.rotation().inverse() * (point - eye);
        if way.z < 0.0 { Vec2::new(way.x, -way.y) / -way.z } else { Vec2::INFINITY }
    }

    /// Où est la tête de quelqu'un, en pixels depuis le milieu de l'image.
    fn head(scene: &StudioScene, figure: &Figure) -> Vec2 {
        shown(scene.eye, [scene.yaw, scene.pitch], point_of(figure, HEAD)) * scene.focal - scene.center
    }

    #[test]
    fn a_view_shows_a_point_where_it_is_asked_to() {
        let (eye, far) = (Vec3::new(1.0, 1.65, -2.0), 0.76);
        for point in [Vec3::new(1.0, 1.9, -30.0), Vec3::new(5.0, 0.1, -4.0), Vec3::new(-3.0, 2.0, 9.0)] {
            for offset in [(0.0, 0.0), (0.02, -0.01), (far, 0.0), (0.0, far), (far, far), (-far, far), (far, -far)] {
                let found = shown(eye, toward(eye, point, offset.into()), point);
                assert!(found.distance(offset.into()) < 1e-4, "{point} en {found} au lieu de {offset:?}");
            }
        }
    }

    #[test]
    fn a_number_always_gives_the_same_scene() {
        let world = world();
        assert_eq!(world.lesson(7, SIDE), world.lesson(7, SIDE));
        assert_ne!(world.lesson(7, SIDE), world.lesson(8, SIDE));
        let exam = |number| world.exam(number, RANGES[0], Place::Arena, 1440);
        assert_eq!(exam(7), exam(7));
        assert_ne!(exam(7), exam(8));
    }

    #[test]
    fn lessons_show_everyone_everywhere_and_often_nobody() {
        let world = world();
        let lessons: Vec<StudioScene> = (0..4000).map(|number| world.lesson(number, SIDE)).collect();
        let share = |kept: &dyn Fn(&StudioScene) -> bool| {
            lessons.iter().filter(|scene| kept(scene)).count() as f32 / lessons.len() as f32
        };
        let agents: BTreeSet<&str> =
            lessons.iter().flat_map(|scene| &scene.figures).map(|figure| figure.agent.as_str()).collect();
        assert_eq!(agents.len(), world.agents.len());
        let weapons: BTreeSet<&str> =
            lessons.iter().filter_map(|scene| scene.hands.as_ref()).map(|hands| hands.weapon.as_str()).collect();
        assert_eq!(weapons.len(), world.weapons.len());

        // Les mains sont en bas à droite ; un long geste se voit jusqu'au bout.
        let low_right = |scene: &StudioScene| scene.hands.is_some() && scene.center.min_element() > 32.0;
        assert!(share(&low_right) > 0.1, "les mains entières");
        let inspected = |hands: &&Hands| hands.weapon == "odin" && hands.gesture == Gesture::Inspect;
        let latest = lessons.iter().filter_map(|scene| Some(scene.now - scene.hands.as_ref().filter(inspected)?.since));
        assert!(latest.fold(0.0, f64::max) > 6.0, "l'Odin s'examine pendant sept secondes et demie");

        let in_sight = |scene: &StudioScene| {
            scene.figures.iter().any(|figure| head(scene, figure).abs().max_element() < SIDE as f32 / 2.0)
        };
        assert!((0.2..0.5).contains(&share(&|scene| !in_sight(scene))), "sans tête à l'image");
        let aimed = |scene: &StudioScene| {
            let reach = |figure: &Figure| (0.36 * scene.focal / figure.position.distance(scene.eye)).max(5.0);
            scene.figures.iter().any(|figure| head(scene, figure).length() < reach(figure))
        };
        assert!(share(&aimed) > 0.25, "le milieu de l'image sur une tête, ou tout près");
        assert!(share(&|scene| scene.figures.len() > 1) > 0.2, "plusieurs personnes");
        assert!(share(&|scene| !scene.walls.is_empty()) > 0.4, "des murs");
        assert!(share(&|scene| scene.figures.iter().any(is_down)) > 0.02, "une cible abattue");
        for [from, to] in RANGES {
            let there = |scene: &StudioScene| {
                scene.figures.iter().any(|figure| (from..to).contains(&figure.position.distance(scene.eye)))
            };
            assert!(share(&there) > 0.1, "quelqu'un entre {from} et {to} m");
        }
    }

    #[test]
    fn without_anyone_every_hand_comes_in_its_turn() {
        let world = world();
        let scenes: Vec<StudioScene> = (0..world.pairs() as u64).map(|number| world.deserted(number, 1440)).collect();
        assert!(scenes.iter().all(|scene| scene.figures.is_empty()));
        let hands = scenes.iter().filter_map(|scene| scene.hands.as_ref());
        let pairs: BTreeSet<(&str, &str)> = hands.map(|hands| (&*hands.agent, &*hands.weapon)).collect();
        assert_eq!(pairs.len(), world.pairs());
    }

    #[test]
    fn an_exam_is_the_game_with_the_reticle_near_a_head() {
        let world = world();
        for number in 0..200 {
            let range = RANGES[number as usize % RANGES.len()];
            for place in [Place::Range, Place::Arena] {
                let scene = world.exam(number, range, place, 1440);
                let [figure] = &scene.figures[..] else { panic!("une seule cible") };
                let away = (figure.position - scene.eye).with_y(0.0).length();
                assert!((range[0] * 0.8..range[1] * 1.2).contains(&away), "{away} m pour {range:?}");
                assert!(head(&scene, figure).length() < (0.4 * scene.focal / away).max(3.5), "{place:?} {number}");
                assert_eq!((scene.look, scene.walls.is_empty()), (Look::default(), place == Place::Range));
            }
        }
    }
}
