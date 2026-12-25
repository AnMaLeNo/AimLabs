//! Ce que le réseau devrait répondre pour un échantillon, et l'importance de chaque réponse.
//!
//! Chaque personne compte autant qu'une autre, qu'elle couvre dix pixels ou dix mille : sans cela, l'apprentissage ne
//! verrait pas les têtes de trois pixels, qui sont les plus difficiles.

use super::view::{DENSITY, View};
use crate::maps::{CELL, PITCH, POINTS, VOTE_UNIT};

/// Plans des masques à apprendre, comme dans [`maps`](crate::maps) : quelqu'un, puis une tête. 1 là où c'est vrai.
pub(super) const MASKS: usize = 2 * POINTS * POINTS;

/// L'importance des masques « quelqu'un » et « tête » dans chaque case.
pub(super) const FOCUS: usize = 0;
/// 1 dans la case d'un repère, 0 ailleurs, et son importance.
pub(super) const ANCHOR: usize = 2;
pub(super) const ANCHOR_FOCUS: usize = 3;
/// Autour d'un repère : l'importance de ce qui suit, puis si c'est une tête, sa place et ses demi-axes.
pub(super) const NEAR: usize = 4;
pub(super) const HEADED: usize = 5;
pub(super) const PLACE: usize = 6;
/// L'importance d'un demi-axe : nulle si le repère n'est pas une tête.
pub(super) const AXES_FOCUS: usize = 8;
pub(super) const AXES: usize = 9;
/// L'importance du vote d'une case, puis le vote.
pub(super) const VOTE_FOCUS: usize = 11;
pub(super) const VOTE: usize = 12;
pub(super) const FIELDS: usize = 14;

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

    /// En pixels, comme tout ce qui suit.
    fn area(&self) -> f32 {
        (self.count / (DENSITY * DENSITY) as f64) as f32
    }

    fn middle(&self) -> [f32; 2] {
        self.sum.map(|sum| (sum / self.count / DENSITY as f64) as f32)
    }

    /// Les demi-axes de l'ellipse pleine qui s'étale autant : le double de l'écart type. Chaque point vaut un petit carré.
    fn axes(&self) -> [f32; 2] {
        std::array::from_fn(|axis| {
            let mean = self.sum[axis] / self.count;
            let spread = (self.squares[axis] / self.count - mean * mean).max(0.0) + 1.0 / 12.0;
            (2.0 * spread.sqrt() / DENSITY as f64) as f32
        })
    }

    /// À gauche, en haut, à droite, en bas : à mi-chemin des points voisins, qui n'en sont pas.
    fn bounds(&self) -> [f32; 4] {
        let [left, top] = self.low.map(|low| (low as f32 - 0.5) / DENSITY as f32);
        let [right, bottom] = self.high.map(|high| (high as f32 + 0.5) / DENSITY as f32);
        [left, top, right, bottom]
    }
}

/// Ceux qu'on voit, même à peine.
pub(super) fn visible(view: View) -> Vec<Visible> {
    let mut whole: Vec<Tally> = Vec::new();
    let mut heads: Vec<Tally> = Vec::new();
    for y in 0..DENSITY * view.side {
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
        let area = whole.area();
        let shown = head.count > 0.0 && head.area() >= LEAST_HEAD.max(LEAST_HEAD_SHARE * area);
        let head = shown.then(|| {
            let ([x, y], [half_width, half_height]) = (head.middle(), head.axes());
            [x, y, half_width, half_height]
        });
        let anchor = head.map_or_else(|| nearest_of(view, person, whole.middle()), |[x, y, ..]| [x, y]);
        Visible { person, area, body: whole.bounds(), head, anchor }
    })
    .collect()
}

/// Le point de `person` le plus proche de `middle` : le milieu de deux jambes n'est pas sur le corps.
fn nearest_of(view: View, person: usize, middle: [f32; 2]) -> [f32; 2] {
    let [x, y] = middle.map(|value| value * DENSITY as f32);
    let runs = (0..DENSITY * view.side).flat_map(|row| view.row(row).map(move |run| (row as f32, run)));
    let points = runs
        .filter(|(_, run)| run.mark.person() == Some(person))
        .map(|(row, run)| [x.clamp(f32::from(run.from), f32::from(run.to - 1)), row]);
    let away = |point: &[f32; 2]| (point[0] - x).hypot(point[1] - y);
    let nearest = points.min_by(|a, b| away(a).total_cmp(&away(b)));
    nearest.map_or(middle, |point| point.map(|value| value / DENSITY as f32))
}

/// Écrit les réponses attendues dans `masks` ([`MASKS`] plans) et `fields` ([`FIELDS`] plans), tous deux à zéro.
pub(super) fn write(view: View, masks: &mut [u8], fields: &mut [f32]) {
    let grid = view.side / CELL;
    let people = visible(view);
    write_masks(view, grid, masks);
    write_focus(&people, grid, fields);
    write_anchors(&people, grid, fields);
    write_votes(view, &people, grid, fields);
}

/// Ce que montre l'image en chaque point de chaque case.
pub(super) fn write_masks(view: View, grid: usize, masks: &mut [u8]) {
    let step = PITCH * DENSITY;
    for y in 0..grid * POINTS {
        for run in view.row(y * step) {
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
    // Une part pour tout le décor, une pour chaque personne et ses abords.
    fields[FOCUS * area..(FOCUS + 2) * area].fill(1.0 / area as f32);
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
    for y in 0..view.side {
        for run in view.row(y * DENSITY) {
            let Some(slot) = people.iter().position(|visible| Some(visible.person) == run.mark.person()) else {
                continue;
            };
            for x in usize::from(run.from).div_ceil(DENSITY)..usize::from(run.to).div_ceil(DENSITY) {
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
