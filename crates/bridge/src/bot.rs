//! Un programme de visée se présente : son nom, ses paramètres, ce qu'il veut voir.

use std::net::{IpAddr, SocketAddr};
use std::ops::RangeInclusive;

use aimlabs_core::params::{ParamKind, ParamOption, ParamSpec, ParamValue};

use crate::game::{Error, Game, Result};
use crate::wire::{DEFAULT_PORT, Hello, PROTOCOL, Vision};

/// Un programme de visée qui se présente au jeu.
///
/// Ses paramètres apparaissent dans l'interface dans l'ordre où il les déclare, et s'y règlent pendant qu'il tourne.
pub struct Bot {
    hello: Hello,
    address: Option<String>,
    fault: Option<String>,
}

impl Bot {
    /// `name` est aussi ce qui permet au jeu de retrouver les réglages de la dernière fois.
    pub fn new(name: impl Into<String>) -> Self {
        let hello = Hello {
            protocol: PROTOCOL,
            name: name.into(),
            version: String::new(),
            host: gethostname::gethostname().to_string_lossy().into_owned(),
            params: Vec::new(),
            vision: Vision::square(256),
        };
        Self { hello, address: None, fault: None }
    }

    /// Chaque résultat d'épreuve la garde : c'est ce qui permet de comparer deux versions.
    pub fn version(mut self, version: impl Into<String>) -> Self {
        self.hello.version = version.into();
        self
    }

    /// Un interrupteur. Se lit avec [`Game::toggle`].
    pub fn toggle(self, id: &str, label: &str, help: &str, default: bool) -> Self {
        self.param(id, label, help, ParamKind::Toggle, ParamValue::Toggle(default))
    }

    /// Un nombre entre deux bornes, réglé par pas de `step`. `unit` s'affiche derrière lui (« ms », « ° », ou rien). Se
    /// lit avec [`Game::slider`].
    #[expect(clippy::too_many_arguments, reason = "un curseur est tout cela, et chaque valeur se reconnaît à sa place")]
    pub fn slider(
        self,
        id: &str,
        label: &str,
        help: &str,
        range: RangeInclusive<f64>,
        step: f64,
        unit: &str,
        default: f64,
    ) -> Self {
        let kind = ParamKind::Slider { min: *range.start(), max: *range.end(), step, unit: unit.into() };
        self.param(id, label, help, kind, ParamValue::Number(default))
    }

    /// Une option parmi plusieurs, chacune donnée par sa valeur et le texte à montrer. Se lit avec [`Game::choice`].
    pub fn choice(self, id: &str, label: &str, help: &str, options: &[(&str, &str)], default: &str) -> Self {
        let option = |(value, label): &(&str, &str)| ParamOption { value: (*value).into(), label: (*label).into() };
        let kind = ParamKind::Choice { options: options.iter().map(option).collect() };
        self.param(id, label, help, kind, ParamValue::Choice(default.into()))
    }

    /// La touche qui, en jeu, inverse l'interrupteur ou passe à l'option suivante du dernier paramètre déclaré. Elle porte
    /// son nom du web : `KeyV`, `F1`, `MouseBack`…
    pub fn key(mut self, key: &str) -> Self {
        match self.hello.params.last_mut() {
            Some(param) if !matches!(param.kind, ParamKind::Slider { .. }) => param.key = Some(key.into()),
            _ => self.fault = Some(format!("la touche {key} ne suit ni un interrupteur ni un choix")),
        }
        self
    }

    /// Ce qu'il regarde. Par défaut, un carré de 256 pixels autour du réticule.
    pub fn sees(mut self, vision: Vision) -> Self {
        self.hello.vision = vision;
        self
    }

    /// Où est le jeu (`hôte` ou `hôte:port`), au lieu de l'option `--game` et de `AIMLABS_GAME`.
    pub fn game(mut self, address: &str) -> Self {
        self.address = Some(address.into());
        self
    }

    /// Se connecte au jeu, et l'attend s'il n'est pas lancé. L'adresse est celle de l'option `--game hôte[:port]` du
    /// programme, sinon celle de la variable `AIMLABS_GAME`, sinon cette machine.
    pub fn connect(self) -> Result<Game> {
        self.fault.map_or(Ok(()), Err).and_then(|()| self.hello.check()).map_err(Error::Declaration)?;
        let address = self
            .address
            .or_else(|| option(std::env::args(), "--game"))
            .or_else(|| std::env::var("AIMLABS_GAME").ok())
            .unwrap_or_else(|| "127.0.0.1".into());
        Game::join(self.hello, complete(&address).ok_or(Error::Address(address))?)
    }

