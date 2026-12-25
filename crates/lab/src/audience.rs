//! Qui regarde. Sans personne, le labo ne demande rien au jeu et ne relit rien.

use std::sync::Arc;

use tokio::sync::watch;

#[derive(Default)]
pub struct Audience(watch::Sender<usize>);

/// Une personne qui regarde, tant qu'il n'est pas rendu.
pub struct Ticket(Arc<Audience>);

impl Audience {
    pub fn enter(self: &Arc<Self>) -> Ticket {
        self.0.send_modify(|count| *count += 1);
        Ticket(self.clone())
    }

    pub fn is_empty(&self) -> bool {
        *self.0.borrow() == 0
    }

    /// Attend qu'il y ait quelqu'un.
    pub async fn present(&self) {
        // Ne peut pas échouer : l'émetteur est dans `self`.
        let _ = self.0.subscribe().wait_for(|count| *count > 0).await;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.0.send_modify(|count| *count -= 1);
    }
}
