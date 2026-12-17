//! Logique pure de Hermes Quota Tray : aucune dependance Windows, testee sur
//! l'hote par `cargo test`. Tout ce qui est decidable sans Windows vit ici.

pub mod auth;
pub mod config;
pub mod geometry;
pub mod install;
pub mod layout;
pub mod model;
pub mod retry;
pub mod text;
pub mod theme;
pub mod time;
