//! De la sortie du réseau aux personnes : qui est là, et quelles cases de l'image sont à qui.

use crate::maps::{ANCHOR, AXES, CELL, HEADED, Maps, NOBODY, PERSON, PITCH, PLACE, POINTS, VOTE, VOTE_UNIT};
use crate::seen::{Head, Person, Rect, Seen, probability};

/// Le plus de personnes rendues pour une image.
const CROWD: usize = 32;
/// Quelqu'un de moins sûr que cela n'est pas rendu : un logarithme de cote, soit une probabilité de 0,2.
const FAINTEST: f32 = -1.386;

/// Lit les sorties du réseau, l'une après l'autre, sans rien allouer une fois lancé.
#[derive(Debug, Default)]
pub(crate) struct Decoder {
    people: Vec<Person>,
    anchors: Vec<Anchor>,
    owners: Vec<u8>,
    /// Le plan des repères.
    scores: Vec<f32>,
    /// Les cases où il y a quelqu'un.
    occupied: Vec<bool>,
}

/// Le repère de quelqu'un.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    x: f32,
    y: f32,
    score: f32,
    head: Option<Head>,
    /// Ce qu'on voit de son corps, en points : à gauche, en haut, à droite, en bas. Vide tant qu'aucun point n'est à lui.
    body: [usize; 4],
}

impl Decoder {
    pub fn decode<'a>(&'a mut self, maps: Maps<'a>) -> Seen<'a> {
        self.find_anchors(maps);
        self.share_out(maps);
        self.people.clear();
        for (number, anchor) in self.anchors.iter().enumerate() {
            self.people.push(anchor.person(maps, number as u8));
        }
        let middle = (maps.grid * CELL) as f32 / 2.0;
        let away = |person: &Person| (person.anchor[0] - middle).hypot(person.anchor[1] - middle);
        self.people.sort_unstable_by(|a, b| away(a).total_cmp(&away(b)));
        Seen { people: &self.people, maps, owners: &self.owners }
    }

    /// Les sommets du plan des repères, du plus sûr au moins sûr.
    fn find_anchors(&mut self, maps: Maps) {
        self.anchors.clear();
        let grid = maps.grid;
        maps.copy(ANCHOR, &mut self.scores);
        for (y, row) in self.scores.chunks_exact(grid).enumerate() {
            for (x, score) in row.iter().copied().enumerate() {
                if score > FAINTEST && is_summit(&self.scores, grid, x, y) {
                    self.anchors.push(Anchor::read(maps, x, y, score));
                }
            }
        }
        self.anchors.sort_unstable_by(|a, b| b.score.total_cmp(&a.score));
        // Deux sommets pour la même tête désignent le même point.
        let mut kept = 0;
        for index in 0..self.anchors.len() {
            let anchor = self.anchors[index];
            if kept < CROWD && !self.anchors[..kept].iter().any(|other| other.is_the_same_as(&anchor)) {
                self.anchors[kept] = anchor;
                kept += 1;
            }
        }
        self.anchors.truncate(kept);
    }

    /// Donne chaque case où il y a quelqu'un à la personne dont elle désigne le repère, et mesure les corps.
    fn share_out(&mut self, maps: Maps) {
        let grid = maps.grid;
        self.owners.clear();
        self.owners.resize(grid * grid, NOBODY);
        maps.touched(PERSON, &mut self.occupied);
        for (y, row) in self.occupied.chunks_exact(grid).enumerate() {
            for x in (0..grid).filter(|x| row[*x]) {
                let (from_x, from_y) = middle_of(x, y);
                let to_x = from_x + maps.at(VOTE, x, y) * VOTE_UNIT;
                let to_y = from_y + maps.at(VOTE + 1, x, y) * VOTE_UNIT;
                let miss = |anchor: &Anchor| (anchor.x - to_x).hypot(anchor.y - to_y);
                let nearest = self.anchors.iter_mut().enumerate().min_by(|a, b| miss(a.1).total_cmp(&miss(b.1)));
                let Some((number, anchor)) = nearest else { continue };
                // Un vote est d'autant moins précis qu'il vient de loin ; un vote vraiment à côté parle de quelqu'un que
                // le réseau n'a pas reconnu.
                if miss(anchor) < 8.0 + 0.35 * (anchor.x - from_x).hypot(anchor.y - from_y) {
                    self.owners[y * grid + x] = number as u8;
                    anchor.include(maps, x, y);
                }
            }
        }
    }
}

