//! Ce que le joueur voit par-dessus la partie : le réticule, ce qu'il a touché, où en sont le jeu, le programme de visée et
//! l'épreuve. Rien de tout cela n'est dans l'image du programme.
//!
//! Les couleurs, les lettres et leur sens sont ceux de l'interface web (`web/src/styles.css`) : le bandeau est à la place
//! de son ciel, l'épreuve en cours à la place de son filet.

mod canvas;
mod drawing;
mod font;
mod words;

use aimlabs_core::bot::Tone;
use aimlabs_core::control::{BenchSnapshot, Stats};
use aimlabs_core::hit::Zone;
use aimlabs_core::settings::Crosshair;
use glam::Vec2;

use canvas::Ink;
use font::Style;
use words::{decimal, percent};

pub use canvas::{Canvas, Color, Shape};
pub use drawing::{Placed, place};

const SKY: Color = Color::rgb(26, 56, 133);
const HORIZON: Color = Color::rgb(128, 153, 194);
const FOCUS: Color = Color::rgb(169, 196, 245);
const TRACER: Color = Color::rgb(255, 217, 102);
const RETICLE: Color = Color::rgb(51, 255, 102);
const KILL: Color = Color::rgb(255, 64, 51);
const PAGE: Color = Color::rgb(22, 24, 27);
const RAISED: Color = Color::rgb(37, 41, 46);
const INK: Color = Color::rgb(238, 241, 246);
const INK_ON_SKY: Color = Color::rgb(200, 213, 238);
const INK_2: Color = Color::rgb(174, 184, 200);

/// Ce qu'une balle a touché, pour la marque au milieu de l'écran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strike {
    Body,
    Head,
    Kill,
}

impl Strike {
    pub fn on(zone: Zone) -> Self {
        if zone == Zone::Head { Self::Head } else { Self::Body }
    }

    fn color(self) -> Color {
        match self {
            Self::Body => Color::rgb(255, 255, 255),
            Self::Head => TRACER,
            Self::Kill => KILL,
        }
    }
}

/// Le dernier coup au but et son instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marker {
    pub at: f64,
    pub strike: Strike,
}

/// Secondes pendant lesquelles un coup au but se voit.
const MARKER_TIME: f32 = 0.2;

/// Ce qu'il y a à montrer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hud {
    pub crosshair: Crosshair,
    /// Le dernier coup au but, et depuis combien de secondes.
    pub marker: Option<(Strike, f32)>,
    pub fps: f32,
    pub stats: Stats,
    pub bot: Option<Bot>,
    /// Durée de la partie qui s'enregistre, en secondes.
    pub recording: Option<f32>,
    /// Des modèles se chargent encore.
    pub loading: bool,
    pub drawings: Vec<Placed>,
    pub bench: Option<BenchSnapshot>,
    pub card: Option<Card>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bot {
    pub name: String,
    pub armed: bool,
    /// De l'image à la commande appliquée, en millisecondes.
    pub latency: Option<f32>,
}

/// Ce que le jeu a à dire au milieu de l'écran, quand on ne joue pas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub lines: Vec<String>,
    /// Ce qu'on peut faire, et la touche qui le fait.
    pub action: Option<(String, String)>,
}

/// Peint tout, du plus lointain au plus proche. `screen` : la taille de l'écran, en pixels.
pub fn compose(canvas: &mut Canvas, screen: [u32; 2], hud: &Hud) {
    canvas.shapes.clear();
    for placed in &hud.drawings {
        draw(canvas, placed);
    }
    let center = Vec2::new(screen[0] as f32, screen[1] as f32) / 2.0;
    if hud.card.is_none() {
        aim(canvas, center, hud.crosshair);
        if let Some((strike, age)) = hud.marker.filter(|(_, age)| *age < MARKER_TIME) {
            mark(canvas, center, strike, 1.0 - age / MARKER_TIME);
        }
    }
    let bottom = banner(canvas, hud);
    if let Some(bench) = &hud.bench {
        follow(canvas, bottom, bench);
    }
    if let Some(card) = &hud.card {
        tell(canvas, center, card);
    }
}

