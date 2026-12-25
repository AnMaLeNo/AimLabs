//! Des tampons d'image qui resservent.

use std::mem;
use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Nombre de tampons gardés en attente ; ceux en trop sont rendus au système.
const KEPT: usize = 8;

#[derive(Clone, Default)]
pub(crate) struct Buffers(Arc<Mutex<Vec<Vec<u8>>>>);

impl Buffers {
    /// Un tampon de cette longueur, au contenu quelconque.
    pub fn take(&self, len: usize) -> Buffer {
        let mut bytes = lock(&self.0).pop().unwrap_or_default();
        bytes.resize(len, 0);
        Buffer { bytes, home: self.clone() }
    }
}

/// Un tampon emprunté : il revient de lui-même à ceux qui attendent.
pub(crate) struct Buffer {
    bytes: Vec<u8>,
    home: Buffers,
}

impl From<Vec<u8>> for Buffer {
    fn from(bytes: Vec<u8>) -> Self {
        Self { bytes, home: Buffers::default() }
    }
}

impl Deref for Buffer {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes
    }
}

impl DerefMut for Buffer {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        let bytes = mem::take(&mut self.bytes);
        let mut waiting = lock(&self.home.0);
        if waiting.len() < KEPT {
            waiting.push(bytes);
        }
    }
}

/// Un verrou dont le porteur a paniqué garde des données lisibles : le pont continue.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_returned_buffer_is_used_again() {
        let buffers = Buffers::default();
        let first = buffers.take(1000);
        let place = first.as_ptr();
        drop(first);
        let second = buffers.take(900);
        assert_eq!((second.as_ptr(), second.len()), (place, 900));
    }
}
