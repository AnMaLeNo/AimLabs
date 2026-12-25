//! Les paramètres d'un programme de visée : il les déclare, l'interface les montre, le jeu lui transmet chaque
//! changement pendant qu'il tourne.

use std::fmt;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct ParamSpec {
    pub id: String,
    pub label: String,
    /// Une phrase d'explication, montrée sous le réglage.
    pub help: String,
    pub kind: ParamKind,
    pub default: ParamValue,
    /// Touche qui l'inverse en jeu (interrupteur) ou passe au choix suivant.
    pub key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub enum ParamKind {
    Toggle,
    Slider { min: f64, max: f64, step: f64, unit: String },
    Choice { options: Vec<ParamOption> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "types.ts")]
pub struct ParamOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export_to = "types.ts")]
pub enum ParamValue {
    Toggle(bool),
    Number(f64),
    Choice(String),
}

/// Comme on l'écrit au terminal, après le nom du réglage et un signe égal.
impl fmt::Display for ParamValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Toggle(on) => on.fmt(f),
            Self::Number(number) => number.fmt(f),
            Self::Choice(choice) => choice.fmt(f),
        }
    }
}

/// Un nombre écrit à la française, sans zéros inutiles : `0,35`, `60`.
pub(crate) fn french(value: f64) -> String {
    let text = format!("{value:.4}").replace('.', ",");
    text.trim_end_matches('0').trim_end_matches(',').to_owned()
}

impl ParamSpec {
    /// Ce réglage et cette valeur, en clair : « Zone visée : Tête », « Tirer : oui », « Vitesse : 300 °/s ».
    pub fn told(&self, value: &ParamValue) -> String {
        let value = match (&self.kind, value) {
            (_, ParamValue::Toggle(on)) => if *on { "oui" } else { "non" }.to_owned(),
            (ParamKind::Slider { unit, .. }, ParamValue::Number(number)) if !unit.is_empty() => {
                format!("{}\u{a0}{unit}", french(*number))
            }
            (_, ParamValue::Number(number)) => french(*number),
            (ParamKind::Choice { options }, ParamValue::Choice(choice)) => {
                let option = options.iter().find(|option| option.value == *choice);
                option.map_or(choice, |option| &option.label).clone()
            }
            (_, ParamValue::Choice(choice)) => choice.clone(),
        };
        format!("{} : {value}", self.label)
    }

    /// La valeur ramenée à ce que ce paramètre accepte, ou `None` si elle n'est pas du bon type.
    pub fn accept(&self, value: &ParamValue) -> Option<ParamValue> {
        match (&self.kind, value) {
            (ParamKind::Toggle, ParamValue::Toggle(_)) => Some(value.clone()),
            (ParamKind::Slider { min, max, .. }, ParamValue::Number(number)) if number.is_finite() => {
                Some(ParamValue::Number(number.clamp(*min, *max)))
            }
            (ParamKind::Choice { options }, ParamValue::Choice(choice)) => {
                options.iter().any(|option| option.value == *choice).then(|| value.clone())
            }
            _ => None,
        }
    }

    /// La valeur suivante quand on appuie sur la touche du paramètre.
    pub fn next(&self, current: &ParamValue) -> Option<ParamValue> {
        match (&self.kind, current) {
            (ParamKind::Toggle, ParamValue::Toggle(on)) => Some(ParamValue::Toggle(!on)),
            (ParamKind::Choice { options }, ParamValue::Choice(choice)) => {
                let position = options.iter().position(|option| option.value == *choice)?;
                options.get((position + 1) % options.len()).map(|option| ParamValue::Choice(option.value.clone()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(values: &[&str]) -> ParamSpec {
        let options =
            values.iter().map(|value| ParamOption { value: (*value).into(), label: (*value).into() }).collect();
        ParamSpec {
            id: "zone".into(),
            label: "Zone".into(),
            help: String::new(),
            kind: ParamKind::Choice { options },
            default: ParamValue::Choice(values[0].into()),
            key: None,
        }
    }

    #[test]
    fn a_key_goes_round_the_choices() {
        let spec = choice(&["body", "head"]);
        assert_eq!(spec.next(&spec.default), Some(ParamValue::Choice("head".into())));
        assert_eq!(spec.next(&ParamValue::Choice("head".into())), Some(ParamValue::Choice("body".into())));
    }

    /// Comme l'interface les écrit : une virgule, pas de zéro inutile, le nom d'un choix et non son code.
    #[test]
    fn a_setting_is_told_in_plain_words() {
        let of = |kind: ParamKind, label: &str| ParamSpec { kind, label: label.into(), ..choice(&["x"]) };
        let slider = |unit: &str| ParamKind::Slider { min: 0.0, max: 2000.0, step: 0.05, unit: unit.into() };
        let option = ParamOption { value: "head".into(), label: "Tête".into() };
        let zone = of(ParamKind::Choice { options: vec![option] }, "Zone visée");
        assert_eq!(zone.told(&ParamValue::Choice("head".into())), "Zone visée : Tête");
        assert_eq!(of(ParamKind::Toggle, "Tirer").told(&ParamValue::Toggle(true)), "Tirer : oui");
        assert_eq!(of(slider(""), "Confiance").told(&ParamValue::Number(0.1 + 0.2)), "Confiance : 0,3");
        assert_eq!(of(slider("°/s"), "Vitesse").told(&ParamValue::Number(300.0)), "Vitesse : 300\u{a0}°/s");
        assert_eq!(of(slider("px"), "Marge").told(&ParamValue::Number(-2.5)), "Marge : -2,5\u{a0}px");
    }

    #[test]
    fn a_value_is_brought_back_into_its_bounds_or_refused() {
        let slider = ParamSpec {
            kind: ParamKind::Slider { min: 0.0, max: 1.0, step: 0.05, unit: String::new() },
            default: ParamValue::Number(0.5),
            ..choice(&["x"])
        };
        assert_eq!(slider.accept(&ParamValue::Number(3.0)), Some(ParamValue::Number(1.0)));
        assert_eq!(slider.accept(&ParamValue::Number(f64::NAN)), None);
        assert_eq!(slider.accept(&ParamValue::Toggle(true)), None);
        assert_eq!(choice(&["body"]).accept(&ParamValue::Choice("tail".into())), None);
    }
}
