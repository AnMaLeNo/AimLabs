//! Une partie enregistrée, et sa forme sur le disque.
//!
//! Huit octets disent ce que c'est et dans quelle version, puis viennent les conditions de la partie (la longueur en
//! `u32`, puis du JSON), puis les évènements à la suite, dans l'ordre du temps. Chacun tient en quelques octets : son
//! genre, le temps écoulé depuis le précédent en microsecondes, puis ses valeurs, toutes en entiers de longueur variable
//! (sept bits par octet, le bit de poids fort dit qu'il en reste). Un fichier coupé en plein milieu se lit jusqu'à la
//! coupure.

use std::io::{self, BufRead, BufReader, Read, Write};

use serde::{Deserialize, Serialize};

use crate::hit::Zone;
use crate::settings::Stage;
use crate::sim::Shooter;

/// Le dernier octet est la version : une autre version ne se lit pas.
const MAGIC: [u8; 8] = *b"AIMPLAY\x01";

/// Finesse des angles gardés, par degré, et des points de souris (certains systèmes en donnent des fractions).
const PER_DEGREE: f32 = 1000.0;
const PER_COUNT: f32 = 16.0;

/// Les conditions d'une partie. Si l'une change, une autre partie commence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Conditions {
    pub stage: Stage,
    pub weapon: String,
    /// L'arme tire tant que le bouton est tenu.
    pub automatic: bool,
    /// Le programme de visée connecté.
    pub bot: Option<String>,
    /// Rotation de la vue par point de souris.
    pub degrees_per_count: f32,
}

/// Une partie, telle qu'on la relit.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    pub conditions: Conditions,
    /// Les évènements et leur instant, en secondes depuis le début de la partie.
    pub events: Vec<(f64, Moment)>,
}

/// Ce que le jeu a vu du joueur à un instant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moment {
    /// La partie commence ou reprend. Ce qui est sous le réticule et en vue à cet instant est redit juste après.
    Playing,
    /// L'interface s'ouvre : plus rien n'est noté jusqu'à la reprise.
    Paused,
    /// Où regarde la vue, en degrés et sans le recul de l'arme, et les points de souris reçus depuis le relevé précédent.
    Look {
        yaw: f32,
        pitch: f32,
        mouse: [f32; 2],
    },
    /// Le bouton de tir s'enfonce. `place` : où est le réticule sur la cible qui est dessous, en demi-largeurs depuis
    /// l'axe du corps (positif à droite).
    Press {
        by: Shooter,
        place: Option<f32>,
    },
    Release {
        by: Shooter,
    },
    /// Le réticule arrive sur une cible (son indice), ou n'est plus sur aucune.
    Under(Option<u32>),
    /// Un point au moins d'une cible devient visible. Noté seulement là où il y a des murs.
    Appears(u32),
    Vanishes(u32),
    Shot {
        by: Shooter,
        hit: Option<(u32, Zone)>,
    },
}

/// Un morceau de partie enregistrée, à écrire à la suite des précédents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordingChunk {
    /// Un nouveau numéro : une nouvelle partie, donc un nouveau fichier.
    pub session: u32,
    pub bytes: Vec<u8>,
    /// La partie est finie, son fichier est complet.
    pub last: bool,
}

impl Recording {
    /// Lit une partie entière, ou ce qu'il en reste si le fichier est coupé.
    pub fn read(input: impl Read) -> io::Result<Self> {
        let reader = RecordingReader::new(input)?;
        Ok(Self { conditions: reader.conditions.clone(), events: reader.collect() })
    }

    /// L'écrit comme le jeu l'aurait enregistrée.
    pub fn write(&self, output: &mut impl Write) -> io::Result<()> {
        let mut encoder = Encoder::new(&self.conditions);
        for (at, moment) in &self.events {
            encoder.push(*at, *moment);
        }
        output.write_all(&encoder.take())
    }
}

// ---------------------------------------------------------------------------------------------- écriture

/// Met les évènements en octets.
#[derive(Debug, Clone)]
pub(super) struct Encoder {
    bytes: Vec<u8>,
    /// Instant du dernier évènement, en microsecondes ; la vue du dernier relevé.
    at: u64,
    look: [i64; 2],
}

impl Encoder {
    pub fn new(conditions: &Conditions) -> Self {
        // Des textes, des nombres et des booléens : leur mise en JSON ne peut pas échouer.
        let json = serde_json::to_vec(conditions).unwrap_or_default();
        let mut bytes = MAGIC.to_vec();
        bytes.extend((json.len() as u32).to_le_bytes());
        bytes.extend(json);
        Self { bytes, at: 0, look: [0; 2] }
    }

