//! Les messages du pont.
//!
//! Chaque message commence par huit octets : son genre (`u32`) et la longueur de la suite (`u32`), petit-boutistes. Les
//! messages rares (bonjour, réglages) sont en JSON ; ceux de chaque image ont une forme fixe, décrite ici, pour qu'un
//! programme écrit dans n'importe quel langage puisse les lire.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};

use aimlabs_core::bot::BotCommand;
use aimlabs_core::params::{ParamSpec, ParamValue};
use aimlabs_core::settings::Rules;
use serde::{Deserialize, Serialize};

/// Change dès qu'un message change de forme : le jeu refuse un programme qui en parle une autre.
pub const PROTOCOL: u32 = 1;
pub const DEFAULT_PORT: u16 = 7777;

/// Un message plus long n'est pas du pont : quelqu'un d'autre a frappé à ce port.
pub const MAX_MESSAGE: usize = 64 << 20;

/// Le genre d'un message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    // Du programme au jeu.
    /// [`Hello`], en JSON. Le premier message.
    Hello = 1,
    /// [`Vision`], en JSON : change ce que le programme regarde.
    Vision = 2,
    /// Numéro d'image (`u64`) : reçue en entier. Le jeu en garde au plus deux en route.
    Received = 3,
    /// Une ou plusieurs commandes à la suite, voir [`command_to_bytes`].
    Commands = 4,
    /// [`Thought`] : le programme en a fini avec une image.
    Thought = 5,
    /// [`Drawing`](aimlabs_core::bot::Drawing), en JSON : ce que le programme a vu, dessiné par-dessus le jeu.
    Drawing = 6,
    /// Une ligne de texte pour le journal de l'interface.
    Log = 7,

    // Du jeu au programme.
    /// [`Welcome`], en JSON. La réponse à `Hello`.
    Welcome = 16,
    /// [`FrameHeader`], la vérité ([`Truth`](aimlabs_core::bot::Truth) en JSON, à l'entraînement seulement), puis les
    /// pixels.
    Frame = 17,
    /// Valeurs de paramètres, en JSON : un dictionnaire.
    Params = 18,
    /// [`Rules`], en JSON.
    Rules = 19,
    /// Pourquoi le jeu coupe, en texte.
    Goodbye = 20,
}

impl Kind {
    pub fn from_u32(value: u32) -> Option<Self> {
        [
            Self::Hello,
            Self::Vision,
            Self::Received,
            Self::Commands,
            Self::Thought,
            Self::Drawing,
            Self::Log,
            Self::Welcome,
            Self::Frame,
            Self::Params,
            Self::Rules,
            Self::Goodbye,
        ]
        .into_iter()
        .find(|kind| *kind as u32 == value)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub name: String,
    pub version: String,
    /// Le nom de la machine où tourne le programme.
    pub host: String,
    pub params: Vec<ParamSpec>,
    pub vision: Vision,
}

/// Ce que le programme veut voir : un rectangle au milieu de l'écran, livré à la taille qu'il demande.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vision {
    /// Largeur et hauteur du rectangle, en pixels de l'écran. Zéro : tout l'écran.
    pub region: [u32; 2],
    /// Largeur et hauteur de l'image livrée. Zéro : celles du rectangle, pixels intacts.
    pub image: [u32; 2],
    pub encoding: Encoding,
    /// Images par seconde au plus. Zéro : toutes.
    pub max_rate: f32,
}

impl Vision {
    /// Un carré au milieu de l'écran, pixels intacts.
    pub fn square(side: u32) -> Self {
        Self { region: [side; 2], image: [0; 2], encoding: Encoding::Auto, max_rate: 0.0 }
    }

