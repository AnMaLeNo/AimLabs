//! Clap parle anglais : son aide et ses erreurs, en français.

use std::error::Error as _;
use std::str::FromStr;

use clap::builder::StyledStr;
use clap::error::{ContextKind, Error, ErrorFormatter, ErrorKind};
use clap::{Command, CommandFactory, FromArgMatches};
use serde::de::value::StrDeserializer;
use serde::de::{DeserializeOwned, IntoDeserializer};

/// Lit la ligne de commande, ou dit ce qui n'y va pas et s'arrête.
pub fn parse<T: CommandFactory + FromArgMatches>() -> T {
    let read = translated(T::command()).try_get_matches().and_then(|matches| T::from_arg_matches(&matches));
    read.unwrap_or_else(|error| error.apply::<French>().exit())
}

fn translated(command: Command) -> Command {
    let title = *command.get_styles().get_header();
    let mut help = format!("{{about}}\n\n{title}Usage :{title:#} {{usage}}");
    let mut section = |name: &str, tag: &str| help += &format!("\n\n{title}{name} :{title:#}\n{{{tag}}}");
    if command.has_subcommands() {
        section("Commandes", "subcommands");
    }
    if command.get_positionals().next().is_some() {
        section("Arguments", "positionals");
    }
    section("Options", "options");
    command.help_template(help).subcommand_value_name("COMMANDE").mut_subcommands(translated)
}

struct French;

impl ErrorFormatter for French {
    fn format_error(error: &Error<Self>) -> StyledStr {
        let told = |kind| error.get(kind).map(|value| value.to_string().replace('\n', " ")).unwrap_or_default();
        let (argument, value) = (told(ContextKind::InvalidArg), told(ContextKind::InvalidValue));
        let what = match error.kind() {
            ErrorKind::UnknownArgument => format!("« {argument} » n'existe pas"),
            ErrorKind::InvalidSubcommand => {
                format!("la commande « {} » n'existe pas", told(ContextKind::InvalidSubcommand))
            }
            ErrorKind::InvalidValue if value.is_empty() => format!("il manque une valeur à « {argument} »"),
            ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
                let why = error.source().map_or(String::new(), |why| format!(" : {why}"));
                format!("« {value} » ne convient pas à « {argument} »{why}")
            }
            ErrorKind::MissingRequiredArgument => format!("il manque « {argument} »"),
            ErrorKind::ArgumentConflict => match told(ContextKind::PriorArg) {
                prior if prior == argument => format!("« {argument} » ne se dit qu'une fois"),
                prior => format!("« {argument} » ne va pas avec « {prior} »"),
            },
            kind => kind.to_string(),
        };
        let close = [ContextKind::SuggestedArg, ContextKind::SuggestedSubcommand, ContextKind::SuggestedValue];
        let close = close.map(told).into_iter().find(|name| !name.is_empty());
        let close = close.map_or(String::new(), |name| format!(" ; voulais-tu dire « {name} » ?"));
        format!("aimlabs : {what}{close}\nL'aide : --help\n").into()
    }
}

/// Un nombre.
pub fn number<T: FromStr>(text: &str) -> Result<T, &'static str> {
    text.parse().map_err(|_| "ce n'est pas un nombre qu'on peut mettre ici")
}

/// Une valeur sous le nom qu'elle a dans les fichiers et dans l'interface (`oneBullet`).
pub fn named<T: DeserializeOwned>(name: &str) -> Result<T, Unnamed> {
    let name: StrDeserializer<'_, Unnamed> = name.into_deserializer();
    T::deserialize(name)
}

/// Aucune valeur ne porte ce nom.
#[derive(Debug, Clone, PartialEq)]
pub struct Unnamed(String);

impl std::fmt::Display for Unnamed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Unnamed {}

impl serde::de::Error for Unnamed {
    fn custom<T: std::fmt::Display>(message: T) -> Self {
        Self(message.to_string())
    }

    fn unknown_variant(_: &str, expected: &'static [&'static str]) -> Self {
        Self(format!("il y a {}", expected.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use aimlabs_core::bench::CrossingSuccess;

    use super::*;
    use crate::Cli;

    fn refused(line: &str) -> String {
        let command = translated(Cli::command());
        command.try_get_matches_from(line.split(' ')).unwrap_err().apply::<French>().to_string()
    }

    /// Les mots que clap met de lui-même.
    fn speaks_english(text: &str) -> bool {
        ["error", "Usage:", "Print", "Commands", "default", "unexpected", "invalid", "required", "help for", "value "]
            .iter()
            .any(|word| text.contains(word))
    }

    #[test]
    fn the_help_is_in_french() {
        for command in ["", "play", "bench", "bench crossing", "bench situations", "bench aim", "runs", "new-bot"] {
            let help = refused(format!("aimlabs {command} --help").replace("  ", " ").trim_end());
            assert!(help.contains("Options :") && help.contains("Montre cette aide"), "{help}");
            assert!(!speaks_english(&help), "{help}");
        }
        assert!(refused("aimlabs runs --help").contains("Arguments :"));
        assert!(refused("aimlabs --help").contains("Commandes :"));
    }

    #[test]
    fn a_mistake_is_told_in_french() {
        for (line, said) in [
            ("aimlabs ben", "la commande « ben » n'existe pas ; voulais-tu dire « bench » ?"),
            ("aimlabs bench crossing --speeed 3", "« --speeed » n'existe pas ; voulais-tu dire « --speed » ?"),
            ("aimlabs bench crossing --speed", "il manque une valeur à « --speed <M/S> »"),
            (
                "aimlabs bench crossing --speed vite",
                "« vite » ne convient pas à « --speed <M/S> » : ce n'est pas un nombre",
            ),
            (
                "aimlabs bench crossing --success touché",
                "« touché » ne convient pas à « --success <CRITÈRE> » : il y a seen, hit, oneBullet",
            ),
            (
                "aimlabs bench aim --view grand",
                "« grand » ne convient pas à « --view <LARGEURxHAUTEUR> » : il faut une taille",
            ),
            ("aimlabs bench aim --bot a --bot b", "« --bot <BOT> » ne se dit qu'une fois"),
            ("aimlabs bench aim --bot a --ceiling", "« --bot <BOT> » ne va pas avec « --ceiling »"),
            ("aimlabs new-bot", "il manque « <NOM> »"),
        ] {
            let told = refused(line);
            assert!(told.starts_with(&format!("aimlabs : {said}")), "{line} : {told}");
            assert!(!speaks_english(&told), "{told}");
        }
    }

    #[test]
    fn a_value_is_known_by_its_name() {
        assert_eq!(named("oneBullet"), Ok(CrossingSuccess::OneBullet));
        assert_eq!(named::<CrossingSuccess>("one"), Err(Unnamed("il y a seen, hit, oneBullet".into())));
    }
}
