//! Les messages du pont.
//!
//! Chaque message commence par huit octets : son genre (`u32`) et la longueur de la suite (`u32`), petit-boutistes. Les
//! messages rares (bonjour, réglages) sont en JSON ; ceux de chaque image ont une forme fixe, décrite ici, pour qu'un
//! programme écrit dans n'importe quel langage puisse les lire.
//!
//! Le déroulé, vu du programme :
//!
//! 1. il se connecte en TCP et envoie [`Hello`] ; le jeu répond [`Welcome`], ou [`Goodbye`] et sa raison ;
//! 2. le jeu envoie ses images. Le programme répond [`Kind::Received`] dès qu'il en a une en entier, sans attendre de
//!    l'avoir regardée : sans cette réponse, le jeu s'arrête après deux images ;
//! 3. il envoie ses décisions quand il veut, puis [`Thought`] quand il en a fini avec une image (sans lui, l'interface
//!    n'a pas de latences à montrer). S'il dessine, il annonce par [`Kind::Looking`] chaque image qu'il prend ;
//! 4. quand le jeu n'a rien à dire pendant une seconde, il envoie [`Kind::Alive`] ; le programme répond par le même. Un
//!    silence de [`SILENCE`] vaut une coupure, des deux côtés.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, IoSlice, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use aimlabs_core::bot::{BotCommand, DrawnShape};
use aimlabs_core::params::{ParamKind, ParamSpec, ParamValue};
use aimlabs_core::settings::Rules;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Change dès qu'un message change de forme : le jeu refuse un programme qui en parle une autre.
pub const PROTOCOL: u32 = 3;
pub const DEFAULT_PORT: u16 = 7777;

/// Celui qui s'est tu si longtemps n'est plus là : l'autre coupe.
pub const SILENCE: Duration = Duration::from_secs(5);
/// Celui qui n'a rien à dire le fait savoir à ce rythme.
pub const ALIVE_PERIOD: Duration = Duration::from_secs(1);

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
    /// Numéro de l'image qui les a motivées (`u64`, zéro : aucune ; il ne sert qu'à mesurer la latence), puis une ou
    /// plusieurs commandes à la suite, voir [`command_to_bytes`].
    Commands = 4,
    /// [`Thought`] : le programme en a fini avec une image.
    Thought = 5,
    /// [`Drawing`](aimlabs_core::bot::Drawing), en JSON : ce que le programme a vu, dessiné par-dessus le jeu.
    Drawing = 6,
    /// Du texte pour le journal de l'interface.
    Log = 7,
    /// Numéro d'image (`u64`) : celle que le programme commence à regarder. Le jeu la garde jusqu'à ce qu'il y ait dessiné :
    /// l'interface montre les dessins sur elle, et pas sur une des nombreuses images parties entre-temps.
    Looking = 8,

    // Du jeu au programme.
    /// [`Welcome`], en JSON. La réponse à `Hello`.
    Welcome = 16,
    /// [`FrameHeader`], la vérité ([`Truth`](aimlabs_core::bot::Truth) en JSON, si les règles la donnent), puis les
    /// pixels s'ils sont bruts. Sinon ils suivent, en [`Kind::Strip`].
    Frame = 17,
    /// Valeurs de paramètres, en JSON : un dictionnaire.
    Params = 18,
    /// [`Rules`], en JSON.
    Rules = 19,
    /// [`Goodbye`], en JSON : le jeu coupe.
    Goodbye = 20,
    /// Une bande de l'image annoncée par le dernier `Frame` : toute sa largeur, sous la bande précédente. C'est une image
    /// QOI à part entière (<https://qoiformat.org>), en RVB. L'image est complète quand ses bandes en font la hauteur ;
    /// rien d'autre ne s'intercale.
    Strip = 21,

    // Dans les deux sens.
    /// Rien à dire, mais toujours là. Sans suite.
    Alive = 32,
}

