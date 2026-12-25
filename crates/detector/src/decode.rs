//! De la sortie du réseau aux personnes : qui est là, et quelles cases de l'image sont à qui.
//!
//! Le réseau désigne le repère de chacun par un sommet, et chaque case où il y a quelqu'un vote pour le sien. Il lui arrive de
//! bien voir quelqu'un sans savoir situer son repère à une case près, comme une épaule qui dépasse d'un mur : aucun sommet
//! ne sort alors du lot, et ce sont ses cases qui font exister cette personne.

use crate::maps::{ANCHOR, AXES, CELL, HEAD, HEADED, Maps, NOBODY, PERSON, PITCH, PLACE, POINTS, VOTE, VOTE_UNIT};
use crate::seen::{Head, Person, Rect, Seen, probability};

/// Le plus de personnes rendues pour une image.
const CROWD: usize = 32;
/// Un sommet moins sûr que cela n'est pas retenu : un logarithme de cote, soit une probabilité de 0,35. Plus bas, quelqu'un
/// dont on voit mal où est la tête en aurait deux.
const FAINTEST: f32 = -0.62;
/// Pour exister sans sommet, il faut que ses points disent en moyenne aussi fort que cela qu'il y a quelqu'un : une probabilité
/// de 0,88. Quand le réseau se trompe sur les mains du joueur, c'est par taches où quelques points sont sûrs et le reste hésite.
const SURE: f32 = 2.0;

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
    /// Celles dont le vote ne désigne personne.
    strays: Vec<Cell>,
    /// Celles qui viennent de trouver leur propriétaire, et dont il reste à regarder les voisines.
    ahead: Vec<Cell>,
}

/// Une case : sa colonne et sa ligne.
type Cell = [usize; 2];

/// Le repère de quelqu'un.
#[derive(Debug, Clone, Copy)]
struct Anchor {
    x: f32,
    y: f32,
    head: Option<Head>,
    /// À quel point c'est quelqu'un : ce que dit son sommet, ou le plus affirmatif de ses points.
    score: f32,
    /// Un sommet le désigne. Sinon, il est au milieu des votes de ses cases, dont voici le compte.
    is_summit: bool,
    votes: u32,
    /// Ce qu'on voit de son corps, en points : à gauche, en haut, à droite, en bas. Vide tant qu'aucun point n'est à lui.
    body: [usize; 4],
}

impl Decoder {
    pub fn decode<'a>(&'a mut self, maps: Maps<'a>) -> Seen<'a> {
        self.find_anchors(maps);
        self.share_out(maps);
        self.gather_strays(maps);
        self.people.clear();
        for (number, anchor) in self.anchors.iter().enumerate() {
            let number = number as u8;
            if anchor.is_summit || anchor.sureness(maps, &self.owners, number) >= SURE {
                self.people.push(anchor.person(maps, &self.owners, number));
            }
        }
        let reticle = (maps.grid * CELL) as f32 / 2.0;
        let away = |person: &Person| (person.anchor[0] - reticle).hypot(person.anchor[1] - reticle);
        self.people.sort_unstable_by(|a, b| away(a).total_cmp(&away(b)));
        Seen { people: &self.people, maps, owners: &self.owners }
    }