    pub fn push(&mut self, at: f64, moment: Moment) {
        let at = ((at * 1e6).round() as u64).max(self.at);
        let (kind, first) = match moment {
            Moment::Playing => (0, None),
            Moment::Paused => (1, None),
            Moment::Look { .. } => (2, None),
            Moment::Press { by, .. } => (3, Some(by as u64)),
            Moment::Release { by } => (4, Some(by as u64)),
            Moment::Under(target) => (5, Some(target.map_or(0, |target| u64::from(target) + 1))),
            Moment::Appears(target) => (6, Some(u64::from(target))),
            Moment::Vanishes(target) => (7, Some(u64::from(target))),
            Moment::Shot { by, .. } => (8, Some(by as u64)),
        };
        self.bytes.push(kind);
        self.unsigned(at - self.at);
        self.at = at;
        if let Some(value) = first {
            self.unsigned(value);
        }
        match moment {
            Moment::Look { yaw, pitch, mouse } => {
                for (kept, angle) in [yaw, pitch].into_iter().enumerate() {
                    let angle = (angle * PER_DEGREE).round() as i64;
                    self.signed(angle - self.look[kept]);
                    self.look[kept] = angle;
                }
                mouse.iter().for_each(|counts| self.signed((counts * PER_COUNT).round() as i64));
            }
            Moment::Press { place, .. } => {
                // Zéro pour « aucune cible dessous », et un cran de plus pour le reste.
                let place = place.map(|place| zigzag((place * PER_DEGREE).round() as i64) + 1);
                self.unsigned(place.unwrap_or(0));
            }
            Moment::Shot { hit, .. } => match hit {
                Some((target, zone)) => {
                    self.unsigned(u64::from(target) + 1);
                    self.unsigned(zone as u64);
                }
                None => self.unsigned(0),
            },
            _ => {}
        }
    }

    pub fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.bytes)
    }

    fn unsigned(&mut self, mut value: u64) {
        while value > 0x7f {
            self.bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.bytes.push(value as u8);
    }

    fn signed(&mut self, value: i64) {
        self.unsigned(zigzag(value));
    }
}

/// Les petits nombres négatifs deviennent de petits nombres positifs : 0, −1, 1, −2, 2…
fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

// ---------------------------------------------------------------------------------------------- lecture

/// Lit une partie évènement par évènement, sans la garder en mémoire. S'arrête à la fin, ou à la coupure.
#[derive(Debug)]
pub struct RecordingReader<R> {
    pub conditions: Conditions,
    input: BufReader<R>,
    at: u64,
    look: [i64; 2],
}

impl<R: Read> RecordingReader<R> {
    /// Lit l'en-tête. Échoue, avec une phrase à montrer, si ce n'est pas une partie que cette version sait lire.
    pub fn new(input: R) -> io::Result<Self> {
        let not_a_recording = |reason: &str| io::Error::new(io::ErrorKind::InvalidData, reason.to_owned());
        let mut input = BufReader::new(input);
        let mut start = [0; MAGIC.len()];
        input.read_exact(&mut start).map_err(|_| not_a_recording("ce fichier n'est pas une partie enregistrée"))?;
        if start[..7] != MAGIC[..7] {
            return Err(not_a_recording("ce fichier n'est pas une partie enregistrée"));
        }
        if start != MAGIC {
            return Err(not_a_recording("cette partie a été enregistrée par une autre version du jeu"));
        }
        let mut length = [0; 4];
        input.read_exact(&mut length)?;
        let mut json = Vec::new();
        input.by_ref().take(u64::from(u32::from_le_bytes(length))).read_to_end(&mut json)?;
        Ok(Self { conditions: serde_json::from_slice(&json)?, input, at: 0, look: [0; 2] })
    }