/// Combien de pixels de l'écran pour un pixel de base, à cette taille et cette densité (deux sur un écran Retina) : tout
/// grandit un peu avec la fenêtre, comme dans l'interface web.
pub fn scale(screen: [u32; 2], density: f32) -> f32 {
    let [width, height] = screen.map(|side| side as f32 / density);
    density * (0.0046 * width + 8.0).min(0.0082 * height + 8.0).clamp(14.0, 18.0) / 14.0
}

// ---------------------------------------------------------------------------------------------- au milieu

/// Le réticule laisse le milieu libre : une cible lointaine y tient tout entière.
fn aim(canvas: &mut Canvas, center: Vec2, crosshair: Crosshair) {
    // Le milieu de l'écran est entre deux pixels : un trait d'une largeur paire y est net et bien centré.
    let width = 2.0 * (0.6 * canvas.scale).round().max(1.0);
    let halo_width = (0.5 * canvas.scale).round().max(1.0);
    let ink = Ink { color: RETICLE, width, halo: PAGE.faded(0.45), halo_width };
    let (inner, outer) = (canvas.px(4.0), canvas.px(9.0));
    match crosshair {
        Crosshair::Cross => {
            for way in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                canvas.stroke(center + way * inner, center + way * outer, ink);
            }
        }
        Crosshair::Dot => canvas.ring(center, 0.0, Ink { width: 2.0 * width, ..ink }),
        Crosshair::Circle => canvas.ring(center, canvas.px(7.0), ink),
        Crosshair::Hidden => {}
    }
}

fn mark(canvas: &mut Canvas, center: Vec2, strike: Strike, strength: f32) {
    let ink = Ink {
        color: strike.color().faded(strength),
        width: 2.0 * canvas.scale,
        halo: PAGE.faded(0.6 * strength),
        halo_width: canvas.scale,
    };
    let (inner, outer) = (7.0 * canvas.scale, 13.0 * canvas.scale);
    for way in [Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(1.0, -1.0), Vec2::new(-1.0, -1.0)] {
        let way = way.normalize();
        canvas.stroke(center + way * inner, center + way * outer, ink);
    }
}

// ---------------------------------------------------------------------------------------------- ce que voit le programme

/// La couleur et l'épaisseur de chaque sens, les mêmes que dans l'interface. Aucune n'est verte : le programme croit, il
/// ne sait pas.
fn tone(canvas: &Canvas, tone: Tone) -> Ink {
    let (color, width) = match tone {
        Tone::Seen => (INK_2, 1.0),
        Tone::Chosen => (INK, 1.5),
        Tone::Head => (TRACER, 1.5),
        Tone::Predicted => (FOCUS, 1.0),
    };
    let width = (width * canvas.scale).round().max(1.0);
    Ink { color, width, halo: PAGE.faded(0.5), halo_width: (0.5 * canvas.scale).round().max(1.0) }
}

fn draw(canvas: &mut Canvas, placed: &Placed) {
    match placed {
        Placed::Box { corner, size, tone: of, label } => {
            let ink = tone(canvas, *of);
            // Sur les pixels de l'écran : un cadre flou se lit mal.
            let snap = |point: Vec2| point.round() + ink.width % 2.0 / 2.0;
            let (low, high) = (snap(*corner), snap(*corner + *size));
            let corners = [low, Vec2::new(high.x, low.y), high, Vec2::new(low.x, high.y)];
            for (index, from) in corners.into_iter().enumerate() {
                line(canvas, from, corners[(index + 1) % 4], *of, ink);
            }
            if !label.is_empty() {
                let (padding, height) = (canvas.px(4.0), canvas.px(17.0));
                let width = canvas.width(Style::Strong, label) + 2.0 * padding;
                let left = low.x - ink.width / 2.0;
                let top = if low.y >= height { low.y - height } else { low.y };
                canvas.fill([left, top, width.round(), height], ink.color);
                canvas.write(Vec2::new(left + padding, top + canvas.px(12.5)), Style::Strong, PAGE, label);
            }
        }
        Placed::Point { at, tone: of } => canvas.ring(*at, canvas.px(4.0), tone(canvas, *of)),
        Placed::Line { from, to, tone: of } => line(canvas, *from, *to, *of, tone(canvas, *of)),
    }
}

