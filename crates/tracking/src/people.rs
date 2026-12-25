//! Les personnes, reconnues d'une image à l'autre.

use std::ops::Range;

use aimlabs_bridge::{Angles, Viewpoint};

use crate::path::{Law, Path};

/// À quelques images d'écart, quelqu'un marche droit, à ce que l'œil se trompe près. Mesuré de 5 à 30 m, image réduite ou
/// non : quatre fois l'écart type, soit tant de pixels, et tant de demi-largeurs de tête.
const BLUR: (f32, f32) = (0.6, 0.12);
/// Quelqu'un qui aurait bougé plus vite, en degrés par seconde, ou dont la tête aurait changé de taille à ce point, n'est
/// pas la même personne : c'en est une autre, plus loin ou plus près.
const FASTEST: f64 = 6000.0;
const SAME_SIZE: Range<f32> = 0.75..1.33;
/// Secondes pendant lesquelles on se souvient de quelqu'un qu'on ne voit plus. À peu d'images par seconde, on s'en souvient au
/// moins jusqu'à la deuxième qui ne le montre pas.
const MEMORY: f64 = 0.05;
/// Ce qui est à moins de tant de pixels du bord de l'image est coupé par lui.
const BORDER: f32 = 1.5;
/// Tout le monde est debout sur le même sol que le joueur, dont les yeux sont à hauteur de menton : on voit les gens plus bas
/// sous l'horizon qu'au-dessus et, même quand il saute, leur tête plus haut que cela, en degrés. Le reste est sa main ou son
/// arme. Le détecteur les prend pour quelqu'un sur une image sur deux cents quand elles bougent : à mille images par seconde,
/// plusieurs fois par geste. Elles tournent avec la vue, et les poursuivre ne finirait pas.
const LOWEST_HEAD: f32 = -15.0;

// Des proportions, mesurées sur les 29 personnages du jeu. Leur taille est la même à 3 % près ; leur tête, coiffure comprise,
// varie du simple au double.

/// Une tête moins large que cela pour sa hauteur sort de derrière un mur : on ne sait pas encore où est son milieu.
const SLIVER: f32 = 0.4;
/// La poitrine, en demi-hauteurs de tête sous le milieu de la tête.
const CHEST: f32 = 2.5;
/// Jusqu'où il n'y a aucun vide à la verticale de la tête : le bassin, à cette part de la hauteur en partant du haut, et au
/// moins à tant de demi-hauteurs de tête quand le bas du corps est caché. Plus bas, une balle peut passer entre les jambes.
const HIPS: f32 = 0.40;
const WAIST: f32 = 3.5;
/// Demi-largeur du torse, en demi-hauteurs de tête au plus : des cheveux ou un chapeau sont plus larges que lui.
const TORSO: f32 = 0.75;

/// Quelqu'un dont on ne voit pas la tête : sa poitrine est à cette part de sa hauteur, son torse large de cette part de ce
/// qu'on en voit. Cela ne vaut que s'il est entier, donc assez large pour sa hauteur : d'un corps qui sort d'un mur, on ne
/// voit d'abord qu'une main.
const HEART: f32 = 0.3;
const CORE: f32 = 0.2;
const ENTIRE: f32 = 0.3;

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
    /// Les instants de la dernière image et de la précédente.
    images: [f64; 2],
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
    /// Ce qu'on voit du corps.
    body: Zone,
    confidence: f32,
}

const HEAD: Range<usize> = 0..1;
const EDGES: Range<usize> = 1..3;

