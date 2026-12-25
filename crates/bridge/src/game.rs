//! La partie, vue d'un programme de visée : les images arrivent, ses décisions repartent.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, Instant};

use aimlabs_core::bot::{BotCommand, Drawing, DrawnShape};
use aimlabs_core::params::ParamValue;
use aimlabs_core::settings::Rules;

use crate::frame::Frame;
use crate::link::Link;
use crate::wire::{COMMAND_SIZE, Goodbye, Hello, Kind, Thought, Vision, command_to_bytes, is_drawable};

pub type Result<T> = std::result::Result<T, Error>;

/// Pourquoi le programme ne peut pas continuer. Une coupure n'en est pas une raison : il attend que le jeu revienne.
#[derive(thiserror::Error)]
pub enum Error {
    #[error("adresse du jeu incomprise : « {0} ». Il faut un hôte, ou un hôte et un port : 192.168.1.181:7777")]
    Address(String),
    #[error("option inconnue : « {0} ». Ce bot ne connaît que --game et --help")]
    Argument(String),
    #[error("ce qui répond en {0} n'est pas AimLabs")]
    NotTheGame(String),
    #[error("bot mal déclaré : {0}")]
    Declaration(String),
    #[error("le jeu a refusé ce bot : {0}")]
    Refused(String),
    #[error("{0} : une valeur n'est pas un nombre (une division par zéro, sans doute)")]
    NotANumber(&'static str),
}

/// Un `main` qui rend une erreur la montre par `Debug` : autant que ce soit la phrase.
impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

/// Le jeu, une fois connecté.
///
/// Un fil reçoit les images en continu et ne garde que la plus récente. Si le jeu s'arrête, [`Game::next_frame`] attend
/// qu'il revienne et reprend ; ce qui est envoyé entre-temps est perdu, et n'aurait plus de sens.
pub struct Game {
    hello: Hello,
    address: String,
    link: Link,
    rules: Rules,
    values: BTreeMap<String, ParamValue>,
    thinking: Option<Thinking>,
    /// Il dessine : le jeu doit savoir quelle image il regarde.
    draws: bool,
}

/// L'image en main.
struct Thinking {
    frame: u64,
    since: Instant,
    /// Temps écoulé à la première commande.
    decided: Option<Duration>,
}

impl Game {
    pub(crate) fn join(hello: Hello, address: String) -> Result<Self> {
        let (link, welcome) = Link::open(&hello, &address)?;
        let values = hello.values(Some(&welcome.params));
        Ok(Self { hello, address, link, rules: welcome.rules, values, thinking: None, draws: false })
    }

    /// Attend l'image suivante : la plus récente, celles que le programme n'a pas eu le temps de voir sont sautées. Si le
    /// jeu n'est plus là, attend qu'il revienne. `None` : la personne qui joue a demandé au programme de s'arrêter.
    pub fn next_frame(&mut self) -> Result<Option<Frame>> {
        if let Some(Thinking { frame, since, decided }) = self.thinking.take() {
            let think_us = decided.unwrap_or_else(|| since.elapsed()).as_micros() as u32;
            self.link.send(Kind::Thought, &Thought { frame, think_us }.to_bytes());
        }
        loop {
            let news = self.link.wait();
            if let Some(rules) = news.rules {
                self.rules = rules;
            }
            if let Some(values) = news.params {
                self.values = self.hello.values(Some(&values));
            }
            if let Some((frame, since)) = news.frame {
                if self.draws {
                    self.link.send(Kind::Looking, &frame.id().to_le_bytes());
                }
                self.thinking = Some(Thinking { frame: frame.id(), since, decided: None });
                return Ok(Some(frame));
            }
            match news.end {
                None => {}
                Some(Goodbye::Stop) => return Ok(None),
                Some(Goodbye::Refused { reason }) => return Err(Error::Refused(reason)),
                Some(Goodbye::Closing) => {
                    eprintln!("Le jeu n'est plus là.");
                    let (link, welcome) = Link::open(&self.hello, &self.address)?;
                    self.link = link;
                    self.rules = welcome.rules;
                    self.values = self.hello.values(Some(&welcome.params));
                }
            }
        }
    }

    /// Tourne la vue de tant de degrés vers la droite et vers le haut.
    pub fn turn(&mut self, right: f32, up: f32) -> Result<()> {
        finite("turn", [right, up])?;
        self.command(BotCommand::Turn { right, up })
    }

