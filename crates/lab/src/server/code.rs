//! Le code qui ouvre l'interface aux autres machines du réseau.

use std::io;

use subtle::ConstantTimeEq;

use crate::disk::{self, Disk};
use crate::id;

#[derive(Clone, PartialEq, Eq)]
pub struct Code(String);

impl Code {
    /// Soixante bits : à deviner par le réseau, il faudrait des millénaires ; à recopier, douze caractères.
    const LENGTH: usize = 12;

    /// Celui qui est gardé sur le disque, ou un nouveau, que seul le propriétaire du fichier peut lire.
    pub fn open(disk: &Disk) -> io::Result<Self> {
        let path = disk.path("remote-code");
        let kept = std::fs::read_to_string(&path).unwrap_or_default();
        let kept = kept.trim();
        if kept.len() == Self::LENGTH && kept.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Ok(Self(kept.to_owned()));
        }
        let new = Self(id::random(Self::LENGTH));
        disk::replace(&path, new.0.as_bytes(), true)?;
        Ok(new)
    }

    /// Met le même temps à répondre où que soit la première différence.
    pub fn is(&self, given: &str) -> bool {
        self.0.as_bytes().ct_eq(given.as_bytes()).into()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::journal::Journal;

    #[test]
    fn the_code_is_kept_and_only_replaced_when_it_is_unusable() {
        let scratch = tempfile::tempdir().unwrap();
        let disk = Disk::open(scratch.path().into(), Journal::new()).unwrap();
        let first = Code::open(&disk).unwrap();
        assert!(first == Code::open(&disk).unwrap());
        assert!(first.is(first.as_str()) && !first.is("") && !first.is(&first.as_str()[1..]));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(disk.path("remote-code")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::write(disk.path("remote-code"), "").unwrap();
        assert!(first != Code::open(&disk).unwrap());
    }
}
