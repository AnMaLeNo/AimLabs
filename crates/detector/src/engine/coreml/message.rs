//! L'encodage protobuf, juste ce qu'il en faut pour écrire un modèle Core ML.

/// Un message en cours d'écriture : une suite de champs, chacun avec son numéro.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Message(Vec<u8>);

impl Message {
    pub fn integer(mut self, field: u32, value: u64) -> Self {
        self.tag(field, 0);
        self.varint(value);
        self
    }

    pub fn bytes(mut self, field: u32, value: &[u8]) -> Self {
        self.tag(field, 2);
        self.varint(value.len() as u64);
        self.0.extend_from_slice(value);
        self
    }

    pub fn text(self, field: u32, value: &str) -> Self {
        self.bytes(field, value.as_bytes())
    }

    pub fn message(self, field: u32, value: Self) -> Self {
        self.bytes(field, &value.0)
    }

    /// Une entrée d'un dictionnaire dont les clés sont des noms.
    pub fn entry(self, field: u32, key: &str, value: Self) -> Self {
        self.message(field, Self::default().text(1, key).message(2, value))
    }

    /// Une liste d'entiers mis bout à bout.
    pub fn integers(self, field: u32, values: impl IntoIterator<Item = u64>) -> Self {
        let mut packed = Self::default();
        values.into_iter().for_each(|value| packed.varint(value));
        self.bytes(field, &packed.0)
    }

    pub fn encoded(&self) -> &[u8] {
        &self.0
    }

    fn tag(&mut self, field: u32, wire: u64) {
        self.varint(u64::from(field) << 3 | wire);
    }

    /// Sept bits par octet, les plus faibles d'abord ; le huitième dit qu'il y a une suite.
    fn varint(&mut self, mut value: u64) {
        while value >= 0x80 {
            self.0.push(value as u8 | 0x80);
            value >>= 7;
        }
        self.0.push(value as u8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_encoded_as_the_format_says() {
        // Les exemples de la documentation de protobuf.
        assert_eq!(Message::default().integer(1, 150).encoded(), [0x08, 0x96, 0x01]);
        assert_eq!(Message::default().text(2, "testing").encoded(), b"\x12\x07testing");
        assert_eq!(Message::default().integers(6, [3, 270, 86942]).encoded(), [0x32, 6, 3, 0x8E, 2, 0x9E, 0xA7, 5]);
    }
}