/// Un trait, en pointillé pour ce que le programme prévoit.
fn line(canvas: &mut Canvas, from: Vec2, to: Vec2, tone: Tone, ink: Ink) {
    if tone != Tone::Predicted {
        return canvas.stroke(from, to, ink);
    }
    let (dash, gap) = (canvas.px(4.0), canvas.px(3.0));
    let length = from.distance(to);
    let way = (to - from).normalize_or_zero();
    // Une forme démesurée ne doit pas remplir la mémoire de tirets.
    let mut start = 0.0;
    for _ in 0..400 {
        if start >= length {
            break;
        }
        canvas.stroke(from + way * start, from + way * (start + dash).min(length), ink);
        start += dash + gap;
    }
}

// ---------------------------------------------------------------------------------------------- en haut à gauche

/// Une suite de mots sur une ligne, chacun dans sa couleur.
struct Row {
    words: Vec<(Style, Color, String)>,
}

impl Row {
    fn new() -> Self {
        Self { words: Vec::new() }
    }

    fn word(&mut self, style: Style, color: Color, text: impl Into<String>) -> &mut Self {
        self.words.push((style, color, text.into()));
        self
    }

    /// Une valeur et ce qu'elle compte.
    fn count(&mut self, name: &str, value: u32) -> &mut Self {
        self.word(Style::Text, INK_ON_SKY, name).word(Style::Strong, INK, value.to_string())
    }

    fn width(&self, canvas: &Canvas) -> f32 {
        let words: f32 = self.words.iter().map(|(style, _, text)| canvas.width(*style, text)).sum();
        words + canvas.px(WORD_GAP) * self.words.len().saturating_sub(1) as f32
    }

    fn write(&self, canvas: &mut Canvas, mut pen: Vec2) {
        for (style, color, text) in &self.words {
            pen = canvas.write(pen, *style, *color, text);
            pen.x += canvas.px(WORD_GAP);
        }
    }
}

const WORD_GAP: f32 = 5.0;
const MARGIN: f32 = 10.0;
const BANNER_HEIGHT: f32 = 24.0;

/// Le jeu, le programme, la partie. Rend le bas du bandeau.
fn banner(canvas: &mut Canvas, hud: &Hud) -> f32 {
    let mut cells = Vec::new();
    let mut game = Row::new();
    if let Some(seconds) = hud.recording {
        let whole = seconds.max(0.0) as u32;
        game.word(Style::Strong, KILL, "•").word(Style::Text, INK, format!("{}:{:02}", whole / 60, whole % 60));
    }
    game.word(Style::Strong, INK, decimal(hud.fps, 0)).word(Style::Text, INK_ON_SKY, "i/s");
    cells.push(game);
    if hud.loading {
        let mut row = Row::new();
        row.word(Style::Text, INK, "Chargement des modèles");
        cells.push(row);
    }
    if let Some(bot) = &hud.bot {
        let mut row = Row::new();
        let (color, state) = if bot.armed { (TRACER, "armé") } else { (INK_ON_SKY, "désarmé") };
        row.word(Style::Strong, INK, &bot.name).word(Style::Text, color, state);
        if let Some(latency) = bot.latency {
            row.word(Style::Text, INK, format!("{} ms", decimal(latency, 1)));
        }
        cells.push(row);
    }
    let Stats { shots, hits, headshots, .. } = hud.stats;
    if shots > 0 {
        let mut row = Row::new();
        row.count("Tirs", shots).count("Touches", hits).count("Têtes", headshots);
        cells.push(row);
    }

    let (margin, height, rule) = (canvas.px(MARGIN), canvas.px(BANNER_HEIGHT), canvas.px(2.0));
    let widths: Vec<f32> = cells.iter().map(|cell| cell.width(canvas).ceil() + 2.0 * margin).collect();
    let total = widths.iter().sum();
    canvas.fill([0.0, 0.0, total, height], SKY.faded(0.78));
    canvas.fill([0.0, height, total, rule], HORIZON.faded(0.85));
    let mut left = 0.0;
    for (index, (cell, width)) in cells.iter().zip(widths).enumerate() {
        if index > 0 {
            canvas.fill([left, canvas.px(6.0), canvas.px(1.0), height - 2.0 * canvas.px(6.0)], HORIZON.faded(0.55));
        }
        cell.write(canvas, Vec2::new(left + margin, canvas.px(16.5)));
        left += width;
    }
    height + rule
}

