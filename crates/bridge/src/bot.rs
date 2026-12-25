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

    /// Où est le jeu (`hôte` ou `hôte:port`). La ligne de commande du programme n'est alors plus lue : elle est à lui.
    pub fn game(mut self, address: &str) -> Self {
        self.address = Some(address.into());
        self
    }

    /// Lit la ligne de commande du programme : `--game hôte[:port]` dit où est le jeu, à défaut la variable `AIMLABS_GAME`,
    /// à défaut cette machine. Avec `--help`, le programme dit comment se servir de lui et s'arrête là. Une option inconnue
    /// est une erreur : mieux vaut le savoir avant d'avoir pris la place d'un autre.
    ///
    /// [`connect`](Self::connect) le fait de lui-même. À appeler avant, une fois tout déclaré, si le programme a quelque chose
    /// de long à préparer : `--help` n'attendra pas.
    pub fn read_command_line(self) -> Result<Self> {
        self.check()?;
        let game = match parse(std::env::args().skip(1))? {
            CommandLine::Play { game } => game.or_else(|| std::env::var("AIMLABS_GAME").ok()),
            CommandLine::Help => {
                print!("{}", usage(&self.hello, &program_name()));
                std::process::exit(0);
            }
        };
        Ok(self.game(game.as_deref().unwrap_or("127.0.0.1")))
    }

    /// Se connecte au jeu, et l'attend s'il n'est pas lancé.
    pub fn connect(self) -> Result<Game> {
        let Some(address) = &self.address else { return self.read_command_line()?.connect() };
        self.check()?;
        let address = complete(address).ok_or_else(|| Error::Address(address.clone()))?;
        Game::join(self.hello, address)
    }

    fn check(&self) -> Result<()> {
        let fault = self.fault.clone().map_or(Ok(()), Err);
        fault.and_then(|()| self.hello.check()).map_err(Error::Declaration)
    }

    fn param(mut self, id: &str, label: &str, help: &str, kind: ParamKind, default: ParamValue) -> Self {
        let (id, label, help) = (id.into(), label.into(), help.into());
        self.hello.params.push(ParamSpec { id, label, help, kind, default, key: None });
        self
    }
}

/// Ce que demande la ligne de commande d'un programme.
#[derive(Debug, PartialEq)]
enum CommandLine {
    Play { game: Option<String> },
    Help,
}

fn parse(mut arguments: impl Iterator<Item = String>) -> Result<CommandLine> {
    let mut game = None;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--help" | "-h" => return Ok(CommandLine::Help),
            "--game" => game = Some(arguments.next().unwrap_or_default()),
            _ => match argument.strip_prefix("--game=") {
                Some(address) => game = Some(address.into()),
                None => return Err(Error::Argument(argument)),
            },
        }
    }
    Ok(CommandLine::Play { game })
}

/// Le nom sous lequel ce programme a été lancé.
fn program_name() -> String {
    let path = std::env::args().next().unwrap_or_default();
    std::path::Path::new(&path).file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// Comment se servir d'un programme, et ce qu'on peut y régler.
fn usage(hello: &Hello, program: &str) -> String {
    let mut text = format!(
        "\
{} {}, un bot pour AimLabs

Usage : {program} [--game HÔTE[:PORT]]

Options :
  --game HÔTE[:PORT]  Où est le jeu [par défaut : ce que dit AIMLABS_GAME, sinon cette machine]
  --help              Affiche cette aide
",
        hello.name, hello.version
    );
    if !hello.params.is_empty() {
        text += "\nRéglages, à changer dans l'interface, ou pour une épreuve : aimlabs bench … --param NOM=VALEUR\n";
    }
    let width = hello.params.iter().map(|param| param.id.chars().count()).max().unwrap_or(0);
    for param in &hello.params {
        let values = match &param.kind {
            ParamKind::Toggle => "true ou false".into(),
            ParamKind::Slider { min, max, unit, .. } => format!("de {min} à {max} {unit}").trim_end().to_owned(),
            ParamKind::Choice { options } => {
                options.iter().map(|option| option.value.as_str()).collect::<Vec<_>>().join(", ")
            }
        };
        let default = match &param.default {
            ParamValue::Toggle(on) => on.to_string(),
            ParamValue::Number(number) => number.to_string(),
            ParamValue::Choice(value) => value.clone(),
        };
        text += &format!("  {:width$}  {} [{values} ; par défaut : {default}]\n", param.id, param.help);
    }
    text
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

    fn read(line: &str) -> Result<CommandLine> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn the_command_line_says_where_the_game_is() {
        for (line, expected) in
            [("--game agent-pc:7777", Some("agent-pc:7777")), ("--game=agent-pc", Some("agent-pc")), ("", None)]
        {
            assert_eq!(read(line).unwrap(), CommandLine::Play { game: expected.map(String::from) });
        }
        assert_eq!(read("--game agent-pc --help").unwrap(), CommandLine::Help);
    }

    #[test]
    fn what_it_does_not_understand_is_refused() {
        for (line, culprit) in
            [("--games agent-pc", "--games"), ("--game agent-pc --verbose", "--verbose"), ("agent-pc", "agent-pc")]
        {
            assert!(read(line).unwrap_err().to_string().contains(culprit), "{line}");
        }
    }

    #[test]
    fn the_help_tells_what_can_be_set() {
        let bot = Bot::new("Tireur")
            .version("1.2")
            .choice("zone", "Zone", "Ce qu'il faut toucher.", &[("body", "Corps"), ("head", "Tête")], "body")
            .slider("margin", "Marge", "Jusqu'où tirer.", 0.0..=1.0, 0.1, "°", 0.5);
        let text = usage(&bot.hello, "tireur");
        for line in [
            "Tireur 1.2, un bot pour AimLabs",
            "Usage : tireur [--game HÔTE[:PORT]]",
            "  zone    Ce qu'il faut toucher. [body, head ; par défaut : body]",
            "  margin  Jusqu'où tirer. [de 0 à 1 ° ; par défaut : 0.5]",
        ] {
            assert!(text.lines().any(|found| found == line), "{line}\n---\n{text}");
        }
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
