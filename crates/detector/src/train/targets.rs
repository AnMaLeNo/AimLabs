//! Ce que le réseau devrait répondre pour un échantillon, et l'importance de chaque réponse.
//!
//! Chaque personne compte autant qu'une autre, qu'elle couvre dix pixels ou dix mille : sans cela, l'apprentissage ne
//! verrait pas les têtes de trois pixels, qui sont les plus difficiles.

use super::sample::Mark;
use super::view::View;
use crate::maps::{CELL, PITCH, POINTS, VOTE_UNIT};

/// Plans des masques à apprendre, comme dans [`maps`](crate::maps) : quelqu'un, puis une tête. 1 là où c'est vrai.
pub(super) const MASKS: usize = 2 * POINTS * POINTS;

/// L'importance des masques « quelqu'un » et « tête » dans chaque case.
pub(super) const FOCUS: usize = 0;
/// 1 dans la case d'un repère, 0 ailleurs, et son importance.
pub(super) const ANCHOR: usize = 2;
pub(super) const ANCHOR_FOCUS: usize = 3;
/// Autour d'un repère : si c'est une tête, sa place et ses demi-axes, chacun avec son importance.
pub(super) const NEAR: usize = 4;
pub(super) const HEADED: usize = 5;
pub(super) const PLACE_FOCUS: usize = 6;
pub(super) const PLACE: usize = 7;
pub(super) const AXES_FOCUS: usize = 9;
pub(super) const AXES: usize = 10;
/// L'importance du vote d'une case, puis le vote.
pub(super) const VOTE_FOCUS: usize = 12;
pub(super) const VOTE: usize = 13;
pub(super) const FIELDS: usize = 15;

/// L'importance de tout ce qui n'est pas quelqu'un, à côté de celle d'une personne, qui vaut 1. Trop faible, le réseau voit
/// quelqu'un dès qu'il hésite, sur les bras du joueur par exemple ; trop forte, il ne voit plus ceux qui sont loin.
const SCENERY_SHARE: f32 = 4.0;
/// En plus de leur part du décor, celle des mains du joueur et de son arme. Noyés dans le décor, les gants passaient pour
/// quelqu'un.
const HANDS_SHARE: f32 = 2.0;
/// Un bout de doigt au bord de l'image ne pèse pas autant que des mains entières : les cases qu'il faut pour cela.
const WHOLE_HANDS: f32 = 32.0;

/// Quelqu'un dont on voit moins que cela, en pixels, n'a pas à être trouvé.
pub(super) const LEAST_BODY: f32 = 4.0;
/// Une tête dont on voit moins que cela, en pixels et en part du corps visible, compte comme cachée.
const LEAST_HEAD: f32 = 1.0;
const LEAST_HEAD_SHARE: f32 = 0.02;

/// Quelqu'un tel qu'on le voit, en pixels depuis le coin supérieur gauche de l'image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Visible {
    /// Son numéro dans l'échantillon.
    pub person: usize,
    /// Pixels qu'il couvre.
    pub area: f32,
    /// À gauche, en haut, à droite, en bas.
    pub body: [f32; 4],
    /// Le milieu et les demi-axes de sa tête, si on la voit.
    pub head: Option<[f32; 4]>,
    /// Le point où viser : le milieu de la tête, ou le point du corps le plus proche de son milieu.
    pub anchor: [f32; 2],
}

/// Ce qu'on compte d'une surface en la parcourant, en points.
#[derive(Debug, Clone, Copy)]
struct Tally {
    count: f64,
    sum: [f64; 2],
    squares: [f64; 2],
    low: [usize; 2],
    high: [usize; 2],
}

impl Default for Tally {
    fn default() -> Self {
        Self { count: 0.0, sum: [0.0; 2], squares: [0.0; 2], low: [usize::MAX; 2], high: [0; 2] }
    }
}

impl Tally {
    /// Les points `from..to` de la ligne `y`.
    fn add(&mut self, from: usize, to: usize, y: usize) {
        let (count, middle, line) = ((to - from) as f64, (from + to - 1) as f64 / 2.0, y as f64);
        self.count += count;
        self.sum[0] += count * middle;
        self.sum[1] += count * line;
        self.squares[0] += count * (middle * middle + (count * count - 1.0) / 12.0);
        self.squares[1] += count * line * line;
        self.low = [self.low[0].min(from), self.low[1].min(y)];
        self.high = [self.high[0].max(to - 1), self.high[1].max(y)];
    }

