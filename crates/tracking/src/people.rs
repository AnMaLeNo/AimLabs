//! Les personnes, reconnues d'une image à l'autre.

use std::ops::Range;

use aimlabs_bridge::{Angles, Viewpoint};

use crate::path::{Law, Path};

/// À quelques images d'écart, une cible marche droit, à tant de pixels près : l'œil se trompe un peu, un bras balance.
const WANDER: f32 = 1.6;
/// Quelqu'un qui aurait bougé plus vite, en degrés par seconde, ou dont la tête aurait changé de taille à ce point, n'est
/// pas la même personne : c'en est une autre, plus loin ou plus près.
const FASTEST: f64 = 6000.0;
const SAME_SIZE: Range<f32> = 0.75..1.33;
/// Secondes pendant lesquelles on se souvient de quelqu'un qu'on ne voit plus.
const MEMORY: f64 = 0.05;
/// Ce qui est à moins de tant de pixels du bord de l'image est coupé par lui.
const BORDER: f32 = 1.5;

/// Sous le milieu de la tête, en demi-hauteurs de tête : la poitrine, et le bas du bassin. Mesuré sur les 29 personnages du
/// jeu : plus bas, ce sont les jambes, et une balle peut passer entre.
const CHEST: f32 = 3.2;
const HIPS: f32 = 5.3;
/// Sans tête en vue : la demi-largeur du torse, et la hauteur de la poitrine, en parts de ce qu'on voit du corps.
const CORE: f32 = 0.2;
const HEART: f32 = 0.3;

/// Quelqu'un tel qu'on le voit sur une image, en pixels depuis son coin supérieur gauche.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sighting {
    /// Le rectangle de tout ce qu'on en voit : x, y, largeur, hauteur.
    pub body: [f32; 4],
    /// Ce qu'on voit de sa tête : le milieu et les demi-axes d'une ellipse.
    pub head: Option<[f32; 4]>,
    /// De 0 à 1.
    pub confidence: f32,
}

/// Ce qu'on veut toucher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Head,
    /// De la tête au bassin, à la verticale de la tête : là, un corps n'a pas de vide, alors qu'il y en a sous les bras.
    Body,
}

/// Un endroit à toucher : l'ellipse d'une tête, étirée vers le bas s'il s'agit du corps. En degrés.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zone {
    /// Le milieu de l'ellipse.
    pub top: Angles,
    /// De combien elle est étirée.
    pub drop: f32,
    /// Ses demi-axes.
    pub half: [f32; 2],
    /// Où viser, de combien sous `top`.
    pub heart: f32,
}

/// Tous ceux qu'on suit.
#[derive(Debug, Clone, Default)]
pub struct People {
    known: Vec<Person>,
    count: u32,
    now: f64,
}

/// Quelqu'un qu'on suit.
#[derive(Debug, Clone)]
pub struct Person {
    /// Le sien tant qu'on ne le perd pas de vue.
    pub id: u32,
    seen_at: f64,
    last: Outline,
    /// Comment bougent ses repères.
    paths: [Path; 3],
}

/// Quelqu'un sur une image, en directions dans le monde.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Outline {
    /// Le milieu de la tête, le bord gauche et le bord droit du corps. Rien pour ce que le bord de l'image coupe : on ne
    /// verrait pas bouger ce qui y touche.
    marks: [Option<Angles>; 3],
    /// Les demi-axes de la tête, si elle est entière.
    head: Option<[f32; 2]>,
    /// Le haut et le bas du corps.
    ends: [Angles; 2],
    confidence: f32,
}

const HEAD: Range<usize> = 0..1;
const EDGES: Range<usize> = 1..3;