impl People {
    /// Ce que montre une image de plus.
    pub fn see(&mut self, time: f64, view: &Viewpoint, sightings: &[Sighting]) {
        let [last, before] = self.images;
        self.known.retain(|person| time - person.seen_at < MEMORY || person.seen_at >= before);
        self.images = [time, last];
        let standing = sightings.iter().filter(|sighting| sighting.is_standing(view));
        let outlines: Vec<Outline> = standing.map(|sighting| sighting.outline(view)).collect();

        // Les paires les plus proches d'abord : chacun est cherché là où il devrait être. Ceux que montrait l'image d'avant
        // passent en premier : quelqu'un qu'on a perdu de vue ne prend pas la place d'un autre.
        let mut pairs: Vec<(f64, f32, usize, usize)> = Vec::new();
        for (who, person) in self.known.iter().enumerate() {
            let unseen = time - person.seen_at;
            let away =
                outlines.iter().enumerate().map(|(index, outline)| (unseen, person.away(time, outline), who, index));
            pairs.extend(away.filter(|(unseen, away, ..)| f64::from(*away) < FASTEST * unseen));
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut owners: Vec<Option<usize>> = vec![None; outlines.len()];
        for (.., who, index) in pairs {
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
            self.known[who].see(time, outline, view.degrees_per_pixel());
        }
    }

    /// Ceux que montre la dernière image.
    pub fn seen(&self) -> impl Iterator<Item = &Person> {
        self.known.iter().filter(|person| person.seen_at == self.images[0])
    }

    /// Ceux dont on se souvient, que la dernière image les montre ou non.
    pub fn known(&self) -> impl Iterator<Item = &Person> {
        self.known.iter()
    }
}

impl Sighting {
    /// Ce qui est coupé par le bord de l'image continue peut-être au-delà.
    fn is_standing(&self, view: &Viewpoint) -> bool {
        let [left, top, width, height] = self.body;
        let bottom = top + height;
        let [above, below] = [top, bottom].map(|y| view.direction(left + width / 2.0, y).pitch);
        (top < BORDER || above > LOWEST_HEAD) && (bottom > view.image.height as f32 - BORDER || above + below < 0.0)
    }

    fn outline(&self, view: &Viewpoint) -> Outline {
        let [left, top, width, height] = self.body;
        let whole = |x: f32| x > BORDER && x < view.image.width as f32 - BORDER;
        let head = self.head.filter(|[x, _, wide, tall]| whole(x - wide) && whole(x + wide) && *wide > SLIVER * tall);
        let edge = |x: f32| whole(x).then(|| view.direction(x, top + height / 2.0));
        let degrees = view.degrees_per_pixel();
        Outline {
            marks: [head.map(|[x, y, ..]| view.direction(x, y)), edge(left), edge(left + width)],
            head: head.map(|[_, _, wide, tall]| [wide * degrees, tall * degrees]),
            body: Zone {
                top: view.direction(left + width / 2.0, top + height / 2.0),
                drop: 0.0,
                half: [width / 2.0 * degrees, height / 2.0 * degrees],
                heart: 0.0,
            },
            confidence: self.confidence,
        }
    }
}

impl Person {
    fn new(id: u32, outline: Outline) -> Self {
        Self { id, seen_at: f64::MIN, last: outline, paths: [Law::Steady; 3].map(Path::new) }
    }

    fn see(&mut self, time: f64, outline: Outline, degrees_per_pixel: f32) {
        let head = outline.head.or(self.last.head).map_or(0.0, |[half_width, _]| half_width);
        let within = f64::from(BLUR.0 * degrees_per_pixel + BLUR.1 * head);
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
        let path = self.moving_mark()?;
        let [right, up] = path.speed();
        // La hauteur d'un bord n'est que celle du milieu de ce qu'on voit.
        Some([right, if std::ptr::eq(path, &self.paths[0]) { up } else { 0.0 }])
    }

    /// L'erreur possible sur cette vitesse, en degrés par seconde.
    pub fn doubt(&self) -> f64 {
        self.moving_mark().map_or(f64::INFINITY, Path::doubt)
    }

    /// Le repère qui dit comment il bouge : sa tête, ou à défaut le bord qui va le plus vite. L'autre bord peut être celui
    /// d'un mur. Il faut trois images à un bord : il saute quand le détecteur change d'avis sur ce qui est de lui.
    fn moving_mark(&self) -> Option<&Path> {
        let known = |path: &&Path, images| path.last() == Some(self.seen_at) && path.count() >= images;
        let head = self.paths[HEAD].iter().find(|path| known(path, 2));
        let edges = self.paths[EDGES].iter().filter(|path| known(path, 3));
        head.or_else(|| edges.max_by(|a, b| a.speed()[0].abs().total_cmp(&b.speed()[0].abs())))
    }

