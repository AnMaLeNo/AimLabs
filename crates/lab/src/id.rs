//! Les noms que le labo donne : ceux des fichiers gardés, et le code qui ouvre l'interface aux autres machines.

use std::fmt;

/// L'alphabet de Crockford : sans lettres qui se confondent, et rangé comme les octets, donc un nom se trie comme le
/// nombre qu'il écrit.
const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// Le nom d'un résultat ou d'une partie : son instant, puis de quoi en distinguer deux de la même seconde. Les noms se
/// trient par date et n'ont rien à échapper, ni dans une adresse ni sur un disque.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(String);

impl Id {
    /// Caractères de l'instant : 35 bits de secondes, de quoi aller jusqu'en l'an 3058.
    const INSTANT: usize = 7;
    /// Caractères au hasard.
    const CHANCE: usize = 4;
    const LONGEST: usize = 64;

    /// `started_at` : secondes depuis 1970.
    pub fn new(started_at: u64) -> Self {
        let instant = (0..Self::INSTANT).rev().map(|place| letter((started_at >> (5 * place)) as u8));
        Self(instant.collect::<String>() + &random(Self::CHANCE))
    }

    /// Un nom venu d'ailleurs (une adresse, un fichier copié à la main), s'il ne peut désigner qu'un fichier du dossier
    /// où on le cherche.
    pub fn parse(text: &str) -> Option<Self> {
        let harmless = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_';
        // Un tiret au début passerait pour une option sur une ligne de commande.
        let named = text.bytes().all(harmless) && text.starts_with(|first: char| first.is_ascii_alphanumeric());
        (named && text.len() <= Self::LONGEST).then(|| Self(text.to_owned()))
    }

    /// L'instant que porte ce nom. `None` si ce n'est pas nous qui l'avons donné.
    pub fn started_at(&self) -> Option<u64> {
        let instant = self.0.get(..Self::INSTANT).filter(|_| self.0.len() == Self::INSTANT + Self::CHANCE)?;
        instant.bytes().try_fold(0, |instant, letter| {
            let value = ALPHABET.iter().position(|known| *known == letter)?;
            Some(instant << 5 | value as u64)
        })
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `length` caractères imprévisibles, cinq bits chacun.
pub fn random(length: usize) -> String {
    let mut bytes = vec![0; length];
    getrandom::fill(&mut bytes).expect("le système ne donne pas de hasard");
    bytes.into_iter().map(letter).collect()
}

fn letter(value: u8) -> char {
    char::from(ALPHABET[usize::from(value % 32)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_by_date() {
        let instants = [0, 1, 31, 32, 1_000_000_000, 1_798_000_000, 1_798_000_001, 4_000_000_000];
        let names: Vec<Id> = instants.into_iter().map(Id::new).collect();
        assert!(names.is_sorted(), "{names:?}");
        assert!(names.iter().all(|name| name.as_str().len() == 11 && Id::parse(name.as_str()).as_ref() == Some(name)));
        assert_eq!(names.iter().map(|name| name.started_at().unwrap()).collect::<Vec<_>>(), instants);
        assert!(["mon-essai", "une-partie1", "1kvp5f0"].iter().all(|name| Id(name.to_string()).started_at().is_none()));
    }

    #[test]
    fn two_names_of_the_same_second_differ() {
        let names: std::collections::BTreeSet<Id> = (0..50).map(|_| Id::new(1_798_000_000)).collect();
        assert_eq!(names.len(), 50);
    }

    #[test]
    fn a_name_cannot_lead_elsewhere() {
        for escape in ["", "..", "../settings", "a/b", "a\\b", "a.json", "a b", "é", "a%2fb", "--x", &"a".repeat(65)] {
            assert_eq!(Id::parse(escape), None, "{escape:?}");
        }
        assert!(Id::parse("mon-essai_2").is_some());
    }
}