    fn param(mut self, id: &str, label: &str, help: &str, kind: ParamKind, default: ParamValue) -> Self {
        let (id, label, help) = (id.into(), label.into(), help.into());
        self.hello.params.push(ParamSpec { id, label, help, kind, default, key: None });
        self
    }
}

/// La valeur d'une option de la ligne de commande, écrite `--nom valeur` ou `--nom=valeur`.
fn option(mut arguments: impl Iterator<Item = String>, name: &str) -> Option<String> {
    while let Some(argument) = arguments.next() {
        match argument.strip_prefix(name) {
            Some("") => return Some(arguments.next().unwrap_or_default()),
            Some(rest) if rest.starts_with('=') => return Some(rest[1..].into()),
            _ => {}
        }
    }
    None
}

/// L'adresse avec son port. `None` si elle n'a pas de sens.
fn complete(address: &str) -> Option<String> {
    let address = address.trim();
    if address.parse::<SocketAddr>().is_ok() {
        return Some(address.into());
    }
    if let Ok(ip) = address.parse::<IpAddr>() {
        return Some(SocketAddr::new(ip, DEFAULT_PORT).to_string());
    }
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (address, DEFAULT_PORT),
    };
    let plausible = !host.is_empty() && !host.contains(|c: char| c.is_whitespace() || ":/".contains(c));
    plausible.then(|| format!("{host}:{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_gets_the_usual_port_unless_it_has_one() {
        for (given, expected) in [
            ("127.0.0.1", "127.0.0.1:7777"),
            ("192.168.1.181:9000", "192.168.1.181:9000"),
            ("agent-pc", "agent-pc:7777"),
            ("agent-pc.local:7000", "agent-pc.local:7000"),
            ("::1", "[::1]:7777"),
            ("[::1]:80", "[::1]:80"),
        ] {
            assert_eq!(complete(given).as_deref(), Some(expected));
        }
        for nonsense in ["", ":7777", "agent-pc:", "agent-pc:port", "http://agent-pc:7777", "un pc", "agent-pc:70000"] {
            assert_eq!(complete(nonsense), None, "{nonsense}");
        }
    }

    #[test]
    fn the_command_line_says_where_the_game_is() {
        let ask = |line: &str| option(line.split(' ').map(String::from), "--game");
        assert_eq!(ask("tireur --game agent-pc:7777 --verbose").as_deref(), Some("agent-pc:7777"));
        assert_eq!(ask("tireur --verbose --game=agent-pc").as_deref(), Some("agent-pc"));
        assert_eq!(ask("tireur --games agent-pc"), None);
        assert_eq!(ask("tireur"), None);
    }

    #[test]
    fn a_badly_declared_program_does_not_even_try_to_connect() {
        let refused = |bot: Bot| match bot.connect() {
            Err(Error::Declaration(reason)) => reason,
            _ => panic!("il aurait dû être refusé"),
        };
        let slider = |min, max, default| Bot::new("Essai").slider("speed", "Vitesse", "", min..=max, 0.1, "", default);
        assert!(refused(slider(1.0, 0.0, 0.5)).contains("speed"));
        assert!(refused(slider(0.0, 1.0, 2.0)).contains("speed"));
        assert!(refused(slider(0.0, 1.0, f64::NAN)).contains("speed"));
        assert!(refused(slider(0.0, 1.0, 0.5).key("KeyV")).contains("KeyV"));
        assert!(refused(Bot::new("Essai").toggle("a", "A", "", true).toggle("a", "B", "", true)).contains("« a »"));
        assert!(refused(Bot::new("Essai").choice("zone", "Zone", "", &[("head", "Tête")], "tail")).contains("zone"));
        assert!(refused(Bot::new(" ")).contains("nom"));
    }

    #[test]
    fn a_senseless_address_is_refused() {
        assert!(matches!(Bot::new("Essai").game("http://pc").connect(), Err(Error::Address(_))));
    }
}
