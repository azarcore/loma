//! Loma Hub: pairs with Loma, collects sensor readings and keeps their history.
//! Devices reach it through MQTT (see `mqtt`); Loma through the HTTP API.

pub mod api;
pub mod automations_api;
pub mod automator;
pub mod mqtt;
pub mod page;
pub mod pairing;
pub mod rules;
pub mod schedule;
pub mod store;
pub mod switcher;
pub mod tailscale;
