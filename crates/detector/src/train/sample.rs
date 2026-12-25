//! Une image du jeu dont on sait tout.

/// Une image et ce qu'elle montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub(super) side: usize,
    pub(super) rgb: Vec<u8>,
    /// Marques par pixel, dans chaque sens.
    pub(super) density: usize,
    pub(super) surface: Surface,
    pub(super) distances: Vec<f32>,
}

/// Ce que montre un point de l'image : rien (le décor), le corps de quelqu'un, sa tête, ou les mains du joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct Mark(u8);

/// Ce que montre chaque point, rangé par plages : une image en est presque vide, et il en faut des milliers en mémoire.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Surface {
    runs: Vec<Run>,
    /// Où commencent les plages de chaque ligne, puis où finissent celles de la dernière.
    rows: Vec<u32>,
}

/// Des points voisins d'une même ligne qui montrent la même chose, de `from` compris à `to` exclu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Run {
    pub from: u16,
    pub to: u16,
    pub mark: Mark,
}

impl Sample {
    /// `rgb` : les pixels d'un carré de `side` de côté, ligne par ligne depuis le haut, trois octets chacun.
    ///
    /// `marks` : ce que montre l'image en des points régulièrement espacés, dans le même ordre : un par pixel, ou plusieurs,
    /// autant dans chaque sens. Le premier est au coin supérieur gauche exact de l'image, pas au milieu d'un pixel : ainsi le
    /// réticule, au milieu de l'image et au coin de quatre pixels, en est un aussi. Un seul par pixel suffit pour apprendre ;
    /// pour juger, il en faut au moins deux dans chaque sens, sans quoi la vérité elle-même est fausse de 0,2 pixel sur le
    /// centre d'une tête lointaine.
    ///
    /// `distances` : à combien de mètres est chaque personne que citent les `marks`.
    ///
    /// # Panics
    /// Si une de ces listes n'a pas la bonne longueur.
    pub fn new(side: usize, rgb: Vec<u8>, marks: &[Mark], distances: Vec<f32>) -> Self {
        assert_eq!(rgb.len(), 3 * side * side, "il faut trois octets par pixel");
        let density = marks.len().isqrt() / side;
        assert!(density > 0 && marks.len() == (density * side).pow(2), "il faut autant de marques dans chaque sens");
        let surface = Surface::new(density * side, marks);
        let cited = surface.runs.iter().filter_map(|run| run.mark.person()).max();
        assert!(cited.is_none_or(|person| person < distances.len()), "il manque la distance d'une personne");
        Self { side, rgb, density, surface, distances }
    }

    /// Côté de l'image, en pixels.
    pub fn side(&self) -> usize {
        self.side
    }

    /// Rouge, vert, bleu, ligne par ligne depuis le haut.
    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }

    /// Ce que montre l'image au coin supérieur gauche du pixel (`x`, `y`).
    pub fn mark(&self, x: usize, y: usize) -> Mark {
        let runs = self.surface.row(y * self.density);
        let x = (x * self.density) as u16;
        runs.iter().find(|run| (run.from..run.to).contains(&x)).map_or(Mark::NOTHING, |run| run.mark)
    }
}

impl AsRef<Sample> for Sample {
    fn as_ref(&self) -> &Sample {
        self
    }
}

impl Mark {
    pub const NOTHING: Self = Self(0);
    /// Les mains du joueur, ou l'arme qu'elles tiennent. Ce n'est personne, mais cela y ressemble : l'apprentissage y insiste.
    pub const HANDS: Self = Self(u8::MAX);

    /// Le corps de la personne numéro `person`, bras compris.
    pub const fn body(person: u8) -> Self {
        Self(2 * person + 1)
    }

    pub const fn head(person: u8) -> Self {
        Self(2 * person + 2)
    }

    pub fn person(self) -> Option<usize> {
        self.0.checked_sub(1).filter(|_| self != Self::HANDS).map(|code| usize::from(code / 2))
    }

    pub fn is_head(self) -> bool {
        self.0 != 0 && self.0.is_multiple_of(2)
    }
}

impl Surface {
    fn new(side: usize, marks: &[Mark]) -> Self {
        let mut surface = Self::default();
        for row in marks.chunks_exact(side) {
            surface.rows.push(surface.runs.len() as u32);
            let mut from = 0;
            for run in row.chunk_by(|a, b| a == b) {
                let to = from + run.len();
                if run[0] != Mark::NOTHING {
                    surface.runs.push(Run { from: from as u16, to: to as u16, mark: run[0] });
                }
                from = to;
            }
        }
        surface.rows.push(surface.runs.len() as u32);
        surface
    }

    /// Ce que montre la ligne `y`, de gauche à droite, le décor excepté.
    pub fn row(&self, y: usize) -> &[Run] {
        &self.runs[self.rows[y] as usize..self.rows[y + 1] as usize]
    }
}