    /// En pixels, comme tout ce qui suit, `density` disant combien de points il y en a par pixel.
    fn area(&self, density: f64) -> f32 {
        (self.count / (density * density)) as f32
    }

    fn middle(&self, density: f64) -> [f32; 2] {
        self.sum.map(|sum| (sum / self.count / density) as f32)
    }

    /// Les demi-axes de l'ellipse pleine qui s'étale autant : le double de l'écart type. Chaque point vaut un petit carré.
    fn axes(&self, density: f64) -> [f32; 2] {
        std::array::from_fn(|axis| {
            let mean = self.sum[axis] / self.count;
            let spread = (self.squares[axis] / self.count - mean * mean).max(0.0) + 1.0 / 12.0;
            (2.0 * spread.sqrt() / density) as f32
        })
    }

    /// À gauche, en haut, à droite, en bas : à mi-chemin des points voisins, qui n'en sont pas.
    fn bounds(&self, density: f64) -> [f32; 4] {
        let [left, top] = self.low.map(|low| ((low as f64 - 0.5) / density) as f32);
        let [right, bottom] = self.high.map(|high| ((high as f64 + 0.5) / density) as f32);
        [left, top, right, bottom]
    }
}

/// Ceux qu'on voit, même à peine.
pub(super) fn visible(view: View) -> Vec<Visible> {
    let density = view.density() as f64;
    let mut whole: Vec<Tally> = Vec::new();
    let mut heads: Vec<Tally> = Vec::new();
    for y in 0..view.density() * view.side {
        for run in view.row(y) {
            let Some(person) = run.mark.person() else { continue };
            if whole.len() <= person {
                whole.resize(person + 1, Tally::default());
                heads.resize(person + 1, Tally::default());
            }
            whole[person].add(run.from.into(), run.to.into(), y);
            if run.mark.is_head() {
                heads[person].add(run.from.into(), run.to.into(), y);
            }
        }
    }
    let seen = whole.iter().zip(&heads).enumerate().filter(|(_, (whole, _))| whole.count > 0.0);
    seen.map(|(person, (whole, head))| {
        let area = whole.area(density);
        let shown = head.count > 0.0 && head.area(density) >= LEAST_HEAD.max(LEAST_HEAD_SHARE * area);
        let head = shown.then(|| {
            let ([x, y], [half_width, half_height]) = (head.middle(density), head.axes(density));
            [x, y, half_width, half_height]
        });
        let anchor = head.map_or_else(|| nearest_of(view, person, whole.middle(density)), |[x, y, ..]| [x, y]);
        Visible { person, area, body: whole.bounds(density), head, anchor }
    })
    .collect()
}

/// Le point de `person` le plus proche de `middle` : le milieu de deux jambes n'est pas sur le corps.
fn nearest_of(view: View, person: usize, middle: [f32; 2]) -> [f32; 2] {
    let density = view.density() as f32;
    let [x, y] = middle.map(|value| value * density);
    let runs = (0..view.density() * view.side).flat_map(|row| view.row(row).map(move |run| (row as f32, run)));
    let points = runs
        .filter(|(_, run)| run.mark.person() == Some(person))
        .map(|(row, run)| [x.clamp(f32::from(run.from), f32::from(run.to - 1)), row]);
    let away = |point: &[f32; 2]| (point[0] - x).hypot(point[1] - y);
    let nearest = points.min_by(|a, b| away(a).total_cmp(&away(b)));
    nearest.map_or(middle, |point| point.map(|value| value / density))
}

/// Écrit les réponses attendues dans `masks` ([`MASKS`] plans) et `fields` ([`FIELDS`] plans), tous deux à zéro.
pub(super) fn write(view: View, masks: &mut [u8], fields: &mut [f32]) {
    let grid = view.side / CELL;
    let people = visible(view);
    write_masks(view, grid, masks);
    write_focus(&people, grid, fields);
    write_hands(view, grid, fields);
    write_anchors(&people, grid, fields);
    write_votes(view, &people, grid, fields);
}

