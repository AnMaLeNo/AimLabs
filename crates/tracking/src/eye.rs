//! L'œil d'un programme de visée : le détecteur, avec le modèle choisi dans l'interface.

use std::borrow::Cow;
use std::time::Instant;

use aimlabs_bridge::{Bot, DrawnShape, Frame, Game, Tone, Vision};
use aimlabs_detector::{Detector, Engine, Error, Model};

use crate::people::{Part, Sighting};

/// Le côté d'une image que le détecteur accepte est un multiple du premier, entre les deux autres.
const GRAIN: u32 = 32;
const SMALLEST: u32 = 64;
const LARGEST: u32 = 1024;
/// La part de son temps qu'une carte graphique donne au réseau quand elle dessine aussi le jeu. Mesuré sur une RTX 3080 : à la
/// moitié, un regard dure ce qu'il dure sans le jeu ; aux trois quarts, deux fois plus, et les cibles les plus rapides que
/// touche `tireur` ne vont pas plus vite.
const SHARE: f64 = 0.5;
/// Regards donnés à une image vide pour savoir combien de temps il en faut.
const TRIES: usize = 40;
/// Le réglage qui choisit le modèle.
const MODEL: &str = "model";

pub struct Eye {
    detector: Detector,
    /// Le modèle qui sert, et le côté des images auxquelles il est prêt.
    model: String,
    side: u32,
    /// Images par seconde qu'il peut regarder sur la carte graphique du jeu. Rien s'il n'en occupe pas une.
    shared_rate: Option<f64>,
    /// Le modèle et la vision demandés en dernier.
    followed: Option<(String, Vision)>,
}

/// Ce que montre une image.
#[derive(Debug, Clone, Default)]
pub struct Glance {
    pub people: Vec<Sighting>,
    /// La probabilité que quelqu'un soit sous le réticule, et que ce soit sa tête.
    pub center: [f32; 2],
}

impl Eye {
    /// Donne à ce bot le réglage qui choisit le modèle : ceux du détecteur, puis ceux qu'on a entraînés dans le labo.
    pub fn offer(bot: Bot) -> Bot {
        let folder = std::env::var_os("AIMLABS_MODELS").and_then(|folder| std::fs::read_dir(folder).ok());
        let files = folder.into_iter().flatten().flatten().map(|entry| entry.path());
        let trained = files.filter(|path| path.extension().is_some_and(|extension| extension == "safetensors"));
        let trained = trained.filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()));
        let mut trained: Vec<String> = trained.filter(|name| !Model::BUILTIN.contains(&name.as_str())).collect();
        trained.sort();
        let names = Model::BUILTIN.into_iter().chain(trained.iter().map(String::as_str));
        let choices: Vec<(&str, &str)> = names.map(|name| (name, name)).collect();
        bot.choice(MODEL, "Modèle", "Le réseau qui reconnaît les gens.", &choices, Model::BUILTIN[0])
    }

    /// Avec le premier modèle, prêt à voir ainsi : la première image n'attendra pas.
    pub fn open(vision: Vision) -> Result<Self, Error> {
        let model = Model::BUILTIN[0];
        let mut eye = Self { detector: open(model)?, model: model.into(), side: 0, shared_rate: None, followed: None };
        eye.prepare(accepted(vision.image[0]))?;
        Ok(eye)
    }

    /// Suit ce qu'on règle dans l'interface : le modèle, et cette façon de voir. Vrai si cela vient de changer : l'image en
    /// main est encore à l'ancienne. Un modèle qui ne s'ouvre pas laisse sa place à celui qui sert, et le journal le dit.
    ///
    /// Si la carte graphique qui porte le réseau dessine aussi le jeu, il ne demande pas plus d'images qu'il n'en regardera :
    /// il attendrait derrière les autres.
    pub fn follow(&mut self, game: &mut Game, vision: Vision) -> anyhow::Result<bool> {
        let model = game.choice(MODEL);
        if self.followed.as_ref().is_some_and(|(known, seen)| known == model && *seen == vision) {
            return Ok(false);
        }
        let (model, side) = (model.to_owned(), accepted(vision.image[0]));
        if (&model, side) != (&self.model, self.side) {
            // Pendant ce temps, le jeu se retient : sur la même carte, il fausserait la durée d'un regard.
            game.sees(Vision { max_rate: 1.0, ..vision })?;
            if model != self.model {
                match open(&model) {
                    Ok(detector) => (self.detector, self.model) = (detector, model.clone()),
                    Err(why) => {
                        game.log(format!("« {model} » ne s'ouvre pas : {why}. Je garde « {} ».", self.model))?
                    }
                }
            }
            self.prepare(side)?;
        }
        let rate = self.shared_rate.filter(|_| !game.is_remote());
        game.sees(Vision { max_rate: rate.map_or(0.0, |rate| rate as f32), ..vision })?;
        self.followed = Some((model, vision));
        Ok(true)
    }

    fn prepare(&mut self, side: u32) -> Result<(), Error> {
        self.detector.prepare(side)?;
        self.side = side;
        self.shared_rate = match self.detector.engine() {
            Engine::Cuda => Some(SHARE / look_time(&mut self.detector, side)?),
            _ => None,
        };
        Ok(())
    }

    /// Regarde le plus grand carré que le détecteur accepte au milieu de l'image : elle en est un, sauf sur un petit écran.
    pub fn look(&mut self, frame: &Frame) -> Result<Glance, Error> {
        let (pixels, side, [left, top]) = middle(frame);
        let seen = self.detector.look(&pixels, side)?;
        let people = seen.people.iter().map(|person| Sighting {
            body: [person.body.x + left, person.body.y + top, person.body.width, person.body.height],
            head: person.head.map(|head| [head.x + left, head.y + top, head.half_width, head.half_height]),
            confidence: person.confidence,
        });
        let center = seen.center();
        Ok(Glance { people: people.collect(), center: [center.person, center.head] })
    }
}