    /// Tout l'écran, ramené à cette taille.
    pub fn whole(width: u32, height: u32) -> Self {
        Self { region: [0; 2], image: [width, height], encoding: Encoding::Auto, max_rate: 0.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Encoding {
    /// Brut sur la même machine, JPEG à travers le réseau.
    #[default]
    Auto,
    Raw,
    Jpeg,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Welcome {
    pub protocol: u32,
    pub game_version: String,
    pub rules: Rules,
    /// Valeurs gardées de la dernière fois, déjà ramenées aux bornes déclarées.
    pub params: BTreeMap<String, ParamValue>,
}

/// L'en-tête d'une image : 64 octets.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameHeader {
    /// Numéro de l'image, croissant ; les commandes s'y réfèrent.
    pub id: u64,
    /// Instant de ce qu'elle montre, horloge du jeu en microsecondes. Zéro hors entraînement.
    pub time_us: u64,
    pub width: u16,
    pub height: u16,
    pub pixels: PixelFormat,
    /// L'assistance est armée : sinon, les commandes du programme sont ignorées.
    pub armed: bool,
    /// Focale de l'image livrée, en pixels : un point à `x` pixels du centre est à `atan(x / focal)` de l'axe.
    pub focal: f32,
    /// Orientation de la vue, en degrés (gauche et haut positifs). Zéro hors entraînement.
    pub yaw: f32,
    pub pitch: f32,
    pub truth_len: u32,
    pub pixels_len: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PixelFormat {
    /// Trois octets par pixel, lignes sans remplissage.
    #[default]
    Rgb8 = 0,
    /// Bandes horizontales de même hauteur (la dernière peut être plus courte), chacune un JPEG :
    /// `u32` nombre de bandes, `u32` longueur de chacune, puis les JPEG à la suite.
    JpegStrips = 1,
}

impl FrameHeader {
    pub const SIZE: usize = 64;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[0..8].copy_from_slice(&self.id.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.time_us.to_le_bytes());
        bytes[16..18].copy_from_slice(&self.width.to_le_bytes());
        bytes[18..20].copy_from_slice(&self.height.to_le_bytes());
        bytes[20] = self.pixels as u8;
        bytes[21] = u8::from(self.armed);
        bytes[24..28].copy_from_slice(&self.focal.to_le_bytes());
        bytes[28..32].copy_from_slice(&self.yaw.to_le_bytes());
        bytes[32..36].copy_from_slice(&self.pitch.to_le_bytes());
        bytes[36..40].copy_from_slice(&self.truth_len.to_le_bytes());
        bytes[40..44].copy_from_slice(&self.pixels_len.to_le_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> io::Result<Self> {
        Ok(Self {
            id: u64::from_le_bytes(array(bytes, 0)),
            time_us: u64::from_le_bytes(array(bytes, 8)),
            width: u16::from_le_bytes(array(bytes, 16)),
            height: u16::from_le_bytes(array(bytes, 18)),
            pixels: match bytes[20] {
                0 => PixelFormat::Rgb8,
                1 => PixelFormat::JpegStrips,
                other => return Err(invalid(format!("format d'image inconnu : {other}"))),
            },
            armed: bytes[21] != 0,
            focal: f32::from_le_bytes(array(bytes, 24)),
            yaw: f32::from_le_bytes(array(bytes, 28)),
            pitch: f32::from_le_bytes(array(bytes, 32)),
            truth_len: u32::from_le_bytes(array(bytes, 36)),
            pixels_len: u32::from_le_bytes(array(bytes, 40)),
        })
    }
}

/// Taille d'une commande : genre `u32`, `x` et `y` `f32`, délai `u32`, image `u64`.
pub const COMMAND_SIZE: usize = 24;

pub fn command_to_bytes(command: BotCommand) -> [u8; COMMAND_SIZE] {
    let (kind, x, y, delay, frame) = match command {
        BotCommand::Turn { right, up } => (1u32, right, up, 0u32, 0u64),
        BotCommand::AimAt { frame, x, y } => (2, x, y, 0, frame),
        BotCommand::Fire => (3, 0.0, 0.0, 0, 0),
        BotCommand::FireAt { frame, after_us } => (4, 0.0, 0.0, after_us, frame),
        BotCommand::HoldFire => (5, 0.0, 0.0, 0, 0),
        BotCommand::Mark { frame } => (6, 0.0, 0.0, 0, frame),
    };
    let mut bytes = [0; COMMAND_SIZE];
    bytes[0..4].copy_from_slice(&kind.to_le_bytes());
    bytes[4..8].copy_from_slice(&x.to_le_bytes());
    bytes[8..12].copy_from_slice(&y.to_le_bytes());
    bytes[12..16].copy_from_slice(&delay.to_le_bytes());
    bytes[16..24].copy_from_slice(&frame.to_le_bytes());
    bytes
}

pub fn command_from_bytes(bytes: &[u8; COMMAND_SIZE]) -> io::Result<BotCommand> {
    let x = f32::from_le_bytes(array(bytes, 4));
    let y = f32::from_le_bytes(array(bytes, 8));
    let after_us = u32::from_le_bytes(array(bytes, 12));
    let frame = u64::from_le_bytes(array(bytes, 16));
    if !(x.is_finite() && y.is_finite()) {
        return Err(invalid("une commande porte une valeur qui n'est pas un nombre".into()));
    }
    match u32::from_le_bytes(array(bytes, 0)) {
        1 => Ok(BotCommand::Turn { right: x, up: y }),
        2 => Ok(BotCommand::AimAt { frame, x, y }),
        3 => Ok(BotCommand::Fire),
        4 => Ok(BotCommand::FireAt { frame, after_us }),
        5 => Ok(BotCommand::HoldFire),
        6 => Ok(BotCommand::Mark { frame }),
        other => Err(invalid(format!("commande inconnue : {other}"))),
    }
}

/// Le programme en a fini avec une image : 16 octets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thought {
    pub frame: u64,
    /// De l'image reçue en entier à la fin de son traitement, en microsecondes.
    pub think_us: u32,
}

impl Thought {
    pub const SIZE: usize = 16;

    pub fn to_bytes(self) -> [u8; Self::SIZE] {
        let mut bytes = [0; Self::SIZE];
        bytes[0..8].copy_from_slice(&self.frame.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.think_us.to_le_bytes());
        bytes
    }

    pub fn from_bytes(bytes: &[u8; Self::SIZE]) -> Self {
        Self { frame: u64::from_le_bytes(array(bytes, 0)), think_us: u32::from_le_bytes(array(bytes, 8)) }
    }
}

// ---------------------------------------------------------------------------------------------- lecture, écriture

/// Écrit un message en un seul appel : l'en-tête et la suite partent ensemble.
pub fn write_message(output: &mut impl Write, kind: Kind, body: &[u8]) -> io::Result<()> {
    let mut message = Vec::with_capacity(8 + body.len());
    message.extend_from_slice(&header(kind, body.len()));
    message.extend_from_slice(body);
    output.write_all(&message)
}

pub fn write_json(output: &mut impl Write, kind: Kind, body: &impl Serialize) -> io::Result<()> {
    write_message(output, kind, &serde_json::to_vec(body)?)
}

/// Les huit octets qui ouvrent un message.
pub fn header(kind: Kind, body_len: usize) -> [u8; 8] {
    let mut bytes = [0; 8];
    bytes[0..4].copy_from_slice(&(kind as u32).to_le_bytes());
    bytes[4..8].copy_from_slice(&(body_len as u32).to_le_bytes());
    bytes
}

/// Lit l'en-tête du message suivant : son genre et la longueur de la suite.
pub fn read_header(input: &mut impl Read) -> io::Result<(Kind, usize)> {
    let mut bytes = [0; 8];
    input.read_exact(&mut bytes)?;
    let kind = u32::from_le_bytes(array(&bytes, 0));
    let length = u32::from_le_bytes(array(&bytes, 4)) as usize;
    if length > MAX_MESSAGE {
        return Err(invalid(format!("message de {length} octets : ce n'est pas le pont d'AimLabs")));
    }
    Kind::from_u32(kind).map(|kind| (kind, length)).ok_or_else(|| invalid(format!("message inconnu : {kind}")))
}

pub fn invalid(reason: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn array<const N: usize>(bytes: &[u8], start: usize) -> [u8; N] {
    let mut out = [0; N];
    out.copy_from_slice(&bytes[start..start + N]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_header_survives_the_trip() {
        let sent = FrameHeader {
            id: 987_654_321_012,
            time_us: 42,
            width: 384,
            height: 256,
            pixels: PixelFormat::JpegStrips,
            armed: true,
            focal: 938.3,
            yaw: -12.5,
            pitch: 3.25,
            truth_len: 120,
            pixels_len: 40_000,
        };
        assert_eq!(FrameHeader::from_bytes(&sent.to_bytes()).unwrap(), sent);
    }

    #[test]
    fn every_command_survives_the_trip() {
        for sent in [
            BotCommand::Turn { right: 1.5, up: -0.25 },
            BotCommand::AimAt { frame: 9, x: 191.5, y: 100.0 },
            BotCommand::Fire,
            BotCommand::FireAt { frame: 10, after_us: 12_345 },
            BotCommand::HoldFire,
            BotCommand::Mark { frame: 11 },
        ] {
            assert_eq!(command_from_bytes(&command_to_bytes(sent)).unwrap(), sent);
        }
    }

    #[test]
    fn nonsense_is_refused() {
        assert!(command_from_bytes(&[255; COMMAND_SIZE]).is_err());
        assert!(command_from_bytes(&command_to_bytes(BotCommand::Turn { right: f32::NAN, up: 0.0 })).is_err());
        assert!(read_header(&mut &b"GET / HTTP/1.1\r\n"[..]).is_err());
    }
}