    fn unsigned(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = *self.input.fill_buf().ok()?.first()?;
            self.input.consume(1);
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    fn signed(&mut self) -> Option<i64> {
        self.unsigned().map(unzigzag)
    }

    fn index(&mut self) -> Option<u32> {
        u32::try_from(self.unsigned()?).ok()
    }

    fn shooter(&mut self) -> Option<Shooter> {
        [Shooter::Player, Shooter::Bot].into_iter().nth(self.index()? as usize)
    }

    fn moment(&mut self, kind: u64) -> Option<Moment> {
        Some(match kind {
            0 => Moment::Playing,
            1 => Moment::Paused,
            2 => {
                for kept in 0..2 {
                    self.look[kept] += self.signed()?;
                }
                let [yaw, pitch] = self.look.map(|angle| angle as f32 / PER_DEGREE);
                let mouse = [self.signed()? as f32 / PER_COUNT, self.signed()? as f32 / PER_COUNT];
                Moment::Look { yaw, pitch, mouse }
            }
            3 => {
                let by = self.shooter()?;
                let place = self.unsigned()?.checked_sub(1);
                Moment::Press { by, place: place.map(|place| unzigzag(place) as f32 / PER_DEGREE) }
            }
            4 => Moment::Release { by: self.shooter()? },
            5 => Moment::Under(self.index()?.checked_sub(1)),
            6 => Moment::Appears(self.index()?),
            7 => Moment::Vanishes(self.index()?),
            8 => {
                let by = self.shooter()?;
                let hit = match self.index()?.checked_sub(1) {
                    Some(target) => {
                        let zones = [Zone::Body, Zone::Head, Zone::Arm];
                        Some((target, *zones.get(self.index()? as usize)?))
                    }
                    None => None,
                };
                Moment::Shot { by, hit }
            }
            _ => return None,
        })
    }
}

impl<R: Read> Iterator for RecordingReader<R> {
    type Item = (f64, Moment);

    fn next(&mut self) -> Option<Self::Item> {
        let kind = self.unsigned()?;
        self.at += self.unsigned()?;
        let moment = self.moment(kind)?;
        Some((self.at as f64 / 1e6, moment))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Recording {
        let conditions = Conditions {
            stage: Stage::Arena,
            weapon: "vandal".into(),
            automatic: true,
            bot: Some("Tireur".into()),
            degrees_per_count: 0.07,
        };
        let events = vec![
            (0.0, Moment::Playing),
            (0.0, Moment::Under(None)),
            (0.004, Moment::Look { yaw: -179.998, pitch: 12.345, mouse: [-3.0, 0.5] }),
            (0.008, Moment::Look { yaw: 179.999, pitch: -88.0, mouse: [400.0, -20.0] }),
            (0.0081, Moment::Appears(2)),
            (0.0085, Moment::Under(Some(2))),
            (0.25, Moment::Press { by: Shooter::Player, place: Some(-0.75) }),
            (0.25, Moment::Shot { by: Shooter::Player, hit: Some((2, Zone::Arm)) }),
            (0.2501, Moment::Press { by: Shooter::Bot, place: None }),
            (0.2501, Moment::Release { by: Shooter::Bot }),
            (0.33, Moment::Release { by: Shooter::Player }),
            (0.4, Moment::Vanishes(2)),
            (3600.5, Moment::Shot { by: Shooter::Bot, hit: None }),
            (3601.0, Moment::Paused),
        ];
        Recording { conditions, events }
    }

    fn bytes(recording: &Recording) -> Vec<u8> {
        let mut bytes = Vec::new();
        recording.write(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_recording_survives_the_trip_to_the_disk() {
        let sent = sample();
        let read = Recording::read(&bytes(&sent)[..]).unwrap();
        assert_eq!(read.conditions, sent.conditions);
        assert_eq!(read.events.len(), sent.events.len());
        for ((read_at, read), (sent_at, sent)) in read.events.iter().zip(&sent.events) {
            assert!((read_at - sent_at).abs() < 1e-6);
            assert_eq!(read, sent);
        }
    }

    #[test]
    fn a_file_cut_anywhere_gives_what_it_still_holds() {
        let sent = sample();
        let whole = bytes(&sent);
        let events = Recording::read(&whole[..]).unwrap().events;
        let start = bytes(&Recording { events: Vec::new(), ..sent }).len();
        for length in start..whole.len() {
            let read = Recording::read(&whole[..length]).unwrap().events;
            assert!(read.len() < events.len() && events.starts_with(&read), "coupé à {length} octets");
        }
    }

    #[test]
    fn anything_else_is_refused_with_a_reason() {
        let mut other_version = bytes(&sample());
        other_version[7] = 9;
        for (file, reason) in
            [(&b"GIF89a, pas une partie"[..], "n'est pas"), (b"", "n'est pas"), (&other_version, "version")]
        {
            let error = Recording::read(file).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
    }
}