impl Glance {
    /// La probabilité que cette partie du corps soit sous le réticule.
    pub fn center(&self, part: Part) -> f32 {
        let [person, head] = self.center;
        if part == Part::Head { head } else { person }
    }

    /// De quoi montrer ce qu'il voit par-dessus la partie.
    pub fn outlines(&self) -> Vec<DrawnShape> {
        let outline =
            |[x, y, width, height]: [f32; 4], tone, label| DrawnShape::Box { x, y, width, height, tone, label };
        let outlines = self.people.iter().flat_map(|person| {
            let head = person.head.map(|[x, y, half_width, half_height]| {
                let around = [x - half_width, y - half_height, 2.0 * half_width, 2.0 * half_height];
                outline(around, Tone::Head, String::new())
            });
            let body = outline(person.body, Tone::Seen, format!("{:.0} %", 100.0 * person.confidence));
            [Some(body), head].into_iter().flatten()
        });
        outlines.collect()
    }
}

fn open(model: &str) -> Result<Detector, Error> {
    Detector::open(Model::named(model)?, Engine::Auto)
}

/// Le côté accepté par le détecteur le plus proche de celui-ci, sans le dépasser si possible.
fn accepted(side: u32) -> u32 {
    (side / GRAIN * GRAIN).clamp(SMALLEST, LARGEST)
}

/// Secondes que prend un regard quand rien ne le gêne : le quart le plus rapide de plusieurs.
fn look_time(detector: &mut Detector, side: u32) -> Result<f64, Error> {
    let blank = vec![0; 3 * side as usize * side as usize];
    let mut times = Vec::with_capacity(TRIES);
    for _ in 0..TRIES {
        let start = Instant::now();
        detector.look(&blank, side)?;
        times.push(start.elapsed().as_secs_f64());
    }
    times.sort_by(f64::total_cmp);
    Ok(times[TRIES / 4])
}

