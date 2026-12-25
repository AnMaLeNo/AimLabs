//! Ce que le détecteur a vu sur une image.
//!
//! Un point de l'image se donne en pixels depuis son coin supérieur gauche : le centre du premier pixel est en
//! (0,5 ; 0,5), et le réticule au milieu exact, en (côté / 2 ; côté / 2).

use crate::maps::Maps;

/// Tout ce qui a été vu sur une image. Vaut jusqu'à la suivante.
#[derive(Debug, Clone, Copy)]
pub struct Seen<'a> {
    /// Les personnes, de la plus proche du réticule à la plus lointaine.
    pub people: &'a [Person],
    pub(crate) maps: Maps<'a>,
    /// Pour chaque case de l'image, le numéro de la personne qui l'occupe.
    pub(crate) owners: &'a [u8],
}

/// Quelqu'un, pour ce qu'on en voit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Person {
    /// Le rectangle qui contient tout son corps visible, tête et bras compris.
    pub body: Rect,
    /// Sa tête. Rien si elle est cachée ou hors de l'image.
    pub head: Option<Head>,
    /// De 0 à 1.
    pub confidence: f32,
    /// Son numéro dans [`Seen::owners`].
    pub(crate) number: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// La partie visible d'une tête : l'ellipse qui lui ressemble le plus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Head {
    pub x: f32,
    pub y: f32,
    /// Les demi-axes de l'ellipse.
    pub half_width: f32,
    pub half_height: f32,
}

/// Ce qu'il y a sous le réticule : la probabilité que ce soit quelqu'un, et celle que ce soit sa tête.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Center {
    pub person: f32,
    pub head: f32,
}

/// L'étendue de quelqu'un sur une ligne de l'image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub left: f32,
    pub right: f32,
}

impl Seen<'_> {
    /// Ce qu'il y a sous le réticule, au point exact où une balle passerait.
    pub fn center(&self) -> Center {
        let [person, head] = self.maps.center().map(probability);
        Center { person, head }
    }

    /// De où à où va le corps visible de `person` sur la ligne `y`, bras compris. Rien si cette ligne n'en touche pas.
    ///
    /// D'une image à la suivante, ces bords disent à quel instant le réticule entrera sur la cible et en sortira.
    pub fn row(&self, person: &Person, y: f32) -> Option<Span> {
        self.maps.row(self.owners, person.number, person.body, y)
    }
}

impl Rect {
    pub fn center(&self) -> [f32; 2] {
        [self.x + self.width / 2.0, self.y + self.height / 2.0]
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..=self.x + self.width).contains(&x) && (self.y..=self.y + self.height).contains(&y)
    }
}

impl Person {
    /// Où viser : le milieu de sa tête, ou de son corps si elle est cachée.
    pub fn aim(&self) -> [f32; 2] {
        self.head.map_or(self.body.center(), |head| [head.x, head.y])
    }
}

/// La probabilité que dit un nombre du réseau : zéro vaut une chance sur deux.
pub(crate) fn probability(logit: f32) -> f32 {
    1.0 / (1.0 + (-logit).exp())
}