/// Aucune des huit cases voisines n'est plus haute.
fn is_summit(scores: &[f32], grid: usize, x: usize, y: usize) -> bool {
    let score = scores[y * grid + x];
    let rows = y.saturating_sub(1)..=(y + 1).min(grid - 1);
    let columns = x.saturating_sub(1)..=(x + 1).min(grid - 1);
    rows.flat_map(|row| columns.clone().map(move |column| (row, column))).all(|(row, column)| {
        let other = scores[row * grid + column];
        // À égalité, la première des deux l'emporte.
        if (row, column) < (y, x) { other < score } else { other <= score }
    })
}

/// Le milieu d'une case, en pixels.
fn middle_of(x: usize, y: usize) -> (f32, f32) {
    ((x as f32 + 0.5) * CELL as f32, (y as f32 + 0.5) * CELL as f32)
}

impl Anchor {
    fn read(maps: Maps, x: usize, y: usize, score: f32) -> Self {
        let at = |plane: usize| maps.at(plane, x, y);
        let (middle_x, middle_y) = middle_of(x, y);
        let (x, y) = (middle_x + at(PLACE), middle_y + at(PLACE + 1));
        let head =
            (at(HEADED) > 0.0).then(|| Head { x, y, half_width: at(AXES).exp(), half_height: at(AXES + 1).exp() });
        Self { x, y, score, head, body: [usize::MAX, usize::MAX, 0, 0] }
    }

    fn is_the_same_as(&self, other: &Self) -> bool {
        let reach = self.head.map_or(0.0, |head| head.half_width.min(head.half_height) / 2.0).max(CELL as f32 / 2.0);
        (self.x - other.x).hypot(self.y - other.y) < reach
    }

    /// Compte les points d'une case dans son corps.
    fn include(&mut self, maps: Maps, x: usize, y: usize) {
        let [left, top, right, bottom] = self.body;
        let (x, y) = (x * POINTS, y * POINTS);
        let last = POINTS - 1;
        // Une case en plein milieu n'apprend rien.
        if x >= left && x + last <= right && y >= top && y + last <= bottom {
            return;
        }
        for y in y..=y + last {
            for x in (x..=x + last).filter(|x| maps.point(PERSON, *x, y) > 0.0) {
                let [left, top, right, bottom] = self.body;
                self.body = [left.min(x), top.min(y), right.max(x), bottom.max(y)];
            }
        }
    }

    fn person(&self, maps: Maps, number: u8) -> Person {
        Person {
            body: self.rect(maps),
            head: self.head,
            confidence: probability(self.score),
            anchor: [self.x, self.y],
            number,
        }
    }