/// Le carré que le détecteur peut regarder au milieu de cette image : ses pixels, son côté, et son coin dans l'image. Il y a du
/// noir autour d'une image trop petite pour lui.
fn middle(frame: &Frame) -> (Cow<'_, [u8]>, u32, [f32; 2]) {
    let size = [frame.width(), frame.height()];
    let side = accepted(size[0].min(size[1]));
    if size == [side; 2] {
        return (Cow::Borrowed(frame.pixels()), side, [0.0; 2]);
    }
    let corner = size.map(|length| (length.cast_signed() - side.cast_signed()) / 2);
    let [skipped, black] = [corner, corner.map(|start| -start)].map(|start| start.map(|start| start.max(0) as usize));
    let copied = 3 * side.min(size[0]) as usize;
    let mut pixels = vec![0; 3 * side as usize * side as usize];
    let lines = pixels.chunks_exact_mut(3 * side as usize).skip(black[1]);
    for (line, row) in lines.zip(frame.rows().skip(skipped[1])) {
        line[3 * black[0]..][..copied].copy_from_slice(&row[3 * skipped[0]..][..copied]);
    }
    (Cow::Owned(pixels), side, corner.map(|start| start as f32))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use aimlabs_bridge::{Angles, ImageGeometry, ParamValue, Server};

    use super::*;

    /// Une image dont chaque pixel dit sa colonne et sa ligne.
    fn frame(width: u32, height: u32) -> Frame {
        let pixels = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 7])).collect();
        Frame::new(ImageGeometry { width, height, focal: 300.0 }, Angles { yaw: 0.0, pitch: 0.0 }, pixels)
    }

    #[test]
    fn a_square_is_looked_at_as_it_is() {
        let frame = frame(96, 96);
        let (pixels, side, corner) = middle(&frame);
        assert!(matches!(pixels, Cow::Borrowed(_)) && (side, corner) == (96, [0.0; 2]));
    }

    #[test]
    fn a_small_screen_leaves_a_smaller_square_in_the_middle() {
        let frame = frame(120, 90);
        let (pixels, side, corner) = middle(&frame);
        assert_eq!((side, corner), (64, [28.0, 13.0]));
        assert_eq!(
            (pixels.len(), &pixels[..3], &pixels[pixels.len() - 3..]),
            (3 * 64 * 64, &[28, 13, 7][..], &[91, 76, 7][..])
        );
    }

    #[test]
    fn a_tiny_image_is_looked_at_in_the_dark() {
        // 32 pixels : un carré de 256 quand les règles ramènent l'écran à 180 lignes.
        let frame = frame(32, 40);
        let (pixels, side, corner) = middle(&frame);
        assert_eq!((side, corner), (64, [-16.0, -12.0]));
        let pixel = |x: usize, y: usize| &pixels[3 * (64 * y + x)..][..3];
        assert_eq!([pixel(16, 12), pixel(47, 51)], [&[0, 0, 7], &[31, 39, 7]]);
        assert_eq!([pixel(15, 12), pixel(48, 51), pixel(16, 11), pixel(47, 52)], [&[0; 3]; 4]);
    }

    #[test]
    fn a_model_that_does_not_open_leaves_its_place_to_the_one_that_serves() {
        let server = Server::open(0, false, || 0.0).unwrap();
        let chosen = BTreeMap::from([(MODEL.to_owned(), ParamValue::Choice("abîmé".into()))]);
        server.set_params(&BTreeMap::from([("Essai".to_owned(), chosen)]));
        let bot = Bot::new("Essai").choice(MODEL, "", "", &[("petit", ""), ("abîmé", "")], "petit");
        let vision = Vision::square(64);
        let mut game = bot.sees(vision).game(&server.address().to_string()).connect().unwrap();

        let mut eye = Eye::open(vision).unwrap();
        assert!(eye.follow(&mut game, vision).unwrap(), "la première fois, le jeu apprend ce qu'il regarde");
        assert_eq!(eye.model, "petit");
        // Il ne le retente pas à chaque image, et le dit une fois.
        assert!(!eye.follow(&mut game, vision).unwrap());
        let start = Instant::now();
        let mut log = Vec::new();
        while log.is_empty() && start.elapsed() < Duration::from_secs(5) {
            log = server.take_log();
        }
        assert!(log.len() == 1 && log[0].contains("« abîmé »") && log[0].contains("« petit »"), "{log:?}");
        assert!(eye.look(&frame(64, 64)).unwrap().people.is_empty());
    }
}
