//! Le pont entre le jeu et un programme de visée.
//!
//! Le programme se connecte au jeu en TCP, dit quelle partie de l'écran il veut voir, reçoit les images et renvoie ses
//! décisions. Sur la même machine ou à travers le réseau, c'est le même code.

pub mod wire;