/// Un des deux bouts du pont.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Bot,
    Game,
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
            Self::Looking,
            Self::Welcome,
            Self::Frame,
            Self::Params,
            Self::Rules,
            Self::Goodbye,
            Self::Strip,
            Self::Alive,
        ]
        .into_iter()
        .find(|kind| *kind as u32 == value)
    }

    /// Ce genre de message est de ceux que dit ce côté-là.
    pub fn is_said_by(self, side: Side) -> bool {
        let number = self as u32;
        match side {
            _ if self == Self::Alive => true,
            Side::Bot => number < Self::Welcome as u32,
            Side::Game => number >= Self::Welcome as u32,
        }
    }

    /// Longueur de la suite au plus, en octets. Au-delà, ce n'est pas le pont qui parle.
    pub fn max_len(self) -> usize {
        match self {
            Self::Alive => 0,
            Self::Received | Self::Looking => 8,
            Self::Thought => Thought::SIZE,
            Self::Vision | Self::Rules | Self::Goodbye => 4 << 10,
            Self::Log => 16 << 10,
            Self::Commands => 8 + 1024 * COMMAND_SIZE,
            Self::Hello | Self::Welcome | Self::Params | Self::Drawing => 256 << 10,
            Self::Frame | Self::Strip => 64 << 20,
        }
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

impl Hello {
    /// Ce qui cloche dans ce que le programme dit de lui-même, en une phrase. Le programme le vérifie avant de se
    /// connecter, et le jeu avant de le croire.
    pub fn check(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("le bot n'a pas de nom".into());
        }
        if let Some(text) = self.texts().find(|text| text.chars().any(char::is_control)) {
            // Un terminal obéirait à certains de ces caractères.
            return Err(format!("il y a un caractère de contrôle dans « {} »", printable(text)));
        }
        if [&self.name, &self.version, &self.host].into_iter().any(|text| text.chars().count() > 100) {
            return Err("son nom, sa version ou le nom de sa machine dépasse cent caractères".into());
        }
        let mut seen = BTreeSet::new();
        for spec in &self.params {
            let id = &spec.id;
            if id.is_empty() || !seen.insert(id) {
                return Err(format!("deux paramètres s'appellent « {id} », ou l'un d'eux n'a pas de nom"));
            }
            match &spec.kind {
                ParamKind::Slider { min, max, step, .. } if !(min < max && *step > 0.0 && (max - min).is_finite()) => {
                    return Err(format!("le curseur « {id} » va de {min} à {max} par pas de {step}"));
                }
                ParamKind::Choice { options } if options.is_empty() => {
                    return Err(format!("le choix « {id} » n'a aucune option"));
                }
                _ => {}
            }
            if spec.accept(&spec.default).as_ref() != Some(&spec.default) {
                return Err(format!("la valeur d'origine de « {id} » n'est pas de celles qu'il accepte"));
            }
        }
        Ok(())
    }

    /// Tout ce qu'il donne à lire.
    fn texts(&self) -> impl Iterator<Item = &str> {
        let params = self.params.iter().flat_map(|spec| {
            let kind: Vec<&String> = match &spec.kind {
                ParamKind::Toggle => Vec::new(),
                ParamKind::Slider { unit, .. } => vec![unit],
                ParamKind::Choice { options } => {
                    options.iter().flat_map(|option| [&option.value, &option.label]).collect()
                }
            };
            [&spec.id, &spec.label, &spec.help].into_iter().chain(spec.key.as_ref()).chain(kind)
        });
        [&self.name, &self.version, &self.host].into_iter().chain(params).map(String::as_str)
    }

    /// La valeur de chaque paramètre déclaré : celle qu'on propose si elle est acceptable, sinon celle d'origine.
    pub fn values(&self, proposed: Option<&BTreeMap<String, ParamValue>>) -> BTreeMap<String, ParamValue> {
        let value = |spec: &ParamSpec| proposed?.get(&spec.id).and_then(|value| spec.accept(value));
        self.params.iter().map(|spec| (spec.id.clone(), value(spec).unwrap_or_else(|| spec.default.clone()))).collect()
    }
}

/// Ce que le programme veut voir : un rectangle au milieu de l'écran, livré à la taille qu'il demande.
///
/// L'image reçue peut être plus petite que demandé (écran trop petit, finesse limitée par les règles), jamais plus
/// grande que le rectangle, et elle n'est pas déformée : la taille à croire est celle de chaque image.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Vision {
    /// Largeur et hauteur du rectangle, en pixels de l'écran. Zéro : tout l'écran.
    pub region: [u32; 2],
    /// Largeur et hauteur où l'image livrée doit tenir. Zéro : celles du rectangle, pixels intacts.
    pub image: [u32; 2],
    pub encoding: Encoding,
    /// Images par seconde au plus. Zéro : toutes. Le jeu n'en dessine pas davantage, sauf s'il a un écran à tenir : un bot
    /// qui calcule sur la même carte graphique que lui la récupère ainsi pour regarder.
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
    /// Brut sur la même machine, compressé à travers le réseau.
    #[default]
    Auto,
    Raw,
    /// Compressé sans perte : les pixels reçus sont ceux du jeu.
    Qoi,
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