    /// Où sera, à cet instant, ce qu'on veut toucher. Rien si la dernière image ne permet pas de le savoir.
    pub fn zone(&self, part: Part, time: f64) -> Option<Zone> {
        let Zone { top: middle, half: [body_wide, body_tall], .. } = self.last.body;
        let crown = Angles { pitch: middle.pitch + body_tall, ..middle };
        let zone = if let (Some([wide, tall]), Some(top)) = (self.last.head, self.paths[0].at(self.seen_at)) {
            let hips = top.pitch - crown.pitch + HIPS * 2.0 * body_tall;
            match part {
                Part::Head => Zone { top, drop: 0.0, half: [wide, tall], heart: 0.0 },
                Part::Body => {
                    let half = [wide.min(TORSO * tall), tall];
                    Zone { top, drop: hips.max(WAIST * tall), half, heart: CHEST * tall }
                }
            }
        } else if part == Part::Body && body_wide > ENTIRE * body_tall {
            let half = [2.0 * CORE * body_wide; 2];
            Zone { top: crown, drop: 2.0 * HIPS * body_tall, half, heart: 2.0 * HEART * body_tall }
        } else {
            return None;
        };
        Some(self.moved(zone, time))
    }

    /// Où sera, à cet instant, ce qu'on voit de son corps : l'ellipse qui en a la hauteur et la largeur, bras compris.
    pub fn body(&self, time: f64) -> Zone {
        self.moved(self.last.body, time)
    }