/// L'épreuve en cours, sous le bandeau.
fn follow(canvas: &mut Canvas, top: f32, bench: &BenchSnapshot) {
    let mut title = Row::new();
    title.word(Style::Strong, INK, words::bench(&bench.bench)).word(Style::Text, INK, percent(bench.progress));
    if let Some(seconds) = bench.remaining_seconds.filter(|seconds| *seconds >= 1.0) {
        title.word(Style::Text, INK_2, format!("encore {}", words::duration(seconds)));
    }
    let mut step = Row::new();
    step.word(Style::Text, INK, words::step(&bench.step));
    let mut tally = Row::new();
    let plural = if bench.succeeded > 1 { "s" } else { "" };
    tally
        .word(Style::Strong, INK, bench.succeeded.to_string())
        .word(Style::Text, INK_2, format!("réussi{plural} sur {}", bench.done))
        .word(Style::Text, INK_2, "·")
        .word(Style::Strong, INK, "Échap")
        .word(Style::Text, INK_2, "pour arrêter");

    let rows = [title, step, tally];
    let (margin, line) = (canvas.px(MARGIN), canvas.px(18.0));
    let widest = rows.iter().map(|row| row.width(canvas)).fold(0.0, f32::max);
    // La largeur ne suit pas chaque mot : le cadre ne doit pas trembler d'un essai à l'autre.
    let width = (widest + 2.0 * margin).ceil().max(canvas.px(300.0));
    let (top, rule) = (top + canvas.px(8.0), canvas.px(2.0));
    canvas.fill([0.0, top, width, 3.0 * line + canvas.px(12.0)], RAISED.faded(0.86));
    canvas.fill([0.0, top, (width * bench.progress.clamp(0.0, 1.0)).round(), rule], TRACER);
    for (index, row) in rows.iter().enumerate() {
        row.write(canvas, Vec2::new(margin, top + canvas.px(19.0) + index as f32 * line));
    }
}

// ---------------------------------------------------------------------------------------------- quand on ne joue pas

