//! Regarde travailler un modèle dans les conditions du jeu : sa justesse à chaque distance, et une planche de ce qu'il voit
//! d'ordinaire et de ce qu'il voit le plus mal.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use aimlabs_detector::train::{RANGES, Sample, Score};
use aimlabs_detector::{Detector, Engine, EvaluationRow, Model, Seen, Span};
use aimlabs_training::{LINES, Place, Workshop};
use clap::Args;
use image::{Rgb, RgbImage};

#[derive(Args)]
pub struct ReviewArgs {
    /// Son nom, ou son fichier
    model: String,
    /// Où sont les modèles entraînés ici
    #[arg(long, value_name = "DOSSIER")]
    models: Option<PathBuf>,
    /// Où dessiner ce qu'il voit : une ligne par distance, à découvert puis derrière un mur, puis ce qu'il voit quand il n'y a
    /// personne. À gauche des images ordinaires, à droite les pires, chacune telle quelle, puis avec la vraie tête en jaune,
    /// celle qu'il a vue en rouge et les corps qu'il a vus en vert
    #[arg(long, value_name = "PNG")]
    sheet: Option<PathBuf>,
    /// auto, neural-engine, cuda ou cpu
    #[arg(long, default_value_t = Engine::Auto)]
    engine: Engine,
    /// Le côté du carré qu'il regarde, en pixels [par défaut : celui que le modèle conseille]
    #[arg(long, value_name = "PIXELS")]
    side: Option<u32>,
    /// Le nombre de lignes de l'écran : 720 vaut aussi pour un écran 1440p dont l'image est réduite deux fois
    #[arg(long, value_name = "LIGNES", default_value_t = LINES)]
    lines: u32,
    /// Combien d'images par distance
    #[arg(long, default_value_t = 200)]
    count: usize,
    /// Combien d'images sans personne pour chaque paire d'un personnage et d'une arme : 3 donnent une idée, il en faut 40 pour
    /// trouver celles qui trompent le modèle
    #[arg(long, default_value_t = 3)]
    hands: usize,
}

/// Images ordinaires, puis pires images, sur chaque ligne de la planche ; et le côté de chacune.
const ORDINARY: usize = 3;
const WORST: usize = 4;
const TILE: u32 = 200;
/// Combien d'images sans personne se dessinent d'un coup.
const TOGETHER: usize = 64;
/// Combien de mains nommer, parmi celles qui trompent le plus le modèle.
const FOOLING: usize = 8;

const TRUTH: Rgb<u8> = Rgb([255, 230, 0]);
const HEAD: Rgb<u8> = Rgb([255, 60, 40]);
const BODY: Rgb<u8> = Rgb([60, 230, 110]);
const RETICLE: Rgb<u8> = Rgb([255, 255, 255]);

pub fn run(args: &ReviewArgs, assets: &Path) -> anyhow::Result<()> {
    let model = match &args.models {
        _ if args.model.contains(['.', '/', '\\']) => Model::open(&args.model)?,
        Some(folder) => Model::find(&args.model, folder)?,
        None => Model::named(&args.model)?,
    };
    let side = args.side.unwrap_or(model.card().side);
    let mut workshop = Workshop::open(assets, side)?;
    let mut detector = Detector::open(model, args.engine)?;
    println!("« {} » sur {}, carré de {side}", args.model, detector.engine());
    let mut rows = Vec::new();
    let mut shots = Shots::default();
    for (place, title) in [(Place::Range, "À découvert"), (Place::Arena, "Derrière un mur")] {
        let samples = workshop.exam(place, args.lines, args.count)?;
        let mut whole = Score::default();
        let mut marked = Vec::new();
        for (index, sample) in samples.iter().enumerate() {
            let seen = detector.look(sample.rgb(), side)?;
            shots.add(sample, &seen);
            whole.add(sample, &seen);
            let mut alone = Score::default();
            alone.add(sample, &seen);
            marked.extend(alone.rows().first().map(|row| (badness(row), index)));
        }
        print(title, &whole.rows());
        for range in 0..RANGES.len() {
            let mut here: Vec<_> = marked.iter().filter(|(_, index)| index % RANGES.len() == range).copied().collect();
            here.sort_by(|a, b| a.0.total_cmp(&b.0));
            let ordinary = here[here.len() / 2..].iter().take(ORDINARY);
            let worst = here.iter().rev().take(WORST);
            rows.push(ordinary.chain(worst).map(|(_, index)| samples[*index].clone()).collect::<Vec<Sample>>());
        }
    }
    println!(
        "Tirer quand la tête est sûre à 80 % : {} balles, dont {} à côté de la tête ; {} têtes sous le réticule laissées",
        shots.fired, shots.missed, shots.held
    );

    let (count, mut ghosts, mut pairs) = ((args.hands * workshop.pairs()) as u64, Vec::new(), BTreeMap::new());
    for first in (0..count).step_by(TOGETHER) {
        for (hands, sample) in workshop.deserted(args.lines, first..count.min(first + TOGETHER as u64))? {
            let seen = detector.look(sample.rgb(), side)?;
            if seen.people.iter().any(|person| person.confidence > 0.5) {
                *pairs.entry(format!("{} et {}", hands.agent, hands.weapon)).or_insert(0) += 1;
                if ghosts.len() < ORDINARY + WORST {
                    ghosts.push(sample);
                }
            }
        }
    }
    println!("Sans personne : il voit quelqu'un {} fois sur {count}", pairs.values().sum::<usize>());
    let mut pairs: Vec<(String, usize)> = pairs.into_iter().collect();
    pairs.sort_by_key(|(_, times)| Reverse(*times));
    for (pair, times) in pairs.iter().take(FOOLING) {
        println!("  {pair} : {times} fois sur {}", args.hands);
    }
    rows.push(ghosts);

    if let Some(path) = &args.sheet {
        let across = (ORDINARY + WORST) as u32;
        let mut board = RgbImage::from_pixel(across * (2 * TILE + 12), rows.len() as u32 * (TILE + 8), Rgb([30; 3]));
        for (row, samples) in (0..).zip(&rows) {
            for (column, sample) in (0..).zip(samples) {
                let seen = detector.look(sample.rgb(), side)?;
                let tile = Tile { sample, seen, left: column * (2 * TILE + 12), top: row * (TILE + 8) };
                tile.draw(&mut board);
            }
        }
        board.save(path)?;
    }
    Ok(())
}

