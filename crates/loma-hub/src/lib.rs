//! Loma Hub: pairs with Loma, collects sensor readings and keeps their history.
//! Devices reach it through MQTT (see `mqtt`); Loma through the HTTP API.

pub mod pairing;
pub mod store;