fn tell(canvas: &mut Canvas, center: Vec2, card: &Card) {
    let (margin, line) = (canvas.px(20.0), canvas.px(20.0));
    let texts = card.lines.iter().map(|text| canvas.width(Style::Text, text));
    let mut width = texts.fold(canvas.width(Style::Title, &card.title), f32::max);
    let button = card.action.as_ref().map(|(action, key)| {
        let (action, key) = (canvas.width(Style::Strong, action), canvas.width(Style::Strong, key));
        [action, key + 2.0 * canvas.px(6.0)]
    });
    if let Some([action, key]) = button {
        width = width.max(action + key + 3.0 * canvas.px(10.0));
    }
    let width = (width + 2.0 * margin).ceil();
    let button_height = canvas.px(30.0);
    let height = 2.0 * margin
        + canvas.px(20.0)
        + card.lines.len() as f32 * line
        + if button.is_some() { button_height + canvas.px(14.0) } else { 0.0 };
    let corner = (center - Vec2::new(width, height) / 2.0).round();
    canvas.fill([corner.x, corner.y, width, height], PAGE.faded(0.93));
    canvas.fill([corner.x, corner.y, width, canvas.px(2.0)], HORIZON);
    let mut pen = corner + Vec2::new(margin, margin + canvas.px(15.0));
    canvas.write(pen, Style::Title, INK, &card.title);
    pen.y += canvas.px(5.0);
    for text in &card.lines {
        pen.y += line;
        canvas.write(pen, Style::Text, INK_2, text);
    }
    if let (Some((action, key)), Some([action_width, key_width])) = (&card.action, button) {
        let (gap, top) = (canvas.px(10.0), pen.y + canvas.px(17.0));
        canvas.fill([pen.x, top, (action_width + key_width + 3.0 * gap).ceil(), button_height], TRACER);
        let baseline = top + canvas.px(19.5);
        canvas.write(Vec2::new(pen.x + gap, baseline), Style::Strong, PAGE, action);
        let left = (pen.x + 2.0 * gap + action_width).round();
        let (edge, thin) = (canvas.px(6.0), canvas.px(1.0));
        let (key_top, key_height) = (top + canvas.px(5.0), button_height - 2.0 * canvas.px(5.0));
        for side in [
            [left, key_top, key_width, thin],
            [left, key_top + key_height - thin, key_width, thin],
            [left, key_top, thin, key_height],
            [left + key_width - thin, key_top, thin, key_height],
        ] {
            canvas.fill(side, PAGE.faded(0.7));
        }
        canvas.write(Vec2::new(left + edge, baseline), Style::Strong, PAGE, key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [u32; 2] = [1280, 720];

    fn composed(hud: &Hud) -> Vec<Shape> {
        let mut canvas = Canvas::new(scale(SCREEN, 1.0));
        compose(&mut canvas, SCREEN, hud);
        canvas.shapes
    }

    fn covers(shapes: &[Shape], [x, y]: [f32; 2]) -> bool {
        shapes.iter().any(|Shape { frame: [left, top, width, height], .. }| {
            (*left..left + width).contains(&x) && (*top..top + height).contains(&y)
        })
    }

    #[test]
    fn the_middle_of_the_screen_stays_free() {
        let center = Vec2::new(640.0, 360.0);
        let marker = Some((Strike::Kill, 0.0));
        let shapes = composed(&Hud { marker, ..Hud::default() });
        let around = shapes.iter().filter(|shape| shape.kind == Shape::STROKE && shape.frame[1] > 300.0);
        let gaps = around.map(|shape| {
            let [x, y, ..] = shape.place;
            Vec2::new(x, y).distance(center) - shape.halo_width
        });
        let gaps: Vec<f32> = gaps.collect();
        // Quatre branches du réticule, quatre de la marque : une cible lointaine tient au milieu.
        assert_eq!(gaps.len(), 8);
        assert!(gaps.iter().all(|gap| *gap >= 3.0), "{gaps:?}");
    }

    #[test]
    fn a_strike_fades_away() {
        let color = |hud: &Hud| composed(hud).iter().filter(|shape| shape.kind == Shape::STROKE).count();
        let still = color(&Hud::default());
        assert_eq!(color(&Hud { marker: Some((Strike::Body, 0.1)), ..Hud::default() }), still + 4);
        assert_eq!(color(&Hud { marker: Some((Strike::Body, MARKER_TIME)), ..Hud::default() }), still);
    }

    #[test]
    fn a_card_hides_what_only_serves_to_aim() {
        let card = Card { title: "En pause".into(), lines: Vec::new(), action: None };
        let shapes = composed(&Hud { card: Some(card), marker: Some((Strike::Head, 0.0)), ..Hud::default() });
        assert!(shapes.iter().all(|shape| shape.color != RETICLE && shape.color != TRACER));
        assert!(covers(&shapes, [640.0, 360.0]));
    }

    #[test]
    fn the_hud_grows_with_the_window_and_the_density() {
        assert_eq!((scale([1280, 720], 1.0), scale([2560, 1440], 2.0)), (1.0, 2.0));
        assert!(scale([2560, 1440], 1.0) > 1.2 && scale([7680, 4320], 1.0) < 1.3);
    }

    #[test]
    fn what_is_foreseen_is_dashed_and_a_huge_shape_stays_cheap() {
        let line = |tone, length: f32| Placed::Line { from: Vec2::ZERO, to: Vec2::new(length, 0.0), tone };
        let count = |placed| composed(&Hud { drawings: vec![placed], ..Hud::default() }).len();
        let nothing = composed(&Hud::default()).len();
        assert_eq!(count(line(Tone::Chosen, 70.0)), nothing + 1);
        assert_eq!(count(line(Tone::Predicted, 70.0)), nothing + 10);
        assert!(count(line(Tone::Predicted, 1e9)) < nothing + 500);
    }
}