/// Ce que ferait un programme qui tire dès que le modèle est sûr, à 80 %, d'avoir une tête sous le réticule.
#[derive(Default)]
struct Shots {
    fired: usize,
    missed: usize,
    held: usize,
}

impl Shots {
    fn add(&mut self, sample: &Sample, seen: &Seen) {
        let middle = sample.side() / 2;
        match (seen.center().head > 0.8, sample.mark(middle, middle).is_head()) {
            (true, on_head) => {
                self.fired += 1;
                self.missed += usize::from(!on_head);
            }
            (false, on_head) => self.held += usize::from(on_head),
        }
    }
}

/// À quel point une image a été mal vue.
fn badness(row: &EvaluationRow) -> f32 {
    10.0 * (1.0 - row.found) + row.head_error.min(8.0) + 5.0 * row.head_false + 1.0 - row.head_recall
}

fn print(title: &str, rows: &[EvaluationRow]) {
    println!(
        "{title} : trouvés, écart sur le milieu de la tête, réticule sur la tête vu et cru à tort, puis sur le corps"
    );
    for row in rows {
        println!(
            "  {:3} à {:2} m  {:5.1} %  {:5.2} px   {:5.1} % {:4.1} %   {:5.1} % {:4.1} %",
            row.from_metres,
            row.to_metres,
            100.0 * row.found,
            row.head_error,
            100.0 * row.head_recall,
            100.0 * row.head_false,
            100.0 * row.body_recall,
            100.0 * row.body_false
        );
    }
}

struct Tile<'a> {
    sample: &'a Sample,
    seen: Seen<'a>,
    left: u32,
    top: u32,
}

impl Tile<'_> {
    /// Les abords de la cible, agrandis : l'image, puis ce que le modèle y a vu.
    fn draw(&self, board: &mut RgbImage) {
        let side = self.sample.side();
        let shown = |x: usize, y: usize| self.sample.mark(x, y).person().is_some();
        let cells = || (0..side * side).map(|index| (index % side, index / side)).filter(|(x, y)| shown(*x, *y));
        // Autour du réticule, qui est près de la tête, assez large pour montrer la cible jusqu'à la taille.
        let height = cells().map(|(_, y)| y).max().unwrap_or(side) - cells().map(|(_, y)| y).min().unwrap_or(0);
        let half = (0.6 * height as f32).clamp(12.0, side as f32 / 2.0);
        let corner = side as f32 / 2.0 - half;
        let zoom = TILE as f32 / (2.0 * half);
        for (x, y) in (0..TILE * TILE).map(|index| (index % TILE, index / TILE)) {
            let [from_x, from_y] = [x, y].map(|at| corner + (at as f32 + 0.5) / zoom);
            let pixel = 3 * (from_y as usize * side + from_x as usize);
            let color = Rgb([0, 1, 2].map(|channel| self.sample.rgb()[pixel + channel]));
            board.put_pixel(self.left + x, self.top + y, color);
            board.put_pixel(self.left + TILE + 2 + x, self.top + y, color);
        }
        let mut dot = |x: f32, y: f32, color| {
            let [x, y] = [x, y].map(|at| ((at - corner) * zoom).round());
            if (0.0..TILE as f32).contains(&x) && (0.0..TILE as f32).contains(&y) {
                board.put_pixel(self.left + TILE + 2 + x as u32, self.top + y as u32, color);
            }
        };
        // Le bord de la vraie tête, connu à un demi-pixel près : là où deux points voisins ne disent pas la même chose.
        let head = |x: usize, y: usize| self.sample.mark(x, y).is_head();
        for (x, y) in (0..side * side).map(|index| (index % side, index / side)).filter(|(x, y)| *x > 0 && *y > 0) {
            let steps = (0..=zoom as u32).map(|step| step as f32 / zoom - 0.5);
            if head(x, y) != head(x - 1, y) {
                steps.clone().for_each(|step| dot(x as f32 - 0.5, y as f32 + step, TRUTH));
            }
            if head(x, y) != head(x, y - 1) {
                steps.for_each(|step| dot(x as f32 + step, y as f32 - 0.5, TRUTH));
            }
        }
        for person in self.seen.people.iter().filter(|person| person.confidence > 0.5) {
            let lines = (0..=(person.body.height * zoom) as u32).map(|line| person.body.y + line as f32 / zoom);
            for y in lines {
                if let Some(Span { left, right }) = self.seen.row(person, y) {
                    dot(left, y, BODY);
                    dot(right, y, BODY);
                }
            }
            if let Some(head) = person.head {
                for angle in (0..360).map(|degree| (degree as f32).to_radians()) {
                    dot(head.x + head.half_width * angle.cos(), head.y + head.half_height * angle.sin(), HEAD);
                }
            }
        }
        let middle = side as f32 / 2.0;
        for step in [-3.0, -2.0, 2.0, 3.0].map(|pixels: f32| pixels * 2.0 / zoom) {
            dot(middle + step, middle, RETICLE);
            dot(middle, middle + step, RETICLE);
        }
    }
}