    fn moved(&self, zone: Zone, time: f64) -> Zone {
        let [right, up] = self.speed().unwrap_or_default().map(|speed| (speed * (time - self.seen_at)) as f32);
        Zone { top: Angles { yaw: zone.top.yaw - right, pitch: zone.top.pitch + up }, ..zone }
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
#[cfg(test)]
mod tests {
    use aimlabs_bridge::ImageGeometry;

    use super::*;

    /// La moitié d'un écran de 1440 lignes, réduite deux fois.
    const VIEW: Viewpoint = Viewpoint {
        image: ImageGeometry { width: 384, height: 384, focal: 469.0 },
        aim: Angles { yaw: 0.0, pitch: 0.0 },
    };
    const PERIOD: f64 = 0.002;

    /// Une personne de 2,1 m : où elle est, à droite du réticule et devant nous, et le mur qui cache tout ce qui est à sa
    /// gauche. En mètres.
    #[derive(Clone, Copy)]
    struct Someone {
        x: f32,
        distance: f32,
        wall: f32,
    }

    impl Someone {
        /// Ce qu'on en voit, dans le cadre de l'image et hors du mur.
        fn seen(self) -> Option<Sighting> {
            let pixels = VIEW.image.focal / self.distance;
            let across = |middle: f32, half: f32| {
                let [left, right] = [middle - half, middle + half].map(|x| 192.0 + x.max(self.wall) * pixels);
                (left.clamp(0.0, 384.0), right.clamp(0.0, 384.0))
            };
            let up = |height: f32| 192.0 - (height - 1.65) * pixels;
            let (left, right) = across(self.x, 0.45);
            let (from, to) = across(self.x, 0.10);
            (right - left > 4.0).then(|| Sighting {
                body: [left, up(2.1), right - left, 2.1 * pixels],
                head: (to - from > 1.0).then(|| [(from + to) / 2.0, up(1.96), (to - from) / 2.0, 0.14 * pixels]),
                confidence: 0.9,
            })
        }
    }

    const NO_WALL: f32 = -100.0;

    /// Montre des images à `people` : `scene` dit qui est là, à chaque instant.
    fn watch(people: &mut People, images: Range<u32>, scene: impl Fn(f32) -> Vec<Someone>) -> f64 {
        let mut time = 0.0;
        for image in images {
            time = f64::from(image) * PERIOD;
            let seen: Vec<Sighting> = scene(time as f32).into_iter().filter_map(Someone::seen).collect();
            people.see(time, &VIEW, &seen);
        }
        time
    }

    fn degrees(metres: f32, distance: f32) -> f32 {
        metres.atan2(distance).to_degrees()
    }

    fn assert_close(found: f32, expected: f32, within: f32) {
        assert!((found - expected).abs() < within, "{found} au lieu de {expected}");
    }

    #[test]
    fn a_runner_is_expected_where_he_will_be() {
        let mut people = People::default();
        let runner = |time: f32| Someone { x: -1.0 + 8.0 * time, distance: 10.0, wall: NO_WALL };
        let now = watch(&mut people, 0..20, |time| vec![runner(time)]);
        let person = people.seen().next().unwrap();
        let soon = now + 0.05;
        let zone = person.zone(Part::Head, soon).unwrap();
        let there = runner(soon as f32).x;
        assert_close(-zone.top.yaw, degrees(there, 10.0), 0.05);
        assert_close(zone.top.pitch, degrees(1.96 - 1.65, 10.0), 0.02);
        assert_close(zone.half[0], degrees(0.10, 10.0), 0.02);
    }

    #[test]
    fn whoever_comes_in_is_measured_by_the_edge_we_see() {
        // À 5 m, à 100 m/s : il entre par la gauche. On ne voit d'abord que son bras.
        let mut people = People::default();
        let scene = |time: f32| vec![Someone { x: -2.6 + 100.0 * time, distance: 5.0, wall: NO_WALL }];
        let now = watch(&mut people, 0..4, scene);
        let arm = people.seen().next().unwrap();
        assert!(arm.zone(Part::Body, now).is_none() && arm.speed().is_some(), "{arm:?}");
        // Dès que la tête est entière, tout est connu : le bras a déjà dit la vitesse.
        let now = watch(&mut people, 4..5, scene);
        let person = people.seen().next().unwrap();
        let zone = person.zone(Part::Body, now + 0.002).unwrap();
        assert_close(-zone.top.yaw, degrees(-2.6 + 100.0 * (now as f32 + 0.002), 5.0), 1.0);
    }

    #[test]
    fn the_edge_of_a_wall_is_not_his() {
        let mut people = People::default();
        let now = watch(&mut people, 0..23, |time| vec![Someone { x: -0.55 + 6.0 * time, distance: 12.0, wall: 0.0 }]);
        let person = people.seen().next().unwrap();
        // De son corps, on ne voit encore qu'une main : on sait comment elle va, pas où est le milieu.
        assert_close(person.speed().unwrap()[0] as f32, (6.0f32 / 12.0).to_degrees(), 3.0);
        assert_eq!(person.zone(Part::Body, now), None);
    }

    #[test]
    fn an_edge_that_jumps_is_not_a_speed() {
        // Le détecteur reconnaît d'un coup la tête et l'épaule de quelqu'un dont il ne voyait que la main.
        let hand = Sighting { body: [170.0, 180.0, 10.0, 60.0], head: None, confidence: 1.0 };
        let more = Sighting { body: [170.0, 172.0, 18.0, 70.0], head: Some([174.0, 176.0, 2.5, 4.0]), ..hand };
        let mut people = People::default();
        for image in 0..9 {
            people.see(f64::from(image) * 0.001, &VIEW, &[if image < 8 { hand } else { more }]);
        }
        let speed = people.seen().next().unwrap().speed();
        assert!(speed.is_none_or(|[right, _]| right.abs() < 5.0), "{speed:?}");
    }

    #[test]
    fn two_people_who_cross_are_not_mistaken_for_each_other() {
        let mut people = People::default();
        let scene = |time: f32| {
            let one = Someone { x: -1.0 + 6.0 * time, distance: 10.0, wall: NO_WALL };
            vec![one, Someone { x: 1.0 - 6.0 * time, distance: 14.0, wall: NO_WALL }]
        };
        watch(&mut people, 0..2, scene);
        let before: Vec<u32> = people.seen().map(|person| person.id).collect();
        watch(&mut people, 2..160, scene);
        assert_eq!(people.seen().map(|person| person.id).collect::<Vec<_>>(), before);
        let speeds: Vec<f64> = people.seen().map(|person| person.speed().unwrap()[0]).collect();
        assert!(speeds[0] > 20.0 && speeds[1] < -15.0, "{speeds:?}");
    }

    #[test]
    fn someone_farther_who_appears_there_is_someone_else() {
        let mut people = People::default();
        watch(&mut people, 0..10, |_| vec![Someone { x: 0.0, distance: 10.0, wall: NO_WALL }]);
        let before = people.seen().next().unwrap().id;
        watch(&mut people, 10..11, |_| vec![Someone { x: 0.3, distance: 20.0, wall: NO_WALL }]);
        let now = people.seen().next().unwrap();
        assert!(now.id != before && now.speed().is_none());
    }

    #[test]
    fn someone_lost_does_not_come_back_in_the_place_of_another() {
        // Une tête qui sort d'un mur grandit d'un coup, assez pour passer pour celle de quelqu'un d'autre.
        let head = |x: f32, tall: f32| {
            let body = [x - 12.0, 170.0, 24.0, 70.0];
            Sighting { body, head: Some([x, 176.0, 3.5, tall]), confidence: 0.9 }
        };
        let mut people = People::default();
        let mut ids = Vec::new();
        for (image, tall) in [3.0, 3.0, 3.0, 4.2, 3.9, 3.9].into_iter().enumerate() {
            let x = if tall == 4.2 { 192.3 } else { 192.0 };
            people.see(image as f64 * PERIOD, &VIEW, &[head(x, tall)]);
            ids.extend(people.seen().map(|person| person.id));
        }
        assert_eq!(ids, [1, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn our_own_hand_and_our_weapon_are_nobody() {
        let seen = |body: [f32; 4]| {
            let mut people = People::default();
            people.see(0.0, &VIEW, &[Sighting { body, head: None, confidence: 0.97 }]);
            people.seen().count()
        };
        assert_eq!(seen([320.0, 330.0, 20.0, 40.0]), 0, "une main, au bas de l'image");
        assert_eq!(seen([350.0, 140.0, 20.0, 16.0]), 0, "une lunette, au-dessus de l'horizon");
        assert_eq!(seen([350.0, 178.0, 20.0, 18.0]), 0, "la même, qui le touche");
        // De tout près, on ne voit ni les pieds ni la tête de quelqu'un : il remplit l'image.
        assert_eq!(seen([150.0, 0.0, 90.0, 384.0]), 1);
        // Au loin, il dépasse à peine l'horizon.
        assert_eq!(seen([190.0, 189.0, 4.0, 11.0]), 1);
    }

    #[test]
    fn a_body_is_safe_from_the_head_to_the_hips_and_not_under_the_arms() {
        let mut people = People::default();
        let now = watch(&mut people, 0..5, |_| vec![Someone { x: 0.0, distance: 10.0, wall: NO_WALL }]);
        let zone = people.seen().next().unwrap().zone(Part::Body, now).unwrap();
        let miss =
            |x: f32, height: f32| zone.miss(Angles { yaw: -degrees(x, 10.0), pitch: degrees(height - 1.65, 10.0) });
        assert!(miss(0.0, 1.96) < 0.1 && miss(0.0, 1.5) < 0.1 && miss(0.0, 1.27) < 0.1);
        assert!(miss(0.25, 1.5) > 1.0, "sous le bras");
        assert!(miss(0.0, 2.2) > 1.0 && miss(0.0, 0.8) > 1.0, "au-dessus de la tête, entre les jambes");
        assert!(miss(0.0, zone.heart().pitch.to_radians().tan() * 10.0 + 1.65) < 0.01);
    }
}