/// Ce que montre l'image en chaque point de chaque case.
pub(super) fn write_masks(view: View, grid: usize, masks: &mut [u8]) {
    let step = PITCH * view.density();
    for y in 0..grid * POINTS {
        for run in view.row(y * step).filter(|run| run.mark.person().is_some()) {
            for x in usize::from(run.from).div_ceil(step)..usize::from(run.to).div_ceil(step) {
                let plane = y % POINTS * POINTS + x % POINTS;
                let cell = y / POINTS * grid + x / POINTS;
                masks[plane * grid * grid + cell] = 1;
                masks[(POINTS * POINTS + plane) * grid * grid + cell] = u8::from(run.mark.is_head());
            }
        }
    }
}

fn write_focus(people: &[Visible], grid: usize, fields: &mut [f32]) {
    let area = grid * grid;
    // Une part pour chaque personne et ses abords, et quelques-unes pour tout le décor.
    fields[FOCUS * area..(FOCUS + 2) * area].fill(SCENERY_SHARE / area as f32);
    let mut focus = |plane: usize, [left, top, right, bottom]: [f32; 4], margin: [f32; 2], share: f32| {
        let cells = |from: f32, to: f32, margin: f32| {
            let from = ((from - margin) / CELL as f32).floor().max(0.0) as usize;
            from..(((to + margin) / CELL as f32).ceil() as usize).min(grid)
        };
        let (columns, rows) = (cells(left, right, margin[0]), cells(top, bottom, margin[1]));
        let each = share / (columns.len() * rows.len()).max(1) as f32;
        for y in rows {
            for x in columns.clone() {
                fields[(FOCUS + plane) * area + y * grid + x] += each;
            }
        }
    };
    for person in people {
        let [left, top, right, bottom] = person.body;
        let margin = [(right - left) / 4.0 + CELL as f32, (bottom - top) / 8.0 + CELL as f32];
        focus(0, person.body, margin, 1.0);
        focus(1, person.body, margin, 0.5);
        if let Some([x, y, half_width, half_height]) = person.head {
            let head = [x - half_width, y - half_height, x + half_width, y + half_height];
            focus(1, head, [half_width + CELL as f32, half_height + CELL as f32], 1.0);
        }
    }
}

/// Insiste sur les cases où l'on voit les mains du joueur.
fn write_hands(view: View, grid: usize, fields: &mut [f32]) {
    let area = grid * grid;
    let side = CELL * view.density();
    let mut covered = vec![false; area];
    for y in 0..grid * side {
        for run in view.row(y).filter(|run| run.mark == Mark::HANDS) {
            covered[y / side * grid..][usize::from(run.from) / side..usize::from(run.to).div_ceil(side)].fill(true);
        }
    }
    let count = covered.iter().filter(|covered| **covered).count() as f32;
    for plane in fields[FOCUS * area..(FOCUS + 2) * area].chunks_exact_mut(area) {
        let covered = plane.iter_mut().zip(&covered).filter(|(_, covered)| **covered);
        covered.for_each(|(focus, _)| *focus += HANDS_SHARE / count.max(WHOLE_HANDS));
    }
}

impl Visible {
    /// Le rayon de sa tête, ou celui qu'elle aurait à peu près si elle est cachée.
    fn radius(&self) -> f32 {
        self.head.map_or(0.12 * self.area.sqrt(), |[.., half_width, half_height]| (half_width + half_height) / 2.0)
    }
}