/// Pourquoi le jeu coupe, et ce que le programme a de mieux à faire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Goodbye {
    /// Le jeu se ferme : attendre qu'il revienne.
    Closing,
    /// Il n'est pas accepté, et recommencer n'y changerait rien.
    Refused { reason: String },
}

/// L'en-tête d'une image : 64 octets. La place de chaque champ se lit dans [`FrameHeader::to_bytes`] ; le reste est à zéro.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FrameHeader {
    /// Numéro de l'image, croissant ; les commandes s'y réfèrent.
    pub id: u64,
    /// Instant de ce qu'elle montre, horloge du jeu en microsecondes.
    pub time_us: u64,
    pub width: u16,
    pub height: u16,
    pub pixels: PixelFormat,
    /// L'assistance est armée : sinon, les commandes du programme sont ignorées.
    pub armed: bool,
    /// L'arme tirerait : elle n'est ni en train de se réarmer, ni de se recharger.
    pub ready: bool,
    /// Focale de l'image livrée, en pixels : un point à `x` pixels du centre est à `atan(x / focal)` de l'axe.
    pub focal: f32,
    /// Orientation de la vue, en degrés (gauche et haut positifs).
    pub yaw: f32,
    pub pitch: f32,
    pub truth_len: u32,
    /// Zéro quand les pixels suivent en bandes.
    pub pixels_len: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum PixelFormat {
    /// Trois octets par pixel, lignes sans remplissage.
    #[default]
    Rgb8 = 0,
    /// Des messages [`Kind::Strip`] suivent.
    QoiStrips = 1,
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
        bytes[22] = u8::from(self.ready);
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
                1 => PixelFormat::QoiStrips,
                other => return Err(invalid(format!("format d'image inconnu : {other}"))),
            },
            armed: bytes[21] != 0,
            ready: bytes[22] != 0,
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

/// Un dessin dont tous les nombres en sont : le jeu ne saurait que faire d'une boîte à l'infini.
pub fn is_drawable(shape: &DrawnShape) -> bool {
    let numbers = match *shape {
        DrawnShape::Box { x, y, width, height, .. } => [x, y, width, height],
        DrawnShape::Point { x, y, .. } => [x, y, 0.0, 0.0],
        DrawnShape::Line { from: [x0, y0], to: [x1, y1], .. } => [x0, y0, x1, y1],
    };
    numbers.iter().all(|number| number.is_finite())
}

/// Le programme en a fini avec une image : 16 octets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thought {
    pub frame: u64,
    /// De l'image reçue en entier à la première commande qu'elle a motivée ou, sans commande, à la fin de son
    /// traitement, en microsecondes. C'est une durée : les horloges des deux machines ne se comparent pas.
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

/// Taille de ce qui ouvre un message : son genre et la longueur de la suite.
pub const HEADER_SIZE: usize = 8;

/// Écrit un message en un seul appel : l'en-tête et la suite partent ensemble.
pub fn write_message(output: &mut impl Write, kind: Kind, body: &[u8]) -> io::Result<()> {
    let mut message = Vec::with_capacity(HEADER_SIZE + body.len());
    message.extend_from_slice(&header(kind, body.len()));
    message.extend_from_slice(body);
    output.write_all(&message)
}

pub fn write_json(output: &mut impl Write, kind: Kind, body: &impl Serialize) -> io::Result<()> {
    write_message(output, kind, &serde_json::to_vec(body)?)
}