    /// Les sommets du plan des repères, du plus sûr au moins sûr.
    fn find_anchors(&mut self, maps: Maps) {
        self.anchors.clear();
        maps.copy(ANCHOR, &mut self.scores);
        for (y, row) in self.scores.chunks_exact(maps.grid).enumerate() {
            for (x, score) in row.iter().copied().enumerate() {
                if score > FAINTEST && is_summit(&self.scores, maps.grid, [x, y]) {
                    self.anchors.push(Anchor::read(maps, [x, y], score));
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
        self.owners.clear();
        self.owners.resize(maps.grid * maps.grid, NOBODY);
        self.strays.clear();
        maps.touched(PERSON, &mut self.occupied);
        for (y, row) in self.occupied.chunks_exact(maps.grid).enumerate() {
            for x in (0..maps.grid).filter(|x| row[*x]) {
                match designated(&self.anchors, middle_of([x, y]), vote(maps, [x, y])) {
                    Some(number) => {
                        self.owners[y * maps.grid + x] = number as u8;
                        self.anchors[number].include(maps, [x, y]);
                    }
                    None => self.strays.push([x, y]),
                }
            }
        }
    }

    /// Les cases égarées qui touchent quelqu'un sont à lui, de proche en proche. Celles qui restent sont quelqu'un d'autre.
    fn gather_strays(&mut self, maps: Maps) {
        let strays = std::mem::take(&mut self.strays);
        for cell in strays.iter().copied() {
            let owner = neighbours(maps.grid, cell).map(|other| self.owners[index(maps.grid, other)]);
            if let Some(number) = owner.filter(|_| self.is_free(maps.grid, cell)).find(|owner| *owner != NOBODY) {
                self.spread(maps, cell, number);
            }
        }
        for cell in strays.iter().copied() {
            if self.is_free(maps.grid, cell) && self.anchors.len() < CROWD {
                self.anchors.push(Anchor::default());
                self.spread(maps, cell, self.anchors.len() as u8 - 1);
            }
        }
        self.strays = strays;
    }

    /// Donne à quelqu'un cette case libre, et de proche en proche toutes celles qui la touchent.
    fn spread(&mut self, maps: Maps, cell: Cell, number: u8) {
        self.owners[index(maps.grid, cell)] = number;
        self.ahead.push(cell);
        while let Some(cell) = self.ahead.pop() {
            self.anchors[usize::from(number)].include(maps, cell);
            for other in neighbours(maps.grid, cell) {
                if self.is_free(maps.grid, other) {
                    self.owners[index(maps.grid, other)] = number;
                    self.ahead.push(other);
                }
            }
        }
    }

    /// Il y a quelqu'un dans cette case, et on ne sait pas encore qui.
    fn is_free(&self, grid: usize, cell: Cell) -> bool {
        self.occupied[index(grid, cell)] && self.owners[index(grid, cell)] == NOBODY
    }
}

/// Le numéro du repère que désigne une case, d'après son milieu et le point pour lequel elle vote.
fn designated(anchors: &[Anchor], from: [f32; 2], to: [f32; 2]) -> Option<usize> {
    let numbered = anchors.iter().enumerate().map(|(number, anchor)| (number, anchor, anchor.away(to)));
    let (number, anchor, miss) = numbered.min_by(|a, b| a.2.total_cmp(&b.2))?;
    // Un vote est d'autant moins précis qu'il vient de loin ; un vote vraiment à côté parle de quelqu'un d'autre.
    (miss < 8.0 + 0.35 * anchor.away(from)).then_some(number)
}

/// Le point pour lequel vote une case, en pixels.
fn vote(maps: Maps, [x, y]: Cell) -> [f32; 2] {
    let [middle_x, middle_y] = middle_of([x, y]);
    [middle_x + maps.at(VOTE, x, y) * VOTE_UNIT, middle_y + maps.at(VOTE + 1, x, y) * VOTE_UNIT]
}

/// Aucune des huit cases voisines n'est plus haute.
fn is_summit(scores: &[f32], grid: usize, cell: Cell) -> bool {
    let own = index(grid, cell);
    // À égalité, la première des deux l'emporte.
    neighbours(grid, cell)
        .map(|other| index(grid, other))
        .all(|other| if other < own { scores[other] < scores[own] } else { scores[other] <= scores[own] })
}

fn index(grid: usize, [x, y]: Cell) -> usize {
    y * grid + x
}

/// Les cases autour de celle-ci, et elle-même.
fn neighbours(grid: usize, [x, y]: Cell) -> impl Iterator<Item = Cell> {
    // Avant la première colonne ou la première ligne, le numéro repart du plus grand : il sort de l'image comme les autres.
    let around = (0..9).map(move |step| [(x + step % 3).wrapping_sub(1), (y + step / 3).wrapping_sub(1)]);
    around.filter(move |[x, y]| *x < grid && *y < grid)
}

/// Le milieu d'une case, en pixels.
fn middle_of([x, y]: Cell) -> [f32; 2] {
    [(x as f32 + 0.5) * CELL as f32, (y as f32 + 0.5) * CELL as f32]
}

/// Les points d'une case, en points.
fn points_of([x, y]: Cell) -> impl Iterator<Item = (usize, usize)> {
    (0..POINTS * POINTS).map(move |point| (x * POINTS + point % POINTS, y * POINTS + point / POINTS))
}

impl Default for Anchor {
    /// Celui de quelqu'un dont on ne sait encore rien.
    fn default() -> Self {
        let body = [usize::MAX, usize::MAX, 0, 0];
        Self { x: 0.0, y: 0.0, head: None, score: FAINTEST, is_summit: false, votes: 0, body }
    }
}

impl Anchor {
    /// Celui que désigne le sommet de cette case.
    fn read(maps: Maps, cell: Cell, score: f32) -> Self {
        let at = |plane: usize| maps.at(plane, cell[0], cell[1]);
        let [middle_x, middle_y] = middle_of(cell);
        let (x, y) = (middle_x + at(PLACE), middle_y + at(PLACE + 1));
        let head =
            (at(HEADED) > 0.0).then(|| Head { x, y, half_width: at(AXES).exp(), half_height: at(AXES + 1).exp() });
        Self { x, y, head, score, is_summit: true, ..Self::default() }
    }

    /// À combien de pixels est ce point.
    fn away(&self, [x, y]: [f32; 2]) -> f32 {
        // Pas `hypot`, dix fois plus lent : il y a un calcul par case.
        ((self.x - x) * (self.x - x) + (self.y - y) * (self.y - y)).sqrt()
    }

    fn is_the_same_as(&self, other: &Self) -> bool {
        let reach = self.head.map_or(0.0, |head| head.half_width.min(head.half_height) / 2.0).max(CELL as f32 / 2.0);
        self.away([other.x, other.y]) < reach
    }

    /// Ajoute une case à son corps.
    fn include(&mut self, maps: Maps, cell: Cell) {
        if !self.is_summit {
            let [x, y] = vote(maps, cell);
            self.votes += 1;
            self.x += (x - self.x) / self.votes as f32;
            self.y += (y - self.y) / self.votes as f32;
        }
        let [x, y] = cell.map(|at| at * POINTS);
        self.score = self.score.max(maps.point(PERSON, x + POINTS / 2, y + POINTS / 2));
        let [left, top, right, bottom] = self.body;
        let last = POINTS - 1;
        // Une case en plein milieu n'apprend rien de plus.
        if x >= left && x + last <= right && y >= top && y + last <= bottom {
            return;
        }
        for (x, y) in points_of(cell) {
            let value = maps.point(PERSON, x, y);
            if value > 0.0 {
                let [left, top, right, bottom] = self.body;
                self.body = [left.min(x), top.min(y), right.max(x), bottom.max(y)];
                self.score = self.score.max(value);
            }
        }
    }

    fn person(&self, maps: Maps, owners: &[u8], number: u8) -> Person {
        let head = if self.is_summit { self.head } else { self.head_in(maps, owners, number) };
        let anchor = head.map_or_else(|| self.on_body(maps, owners, number), |head| [head.x, head.y]);
        Person { body: self.rect(maps), head, confidence: probability(self.score), anchor, number }
    }

    /// Les points de son corps, en points.
    fn surface<'a>(
        &self,
        maps: Maps<'a>,
        owners: &'a [u8],
        number: u8,
    ) -> impl Iterator<Item = (usize, usize)> + use<'a> {
        let [left, top, right, bottom] = self.body.map(|edge| edge / POINTS);
        let cells = (top..=bottom).flat_map(move |y| (left..=right).map(move |x| [x, y]));
        let own = cells.filter(move |cell| owners[index(maps.grid, *cell)] == number);
        own.flat_map(points_of).filter(move |(x, y)| maps.point(PERSON, *x, *y) > 0.0)
    }

    /// Ce que disent ses points, en moyenne : un logarithme de cote.
    fn sureness(&self, maps: Maps, owners: &[u8], number: u8) -> f32 {
        let values = self.surface(maps, owners, number).map(|(x, y)| maps.point(PERSON, x, y));
        let (sum, count) = values.fold((0.0, 0.0), |(sum, count), value| (sum + value, count + 1.0));
        sum / count
    }

    /// Sa tête, d'après les points qui en sont une : la même ellipse que celle que le réseau apprend à donner.
    fn head_in(&self, maps: Maps, owners: &[u8], number: u8) -> Option<Head> {
        let (mut count, mut sum, mut squares) = (0.0, [0.0; 2], [0.0; 2]);
        for (x, y) in self.surface(maps, owners, number).filter(|(x, y)| maps.point(HEAD, *x, *y) > 0.0) {
            count += 1.0;
            for (axis, at) in [x, y].into_iter().enumerate() {
                let at = (at * PITCH) as f32;
                sum[axis] += at;
                squares[axis] += at * at;
            }
        }
        let middle = sum.map(|sum| sum / count);
        let half = |axis: usize| {
            let spread = (squares[axis] / count - middle[axis] * middle[axis]).max(0.0) + 1.0 / 12.0;
            2.0 * spread.sqrt()
        };
        (count > 0.0).then(|| Head { x: middle[0], y: middle[1], half_width: half(0), half_height: half(1) })
    }

    /// Où viser un corps sans tête : son repère, ou le point du corps qui en est le plus près.
    fn on_body(&self, maps: Maps, owners: &[u8], number: u8) -> [f32; 2] {
        let limit = maps.grid * POINTS - 1;
        let [x, y] = [self.x, self.y].map(|at| ((at / PITCH as f32).round().max(0.0) as usize).min(limit));
        if maps.point(PERSON, x, y) > 0.0 {
            return [self.x, self.y];
        }
        let points = self.surface(maps, owners, number).map(|(x, y)| [x, y].map(|at| (at * PITCH) as f32));
        points.min_by(|a, b| self.away(*a).total_cmp(&self.away(*b))).unwrap_or([self.x, self.y])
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
    const CLEAR: f32 = 6.0;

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
            values[..ANCHOR * GRID * GRID].fill(-CLEAR);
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
                        let value = if on_head { CLEAR } else { (4.0 * inside).clamp(-CLEAR, CLEAR) };
                        self.set(PERSON + point, cell_x, cell_y, value);
                        self.set(HEAD + point, cell_x, cell_y, if on_head { CLEAR } else { -CLEAR });
                        if value > 0.0 {
                            let [middle_x, middle_y] = middle_of([cell_x, cell_y]);
                            self.set(VOTE, cell_x, cell_y, (aim_x - middle_x) / VOTE_UNIT);
                            self.set(VOTE + 1, cell_x, cell_y, (aim_y - middle_y) / VOTE_UNIT);
                        }
                    }
                }
            }
            let (x, y) = ((aim_x / CELL as f32) as usize, (aim_y / CELL as f32) as usize);
            let [middle_x, middle_y] = middle_of([x, y]);
            self.set(ANCHOR, x, y, 3.0);
            self.set(PLACE, x, y, aim_x - middle_x);
            self.set(PLACE + 1, x, y, aim_y - middle_y);
            self.set(HEADED, x, y, if head.is_some() { CLEAR } else { -CLEAR });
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
        assert!(person.confidence > 0.95);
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
        let [middle_x, middle_y] = middle_of([x, y]);
        for (plane, value) in [(ANCHOR, 2.0), (PLACE, 33.0 - middle_x), (PLACE + 1, 25.0 - middle_y), (HEADED, CLEAR)] {
            drawn.set(plane, x, y, value);
        }
        assert_eq!(drawn.seen().people.len(), 1);
    }

    #[test]
    fn someone_the_network_sees_but_cannot_place_is_found_by_the_votes() {
        let head = [54.0, 24.0, 3.0, 4.0];
        let mut drawn = Cardboard::new(&[
            ([4.0, 20.0, 16.0, 60.0], None),
            ([48.0, 20.0, 60.0, 60.0], Some(head)),
            ([28.0, 8.0, 36.0, 20.0], None),
        ]);
        // Aucun sommet pour les deux derniers.
        drawn.set(ANCHOR, 13, 6, -CLEAR);
        drawn.set(ANCHOR, 8, 3, -CLEAR);
        let seen = drawn.seen();
        assert_eq!(seen.people.len(), 3);
        let at = |x: f32| *seen.people.iter().find(|person| person.body.contains(x, person.aim()[1])).unwrap();
        // Le corps du premier ne s'étend pas sur celui du second.
        assert_close(at(10.0).body.width, 12.0, 1.0);
        let second = at(54.0);
        assert!(second.confidence > 0.9);
        let found = second.head.expect("elle se voit");
        for (found, expected) in [found.x, found.y, found.half_width, found.half_height].into_iter().zip(head) {
            assert_close(found, expected, 0.5);
        }
        let third = at(32.0);
        assert_eq!(third.head, None);
        assert!(third.body.contains(third.aim()[0], third.aim()[1]));
    }

    #[test]
    fn stray_votes_in_the_middle_of_someone_do_not_make_someone_else() {
        let mut drawn = Cardboard::new(&[([20.0, 14.0, 44.0, 62.0], Some([32.0, 18.0, 3.0, 4.0]))]);
        for (x, y) in [(6, 12), (7, 12), (8, 12), (7, 13), (8, 13), (8, 14)] {
            drawn.set(VOTE, x, y, 3.0);
        }
        let seen = drawn.seen();
        let [person] = seen.people else { panic!("{:?}", seen.people) };
        assert_eq!(seen.owners[13 * GRID + 7], person.number, "la case reste à celui qui l'entoure");
        assert_close(person.body.height, 48.0, 1.0);
    }

    #[test]
    fn a_body_without_a_head_is_aimed_at_on_the_body() {
        // Le repère est entre les deux jambes.
        let mut drawn = Cardboard::new(&[([20.0, 20.0, 28.0, 60.0], None)]);
        drawn.set(PLACE, 6, 10, 12.0);
        let seen = drawn.seen();
        let [x, y] = seen.people[0].aim();
        assert!((20.0..=28.0).contains(&x) && (20.0..=60.0).contains(&y), "{x} {y}");
    }
}