    fn rect(&self, maps: Maps) -> Rect {
        let [left, top, right, bottom] = self.body;
        if left > right {
            // Aucune case ne l'a désigné : on n'en connaît que la tête.
            let (half_width, half_height) =
                self.head.map_or((CELL as f32 / 2.0, CELL as f32 / 2.0), |head| (head.half_width, head.half_height));
            return Rect {
                x: self.x - half_width,
                y: self.y - half_height,
                width: 2.0 * half_width,
                height: 2.0 * half_height,
            };
        }
        // Le bord est quelque part entre le dernier point du corps et le suivant, ou celui de l'image s'il n'y en a plus.
        let last = maps.grid * POINTS - 1;
        let before = |point: usize| (point as f32 - 0.5).max(0.0) * PITCH as f32;
        let after = |point: usize| if point == last { (last + 1) as f32 } else { point as f32 + 0.5 } * PITCH as f32;
        let (x, y) = (before(left), before(top));
        Rect { x, y, width: after(right) - x, height: after(bottom) - y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::maps::{HEAD, PLANES};
    use crate::seen::{Center, Span};

    const GRID: usize = 16;
    const SIDE: f32 = (GRID * CELL) as f32;
    /// Une réponse nette, dans un sens ou dans l'autre.
    const SURE: f32 = 6.0;

    /// Ce que répondrait un réseau parfait devant des personnages en carton : un rectangle, et une ellipse pour la tête.
    struct Cardboard {
        values: Vec<f32>,
        decoder: Decoder,
    }

    /// À gauche, en haut, à droite, en bas ; puis le milieu et les demi-axes de la tête, si elle se voit.
    type Figure = ([f32; 4], Option<[f32; 4]>);

    impl Cardboard {
        /// Du premier, devant, au dernier, derrière.
        fn new(figures: &[Figure]) -> Self {
            let mut values = vec![0.0; PLANES * GRID * GRID];
            values[..ANCHOR * GRID * GRID].fill(-SURE);
            values[ANCHOR * GRID * GRID..(ANCHOR + 1) * GRID * GRID].fill(-9.0);
            let mut drawn = Self { values, decoder: Decoder::default() };
            for (body, head) in figures.iter().rev() {
                drawn.add(*body, *head);
            }
            drawn
        }

        fn set(&mut self, plane: usize, x: usize, y: usize, value: f32) {
            self.values[(plane * GRID + y) * GRID + x] = value;
        }

        fn add(&mut self, [left, top, right, bottom]: [f32; 4], head: Option<[f32; 4]>) {
            // Le repère d'un corps sans tête est au milieu de ce que l'image en montre.
            let middle = |from: f32, to: f32| (from.max(0.0) + to.min(SIDE)) / 2.0;
            let [aim_x, aim_y] = head.map_or([middle(left, right), middle(top, bottom)], |[x, y, ..]| [x, y]);
            for y in 0..GRID * POINTS {
                for x in 0..GRID * POINTS {
                    let (at_x, at_y) = ((x * PITCH) as f32, (y * PITCH) as f32);
                    let on_head = head.is_some_and(|[x, y, half_width, half_height]| {
                        ((at_x - x) / half_width).hypot((at_y - y) / half_height) < 1.0
                    });
                    // La valeur s'annule au bord exact, comme celle d'un réseau qui a appris.
                    let inside = (at_x - left).min(right - at_x).min(at_y - top).min(bottom - at_y);
                    if inside > -1.0 || on_head {
                        let point = y % POINTS * POINTS + x % POINTS;
                        let (cell_x, cell_y) = (x / POINTS, y / POINTS);
                        let value = if on_head { SURE } else { (4.0 * inside).clamp(-SURE, SURE) };
                        self.set(PERSON + point, cell_x, cell_y, value);
                        self.set(HEAD + point, cell_x, cell_y, if on_head { SURE } else { -SURE });
                        if value > 0.0 {
                            let (middle_x, middle_y) = middle_of(cell_x, cell_y);
                            self.set(VOTE, cell_x, cell_y, (aim_x - middle_x) / VOTE_UNIT);
                            self.set(VOTE + 1, cell_x, cell_y, (aim_y - middle_y) / VOTE_UNIT);
                        }
                    }
                }
            }
            let (x, y) = ((aim_x / CELL as f32) as usize, (aim_y / CELL as f32) as usize);
            let (middle_x, middle_y) = middle_of(x, y);
            self.set(ANCHOR, x, y, 3.0);
            self.set(PLACE, x, y, aim_x - middle_x);
            self.set(PLACE + 1, x, y, aim_y - middle_y);
            self.set(HEADED, x, y, if head.is_some() { SURE } else { -SURE });
            if let Some([.., half_width, half_height]) = head {
                self.set(AXES, x, y, half_width.ln());
                self.set(AXES + 1, x, y, half_height.ln());
            }
        }

        fn seen(&mut self) -> Seen<'_> {
            self.decoder.decode(Maps::packed(&self.values, GRID))
        }
    }

    fn assert_close(found: f32, expected: f32, within: f32) {
        assert!((found - expected).abs() <= within, "{found} au lieu de {expected}");
    }

    #[test]
    fn nobody_is_found_where_there_is_nobody() {
        let mut drawn = Cardboard::new(&[]);
        let seen = drawn.seen();
        assert!(seen.people.is_empty());
        let Center { person, head } = seen.center();
        assert!(person < 0.01 && head < 0.01);
    }

    #[test]
    fn someone_whole_is_measured() {
        let mut drawn = Cardboard::new(&[([20.0, 14.5, 41.5, 60.0], Some([31.3, 18.6, 3.0, 4.0]))]);
        let seen = drawn.seen();
        let [person] = seen.people else { panic!("{:?}", seen.people) };
        assert_close(person.confidence, 0.95, 0.01);
        let head = person.head.unwrap();
        for (found, expected) in [(head.x, 31.3), (head.y, 18.6), (head.half_width, 3.0), (head.half_height, 4.0)] {
            assert_close(found, expected, 1e-3);
        }
        let Rect { x, y, width, height } = person.body;
        for (found, expected) in [(x, 20.0), (y, 14.5), (x + width, 41.5), (y + height, 60.0)] {
            assert_close(found, expected, 1.0);
        }
        // Le réticule est au milieu, en (32 ; 32) : sur le corps, sous la tête.
        let Center { person, head } = seen.center();
        assert!(person > 0.95 && head < 0.05);
    }

    #[test]
    fn a_row_ends_where_the_body_does_to_a_fraction_of_a_pixel() {
        let mut drawn = Cardboard::new(&[([20.3, 14.0, 41.6, 60.0], None)]);
        let seen = drawn.seen();
        let person = seen.people[0];
        for y in [20.0, 31.5, 44.25] {
            let Span { left, right } = seen.row(&person, y).unwrap();
            assert_close(left, 20.3, 0.05);
            assert_close(right, 41.6, 0.05);
        }
        assert_eq!(seen.row(&person, 8.0), None, "au-dessus de lui");
        assert_eq!(seen.row(&person, -3.0), None, "hors de l'image");
        assert_eq!(seen.row(&person, SIDE + 3.0), None, "hors de l'image");
    }

    #[test]
    fn two_people_who_touch_are_told_apart() {
        let left = ([8.0, 20.0, 28.0, 62.0], Some([18.0, 24.0, 4.0, 5.0]));
        let right = ([28.0, 16.0, 50.0, 62.0], Some([39.0, 20.0, 4.0, 5.0]));
        let mut drawn = Cardboard::new(&[left, right]);
        let seen = drawn.seen();
        assert_eq!(seen.people.len(), 2);
        // Celui de droite est le plus près du réticule.
        let [first, second] = [seen.people[0], seen.people[1]];
        assert_close(first.aim()[0], 39.0, 1e-3);
        assert_close(second.aim()[0], 18.0, 1e-3);
        assert_close(first.body.x, 28.0, 1.0);
        assert_close(second.body.x + second.body.width, 28.0, 1.0);
        let spans = [first, second].map(|person| seen.row(&person, 40.0).unwrap());
        assert_close(spans[0].left, 28.0, 1.0);
        assert_close(spans[0].right, 50.0, 0.05);
        assert_close(spans[1].left, 8.0, 0.05);
        assert_close(spans[1].right, 28.0, 1.0);
    }

    #[test]
    fn a_hidden_head_is_not_invented() {
        let mut drawn = Cardboard::new(&[([24.0, 30.0, 40.0, 50.0], None)]);
        let seen = drawn.seen();
        let person = seen.people[0];
        assert_eq!(person.head, None);
        let [x, y] = person.aim();
        assert!(person.body.contains(x, y));
    }

    #[test]
    fn someone_cut_by_the_edge_of_the_image_goes_up_to_it() {
        let mut drawn = Cardboard::new(&[([-10.0, 20.0, 9.0, 90.0], None)]);
        let seen = drawn.seen();
        let person = seen.people[0];
        assert_eq!((person.body.x, person.body.y + person.body.height), (0.0, SIDE));
        assert_eq!(seen.row(&person, 50.0).unwrap().left, 0.0);
    }

    #[test]
    fn a_large_head_with_two_summits_is_one_person() {
        let mut drawn = Cardboard::new(&[([4.0, 4.0, 60.0, 63.0], Some([32.0, 24.0, 14.0, 18.0]))]);
        // Deux cases plus loin, un autre sommet désigne le même point.
        let (x, y) = (10, 6);
        let (middle_x, middle_y) = middle_of(x, y);
        for (plane, value) in [(ANCHOR, 2.0), (PLACE, 33.0 - middle_x), (PLACE + 1, 25.0 - middle_y), (HEADED, SURE)] {
            drawn.set(plane, x, y, value);
        }
        assert_eq!(drawn.seen().people.len(), 1);
    }

    #[test]
    fn a_body_nobody_claims_does_not_stretch_someone_else() {
        // Le réseau voit deux corps, mais n'a reconnu que le premier : le second vote pour un repère qui n'existe pas.
        let mut drawn = Cardboard::new(&[([4.0, 20.0, 16.0, 60.0], None), ([48.0, 20.0, 60.0, 60.0], None)]);
        drawn.set(ANCHOR, 13, 10, -SURE);
        let seen = drawn.seen();
        assert_eq!(seen.people.len(), 1);
        assert_close(seen.people[0].body.width, 12.0, 1.0);
    }
}