impl People {
    /// Ce que montre une image de plus.
    pub fn see(&mut self, time: f64, view: &Viewpoint, sightings: &[Sighting]) {
        self.now = time;
        self.known.retain(|person| time - person.seen_at < MEMORY);
        let outlines: Vec<Outline> = sightings.iter().map(|sighting| sighting.outline(view)).collect();

        // Les paires les plus proches d'abord : chacun est cherché là où il devrait être.
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (who, person) in self.known.iter().enumerate() {
            let away = outlines.iter().enumerate().map(|(index, outline)| (person.away(time, outline), who, index));
            pairs.extend(away.filter(|(away, ..)| f64::from(*away) < FASTEST * (time - person.seen_at)));
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut owners: Vec<Option<usize>> = vec![None; outlines.len()];
        for (_, who, index) in pairs {
            if owners[index].is_none() && !owners.contains(&Some(who)) {
                owners[index] = Some(who);
            }
        }
        for (outline, owner) in outlines.into_iter().zip(owners) {
            let who = owner.unwrap_or_else(|| {
                self.count += 1;
                self.known.push(Person::new(self.count, outline));
                self.known.len() - 1
            });
            self.known[who].see(time, outline, f64::from(WANDER * view.degrees_per_pixel()));
        }
    }

    /// Ceux que montre la dernière image.
    pub fn seen(&self) -> impl Iterator<Item = &Person> {
        self.known.iter().filter(|person| person.seen_at == self.now)
    }
}

impl Sighting {
    fn outline(&self, view: &Viewpoint) -> Outline {
        let [left, top, width, height] = self.body;
        let whole = |x: f32| x > BORDER && x < view.image.width as f32 - BORDER;
        let head = self.head.filter(|[x, _, half_width, _]| whole(x - half_width) && whole(x + half_width));
        let edge = |x: f32| whole(x).then(|| view.direction(x, top + height / 2.0));
        let degrees = view.degrees_per_pixel();
        Outline {
            marks: [head.map(|[x, y, ..]| view.direction(x, y)), edge(left), edge(left + width)],
            head: head.map(|[_, _, half_width, half_height]| [half_width * degrees, half_height * degrees]),
            ends: [top, top + height].map(|y| view.direction(left + width / 2.0, y)),
            confidence: self.confidence,
        }
    }
}

impl Person {
    fn new(id: u32, outline: Outline) -> Self {
        Self { id, seen_at: f64::MIN, last: outline, paths: [Law::Steady; 3].map(Path::new) }
    }

    fn see(&mut self, time: f64, outline: Outline, within: f64) {
        for (path, mark) in self.paths.iter_mut().zip(outline.marks) {
            if let Some(mark) = mark {
                path.add(time, mark, within);
            }
        }
        self.last = outline;
        self.seen_at = time;
    }

    /// De combien ces repères sont loin de là où on attendait les siens. À l'infini si ce ne peut pas être lui.
    fn away(&self, time: f64, outline: &Outline) -> f32 {
        if let (Some([_, before]), Some([_, now])) = (self.last.head, outline.head)
            && !SAME_SIZE.contains(&(now / before))
        {
            return f32::INFINITY;
        }
        let pairs = self.paths.iter().zip(outline.marks);
        let away = pairs.filter_map(|(path, mark)| Some(path.at(time)?.turn_to(mark?))).map(|[right, _]| right.abs());
        away.fold(f32::INFINITY, f32::min)
    }

    /// De 0 à 1.
    pub fn confidence(&self) -> f32 {
        self.last.confidence
    }

    /// Vers la droite et vers le haut, en degrés par seconde. Rien tant qu'on ne l'a pas vu sur deux images.
    pub fn speed(&self) -> Option<[f64; 2]> {
        let known = |path: &&Path| path.last() == Some(self.seen_at) && path.len() > 1;
        if let Some(head) = self.paths[HEAD].iter().find(known) {
            return Some(head.speed());
        }
        // Le bord qui va le plus vite est le sien ; l'autre peut être celui d'un mur.
        let edges = self.paths[EDGES].iter().filter(known).map(|edge| edge.speed()[0]);
        edges.max_by(|a, b| a.abs().total_cmp(&b.abs())).map(|right| [right, 0.0])
    }

    /// Où sera, à cet instant, ce qu'on veut toucher. Rien si la dernière image ne le montre pas.
    pub fn zone(&self, part: Part, time: f64) -> Option<Zone> {
        let [head, left, right] = [0, 1, 2].map(|index| {
            let seen = self.last.marks[index].is_some();
            self.paths[index].at(self.seen_at).filter(|_| seen)
        });
        let zone = if let (Some(top), Some(half)) = (head, self.last.head) {
            let (drop, heart) = if part == Part::Body { (HIPS, CHEST) } else { (0.0, 0.0) };
            Zone { top, drop: drop * half[1], half, heart: heart * half[1] }
        } else if part == Part::Body {
            let [top, bottom] = self.last.ends;
            let (left, right) = (left?, right?);
            let [width, _] = left.turn_to(right);
            let drop = top.pitch - bottom.pitch;
            let top = Angles { yaw: left.yaw - width / 2.0, ..top };
            Zone { top, drop, half: [CORE * width; 2], heart: HEART * drop }
        } else {
            return None;
        };
        let [right, up] = self.speed().unwrap_or_default().map(|speed| (speed * (time - self.seen_at)) as f32);
        Some(Zone { top: Angles { yaw: zone.top.yaw - right, pitch: zone.top.pitch + up }, ..zone })
    }
}

impl Zone {
    /// De combien on passe à côté du milieu en regardant là : 0 au milieu, 1 au bord.
    pub fn miss(&self, aim: Angles) -> f32 {
        let [right, up] = self.top.turn_to(aim);
        let beyond = up + (-up).clamp(0.0, self.drop);
        (right / self.half[0]).hypot(beyond / self.half[1])
    }

    /// Où viser.
    pub fn heart(&self) -> Angles {
        Angles { pitch: self.top.pitch - self.heart, ..self.top }
    }
}