fn write_anchors(people: &[Visible], grid: usize, fields: &mut [f32]) {
    let area = grid * grid;
    fields[ANCHOR_FOCUS * area..(ANCHOR_FOCUS + 1) * area].fill(1.0);
    let mut nearness = vec![0.0; area];
    for person in people {
        let [anchor_x, anchor_y] = person.anchor;
        let spread = (person.radius() / 3.0).clamp(0.6 * CELL as f32, 3.0 * CELL as f32);
        let reach = (3.0 * spread / CELL as f32).ceil() as usize;
        let home = person.anchor.map(|value| ((value / CELL as f32) as usize).min(grid - 1));
        let around = |home: usize| home.saturating_sub(reach)..(home + reach + 1).min(grid);
        let mut cells = Vec::new();
        for y in around(home[1]) {
            for x in around(home[0]) {
                let right = anchor_x - (x as f32 + 0.5) * CELL as f32;
                let down = anchor_y - (y as f32 + 0.5) * CELL as f32;
                let closeness = (-(right * right + down * down) / (2.0 * spread * spread)).exp();
                cells.push((y * grid + x, right, down, closeness));
            }
        }
        if person.area < LEAST_BODY {
            // Trop peu visible pour qu'on lui reproche de l'avoir vu, ou manqué.
            cells.iter().for_each(|(cell, ..)| fields[ANCHOR_FOCUS * area + cell] = 0.0);
            continue;
        }
        let total: f32 = cells.iter().map(|(.., closeness)| closeness).sum();
        for (cell, right, down, closeness) in cells {
            // La case voisine d'un repère n'est presque pas tenue de dire qu'il n'y est pas.
            let focus = &mut fields[ANCHOR_FOCUS * area + cell];
            *focus = focus.min((1.0 - closeness).powi(4));
            if closeness > nearness[cell] {
                nearness[cell] = closeness;
                let mut set = |field: usize, value: f32| fields[field * area + cell] = value;
                set(NEAR, closeness / total);
                // Un pixel d'écart compte moins sur une grande tête.
                set(PLACE_FOCUS, closeness / total / person.radius().max(1.0).sqrt());
                set(PLACE, right);
                set(PLACE + 1, down);
                set(HEADED, f32::from(person.head.is_some()));
                set(AXES_FOCUS, if person.head.is_some() { closeness / total } else { 0.0 });
                if let Some([.., half_width, half_height]) = person.head {
                    set(AXES, half_width.ln());
                    set(AXES + 1, half_height.ln());
                }
            }
        }
        let home = home[1] * grid + home[0];
        fields[ANCHOR * area + home] = 1.0;
    }
    for person in people.iter().filter(|person| person.area >= LEAST_BODY) {
        let home = person.anchor.map(|value| ((value / CELL as f32) as usize).min(grid - 1));
        fields[ANCHOR_FOCUS * area + home[1] * grid + home[0]] = 1.0;
    }
}