/// Écrit une image sans recopier ses pixels. Les longueurs de `header` sont celles de `truth` et de `pixels`.
pub fn write_frame(output: &mut impl Write, frame: &FrameHeader, truth: &[u8], pixels: &[u8]) -> io::Result<()> {
    let opening = header(Kind::Frame, FrameHeader::SIZE + truth.len() + pixels.len());
    let frame = frame.to_bytes();
    let mut parts = [&opening[..], &frame, truth, pixels].map(IoSlice::new);
    let mut left = &mut parts[..];
    IoSlice::advance_slices(&mut left, 0);
    while !left.is_empty() {
        match output.write_vectored(left) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => IoSlice::advance_slices(&mut left, written),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Ce qui ouvre un message.
pub fn header(kind: Kind, body_len: usize) -> [u8; HEADER_SIZE] {
    let mut bytes = [0; HEADER_SIZE];
    bytes[0..4].copy_from_slice(&(kind as u32).to_le_bytes());
    bytes[4..8].copy_from_slice(&(body_len as u32).to_le_bytes());
    bytes
}

/// Lit l'en-tête du message suivant : son genre et la longueur de la suite. `from` : qui est à l'autre bout ; ce qu'il n'a
/// pas à dire est refusé avant d'en lire davantage.
pub fn read_header(input: &mut impl Read, from: Side) -> io::Result<(Kind, usize)> {
    let mut bytes = [0; HEADER_SIZE];
    input.read_exact(&mut bytes)?;
    let kind = u32::from_le_bytes(array(&bytes, 0));
    let length = u32::from_le_bytes(array(&bytes, 4)) as usize;
    let kind = Kind::from_u32(kind).ok_or_else(|| invalid(format!("message inconnu : {kind}")))?;
    if !kind.is_said_by(from) {
        let whose = if from == Side::Bot { "au bot" } else { "au jeu" };
        return Err(invalid(format!("ce n'est pas {whose} d'envoyer un message {kind:?}")));
    }
    if length > kind.max_len() {
        return Err(invalid(format!("message {kind:?} de {length} octets, {} au plus", kind.max_len())));
    }
    Ok((kind, length))
}

/// Lit un message entier. `body` ressert d'un message à l'autre.
pub fn read_message(input: &mut impl Read, from: Side, body: &mut Vec<u8>) -> io::Result<Kind> {
    let (kind, length) = read_header(input, from)?;
    read_body(input, length, body)?;
    Ok(kind)
}

/// Lit la suite d'un message. La mémoire est prise à mesure que les octets arrivent : en annoncer beaucoup n'en réserve pas.
pub fn read_body(input: &mut impl Read, length: usize, body: &mut Vec<u8>) -> io::Result<()> {
    body.clear();
    match input.take(length as u64).read_to_end(body)? {
        read if read == length => Ok(()),
        _ => Err(io::ErrorKind::UnexpectedEof.into()),
    }
}

/// Un texte sans aucun caractère de contrôle, fins de ligne et tabulations exceptées : de quoi l'écrire dans un terminal.
pub fn printable(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control() || matches!(letter, '\n' | '\t')).collect()
}

/// L'autre bout est sur une autre machine : on ne lui parle ni par la boucle locale, ni par une adresse d'ici.
pub fn is_remote(stream: &TcpStream) -> io::Result<bool> {
    let (there, here) = (stream.peer_addr()?.ip().to_canonical(), stream.local_addr()?.ip().to_canonical());
    Ok(!there.is_loopback() && there != here)
}

/// Lit la suite d'un message en JSON. Un JSON tronqué est un message mal formé, pas une connexion coupée.
pub fn from_json<T: DeserializeOwned>(body: &[u8]) -> io::Result<T> {
    serde_json::from_slice(body).map_err(|error| invalid(format!("JSON incompréhensible ({error})")))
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
            pixels: PixelFormat::QoiStrips,
            armed: false,
            ready: true,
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
        assert!(read_header(&mut &b"GET / HTTP/1.1\r\n"[..], Side::Bot).is_err());
    }

    #[test]
    fn each_side_keeps_to_its_own_messages() {
        let read = |kind, from| read_header(&mut &header(kind, 0)[..], from).map(|(kind, _)| kind).ok();
        for (kind, bot, game) in [
            (Kind::Hello, true, false),
            (Kind::Looking, true, false),
            (Kind::Welcome, false, true),
            (Kind::Frame, false, true),
            (Kind::Alive, true, true),
        ] {
            assert_eq!(read(kind, Side::Bot), bot.then_some(kind));
            assert_eq!(read(kind, Side::Game), game.then_some(kind));
        }
    }

    #[test]
    fn announcing_much_reserves_nothing() {
        let mut body = Vec::new();
        let told = [&header(Kind::Frame, 64 << 20)[..], &[7; 100]].concat();
        assert!(read_message(&mut &told[..], Side::Game, &mut body).is_err());
        assert!(body.capacity() < 64 << 10, "{} octets", body.capacity());
    }
}