    /// Amène le réticule sur ce que l'image montrait en ce point, même si la vue a tourné depuis.
    pub fn aim_at(&mut self, frame: &Frame, x: f32, y: f32) -> Result<()> {
        finite("aim_at", [x, y])?;
        self.command(BotCommand::AimAt { frame: frame.id(), x, y })
    }

    /// Tire tout de suite.
    pub fn fire(&mut self) -> Result<()> {
        self.command(BotCommand::Fire)
    }

    /// Tire `after` secondes après l'instant que montrait l'image ([`Frame::time`]) : le jeu exécute à cet instant-là, le
    /// temps que la commande met à arriver ne compte pas. Un instant déjà passé vaut « tout de suite ». Remplace un tir
    /// déjà prévu.
    pub fn fire_at(&mut self, frame: &Frame, after: f64) -> Result<()> {
        finite("fire_at", [after as f32])?;
        self.command(BotCommand::FireAt { frame: frame.id(), after_us: (after * 1e6).round() as u32 })
    }

    /// Annule le tir prévu.
    pub fn hold_fire(&mut self) -> Result<()> {
        self.command(BotCommand::HoldFire)
    }

    /// Dit au jeu : « sur cette image, la cible est sous le réticule ». Ne tire pas ; certaines épreuves le jugent.
    pub fn mark(&mut self, frame: &Frame) -> Result<()> {
        self.command(BotCommand::Mark { frame: frame.id() })
    }

    /// Montre, par-dessus le jeu et dans l'interface, ce que le programme a vu sur cette image. Le dessin vaut pour elle
    /// seule : une image traitée sans dessin l'efface.
    pub fn draw(&mut self, frame: &Frame, shapes: impl IntoIterator<Item = DrawnShape>) -> Result<()> {
        let drawing = Drawing { frame: frame.id(), shapes: shapes.into_iter().collect() };
        if !drawing.shapes.iter().all(is_drawable) {
            return Err(Error::NotANumber("draw"));
        }
        self.draws = true;
        self.link.send_json(Kind::Drawing, &drawing);
        Ok(())
    }

    /// Écrit dans le journal de l'interface.
    pub fn log(&mut self, text: impl fmt::Display) -> Result<()> {
        let mut text = text.to_string();
        text.truncate(text.floor_char_boundary(Kind::Log.max_len()));
        self.link.send(Kind::Log, text.as_bytes());
        Ok(())
    }

    /// Change ce que le programme regarde.
    pub fn sees(&mut self, vision: Vision) -> Result<()> {
        self.hello.vision = vision;
        self.link.send_json(Kind::Vision, &vision);
        Ok(())
    }

    /// Le jeu tourne sur une autre machine.
    pub fn is_remote(&self) -> bool {
        self.link.is_remote()
    }

    /// Ce que le programme a le droit de faire et de savoir.
    pub fn rules(&self) -> Rules {
        self.rules
    }

    /// La valeur en vigueur d'un interrupteur.
    ///
    /// # Panics
    /// Comme [`slider`](Self::slider) et [`choice`](Self::choice), si le programme n'a pas déclaré ce paramètre.
    pub fn toggle(&self, id: &str) -> bool {
        match self.values.get(id) {
            Some(ParamValue::Toggle(on)) => *on,
            _ => undeclared("d'interrupteur", id),
        }
    }

    /// La valeur en vigueur d'un curseur.
    pub fn slider(&self, id: &str) -> f64 {
        match self.values.get(id) {
            Some(ParamValue::Number(number)) => *number,
            _ => undeclared("de curseur", id),
        }
    }

    /// L'option en vigueur d'un choix.
    pub fn choice(&self, id: &str) -> &str {
        match self.values.get(id) {
            Some(ParamValue::Choice(value)) => value,
            _ => undeclared("de choix", id),
        }
    }

    fn command(&mut self, command: BotCommand) -> Result<()> {
        let mut message = [0; 8 + COMMAND_SIZE];
        if let Some(thinking) = &mut self.thinking {
            thinking.decided.get_or_insert_with(|| thinking.since.elapsed());
            message[..8].copy_from_slice(&thinking.frame.to_le_bytes());
        }
        message[8..].copy_from_slice(&command_to_bytes(command));
        self.link.send(Kind::Commands, &message);
        Ok(())
    }
}

fn undeclared(kind: &str, id: &str) -> ! {
    panic!("ce bot n'a pas déclaré {kind} « {id} »")
}

fn finite<const N: usize>(what: &'static str, values: [f32; N]) -> Result<()> {
    values.iter().all(|value| value.is_finite()).then_some(()).ok_or(Error::NotANumber(what))
}