fn write_votes(view: View, people: &[Visible], grid: usize, fields: &mut [f32]) {
    let area = grid * grid;
    // Pour chaque personne, combien de pixels elle occupe dans chaque case.
    let mut held = vec![0_u8; people.len() * area];
    let density = view.density();
    for y in 0..view.side {
        for run in view.row(y * density) {
            let Some(slot) = people.iter().position(|visible| Some(visible.person) == run.mark.person()) else {
                continue;
            };
            for x in usize::from(run.from).div_ceil(density)..usize::from(run.to).div_ceil(density) {
                held[slot * area + y / CELL * grid + x / CELL] += 1;
            }
        }
    }
    let holder = |cell: usize| {
        let most = (0..people.len()).max_by_key(|slot| held[slot * area + cell])?;
        (held[most * area + cell] > 0).then_some(most)
    };
    let holders: Vec<Option<usize>> = (0..area).map(holder).collect();
    let mut counts = vec![0_usize; people.len()];
    holders.iter().flatten().for_each(|slot| counts[*slot] += 1);
    for (cell, slot) in holders.iter().enumerate().filter_map(|(cell, slot)| Some((cell, (*slot)?))) {
        let person = &people[slot];
        let right = person.anchor[0] - (cell % grid * CELL + CELL / 2) as f32;
        let down = person.anchor[1] - (cell / grid * CELL + CELL / 2) as f32;
        // Se tromper d'une tête compte autant de près que de loin.
        let scale = VOTE_UNIT / (2.0 * person.radius()).max(CELL as f32);
        fields[VOTE_FOCUS * area + cell] = scale / counts[slot] as f32;
        fields[VOTE * area + cell] = right / VOTE_UNIT;
        fields[(VOTE + 1) * area + cell] = down / VOTE_UNIT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::Decoder;
    use crate::maps::{self, Maps, PLANES};
    use crate::seen::Person;
    use crate::train::{Sample, Score};

    const SIDE: usize = 96;
    const DENSITY: usize = 4;

    /// Un corps et une tête en rectangles, `[gauche, haut, droite, bas]` en pixels. Le premier est devant.
    fn sample(people: &[([f32; 4], Option<[f32; 4]>)]) -> Sample {
        let points = SIDE * DENSITY;
        let inside = |[left, top, right, bottom]: [f32; 4], x: f32, y: f32| {
            (left..right).contains(&x) && (top..bottom).contains(&y)
        };
        let shown = |index: usize| {
            let (x, y) = ((index % points) as f32 / DENSITY as f32, (index / points) as f32 / DENSITY as f32);
            people.iter().enumerate().find_map(|(person, (body, head))| {
                let on_head = head.is_some_and(|head| inside(head, x, y));
                let mark = if on_head { Mark::head(person as u8) } else { Mark::body(person as u8) };
                (on_head || inside(*body, x, y)).then_some(mark)
            })
        };
        let marks: Vec<Mark> = (0..points * points).map(|index| shown(index).unwrap_or_default()).collect();
        Sample::new(SIDE, vec![0; 3 * SIDE * SIDE], &marks, vec![15.0; people.len()])
    }

    fn answers(view: View) -> (Vec<u8>, Vec<f32>) {
        let area = (view.side / CELL).pow(2);
        let (mut masks, mut fields) = (vec![0; MASKS * area], vec![0.0; FIELDS * area]);
        write(view, &mut masks, &mut fields);
        (masks, fields)
    }

    /// Ce que répondrait un réseau qui a tout appris.
    fn perfect(view: View) -> Vec<f32> {
        let area = (view.side / CELL).pow(2);
        let (masks, fields) = answers(view);
        let sure = |yes: bool| if yes { 6.0 } else { -6.0 };
        let mut maps: Vec<f32> = masks.iter().map(|mask| sure(*mask == 1)).collect();
        for (plane, field) in [(maps::ANCHOR, ANCHOR), (maps::HEADED, HEADED)] {
            assert_eq!(maps.len(), plane * area);
            maps.extend(fields[field * area..][..area].iter().map(|value| sure(*value == 1.0)));
        }
        maps.extend_from_slice(&fields[PLACE * area..][..2 * area]);
        maps.extend_from_slice(&fields[AXES * area..][..2 * area]);
        maps.extend_from_slice(&fields[VOTE * area..][..2 * area]);
        assert_eq!(maps.len(), PLANES * area);
        maps
    }

    fn assert_close<const N: usize>(found: [f32; N], expected: [f32; N], within: f32) {
        assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() <= within), "{found:?} au lieu de {expected:?}");
    }

    #[test]
    fn what_shows_is_measured_to_a_fraction_of_a_pixel() {
        let sample = sample(&[([30.0, 30.0, 50.0, 80.0], Some([35.5, 20.0, 43.5, 30.0]))]);
        let [person] = visible(View::centered(&sample, SIDE))[..] else { panic!("une personne") };
        assert_close(person.body, [30.0, 20.0, 50.0, 80.0], 0.13);
        assert_eq!(person.area, 20.0 * 50.0 + 8.0 * 10.0);
        // Un rectangle s'étale comme l'ellipse dont les demi-axes valent 1 / √3 de ses côtés.
        assert_close(person.head.unwrap(), [39.5, 25.0, 8.0 / 3.0_f32.sqrt(), 10.0 / 3.0_f32.sqrt()], 0.13);
        assert_eq!(person.anchor, person.head.map(|[x, y, ..]| [x, y]).unwrap());
    }

    #[test]
    fn a_mirrored_view_shows_the_mirror_image() {
        let sample = sample(&[([30.0, 30.0, 50.0, 80.0], Some([35.5, 20.0, 43.5, 30.0]))]);
        let view = View { sample: &sample, left: 8, top: 4, side: 64, mirrored: true };
        let [person] = visible(view)[..] else { panic!("une personne") };
        // L'abscisse x devient 64 - (x - 8).
        assert_close(person.body, [22.0, 16.0, 42.0, 64.0], 0.26);
        assert_close(person.anchor, [32.5, 21.0], 0.13);
        assert!(view.at(32.0, 20.0).is_head());
        assert_eq!(view.at(43.0, 40.0), Mark::NOTHING);
    }

    #[test]
    fn a_body_without_a_head_is_aimed_at_on_the_body() {
        // Deux jambes : leur milieu est entre elles.
        let legs = [([30.0, 20.0, 34.0, 70.0], None), ([44.0, 20.0, 50.0, 70.0], None)];
        let sample = sample(&legs);
        let one_body = Sample { surface: merged(&sample), ..sample };
        let view = View::centered(&one_body, SIDE);
        let [person] = visible(view)[..] else { panic!("une personne") };
        assert_eq!(person.head, None);
        let [x, y] = person.anchor;
        assert_eq!(view.at(x, y).person(), Some(0), "{x} ; {y}");
        assert_close([y], [45.0], 0.3);
    }

    /// Tout le monde n'est plus que la personne 0.
    fn merged(sample: &Sample) -> crate::train::sample::Surface {
        let points = SIDE * DENSITY;
        let mut marks = vec![Mark::NOTHING; points * points];
        for y in 0..points {
            for run in sample.surface.row(y) {
                marks[y * points + usize::from(run.from)..y * points + usize::from(run.to)].fill(Mark::body(0));
            }
        }
        Sample::new(SIDE, vec![0; 3 * SIDE * SIDE], &marks, vec![15.0]).surface
    }

    #[test]
    fn a_sliver_of_head_counts_as_hidden() {
        let sample = sample(&[([30.0, 30.0, 50.0, 80.0], Some([40.0, 29.0, 40.5, 30.0]))]);
        assert_eq!(visible(View::centered(&sample, SIDE))[0].head, None);
    }

    #[test]
    fn the_mask_says_what_is_exactly_under_the_reticle() {
        // La tête s'arrête juste à droite du milieu de l'image, puis juste à gauche.
        for (right, expected) in [(48.25, 1), (48.0, 0)] {
            let sample = sample(&[([40.0, 50.0, 60.0, 90.0], Some([44.0, 40.0, right, 50.0]))]);
            let (masks, _) = answers(View::centered(&sample, SIDE));
            let grid = SIDE / CELL;
            let middle = grid * POINTS / 2;
            let plane = POINTS * POINTS + middle % POINTS * POINTS + middle % POINTS;
            assert_eq!(masks[(plane * grid + middle / POINTS) * grid + middle / POINTS], expected);
        }
    }

    #[test]
    fn the_hands_are_nobody_and_weigh_more_than_the_scenery() {
        // Les mains couvrent douze cases sur huit.
        let points = SIDE * DENSITY;
        let on_hands = |index: usize| index % points >= 48 * DENSITY && index / points >= 64 * DENSITY;
        let mark = |index: usize| if on_hands(index) { Mark::HANDS } else { Mark::NOTHING };
        let marks: Vec<Mark> = (0..points * points).map(mark).collect();
        let sample = Sample::new(SIDE, vec![0; 3 * SIDE * SIDE], &marks, vec![]);
        let view = View::centered(&sample, SIDE);
        assert!(visible(view).is_empty());
        let (masks, fields) = answers(view);
        assert!(masks.iter().all(|mask| *mask == 0));
        let area = (SIDE / CELL).pow(2);
        for plane in fields[FOCUS * area..(FOCUS + 2) * area].chunks_exact(area) {
            assert!((plane.iter().sum::<f32>() - SCENERY_SHARE - HANDS_SHARE).abs() < 1e-3);
            assert!(plane[area - 1] > 2.0 * plane[0]);
        }
    }

    #[test]
    fn a_network_that_learned_everything_is_judged_perfect() {
        // Les deux premiers se recouvrent ; leur frontière tombe entre deux cases, qui ne sont chacune qu'à une personne.
        let sample = sample(&[
            ([20.0, 40.0, 40.0, 90.0], Some([25.0, 30.0, 33.0, 40.0])),
            ([36.0, 40.0, 60.0, 90.0], Some([44.0, 22.0, 53.0, 40.0])),
            ([70.0, 50.0, 90.0, 90.0], None),
        ]);
        let view = View::centered(&sample, SIDE);
        let maps = perfect(view);
        let mut decoder = Decoder::default();
        let seen = decoder.decode(Maps::packed(&maps, SIDE / CELL));
        assert_eq!(seen.people.len(), 3);
        for truth in visible(view) {
            let away = |person: &&Person| {
                let [x, y] = person.aim();
                (x - truth.anchor[0]).hypot(y - truth.anchor[1])
            };
            let found = seen.people.iter().min_by(|a, b| away(a).total_cmp(&away(b))).unwrap();
            assert!(away(&found) < 1e-3, "{:?}", found.aim());
            let [left, top, right, bottom] = truth.body;
            let body = found.body;
            assert_close([body.x, body.y, body.x + body.width, body.y + body.height], [left, top, right, bottom], 1.0);
            assert_eq!(found.head.is_some(), truth.head.is_some());
        }
        let mut score = Score::default();
        score.add(&sample, &seen);
        let row = score.rows()[0];
        assert_eq!(row.found, 1.0);
        assert!(row.head_error < 1e-3);
        assert_eq!((row.head_recall, row.head_false, row.body_recall, row.body_false), (1.0, 0.0, 1.0, 0.0));
    }
}
