//! Project Krestel host daemon (kresteld).
//!
//! Four passive stages:
//! 1. acquisition  — read and validate NDJSON v1.0
//! 2. detection    — aggressive single-indicator hooks per radio
//! 3. classification — independent Urgency/Confidence + blunt headlines
//! 4. incidents + storage — correlation, SQLite WAL index, raw capture ring
//!
//! Plus the pocket alert pattern engine and a read-only local HTTP API.

pub mod acquisition;
pub mod alerts;
pub mod classification;
pub mod detection;
pub mod http_api;
pub mod incidents;
pub mod json;
pub mod live_input;
pub mod pipeline;
pub mod sqlite;
pub mod storage;
