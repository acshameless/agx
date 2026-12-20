pub mod adapters;
pub mod config;
pub mod crypto;
pub mod distill;
pub mod doctor;
pub mod env_diff;
pub mod fork;
pub mod handoff;
pub mod hooks;
pub mod index;
pub mod mcp;
pub mod model;
pub mod pr;
pub mod redact;
pub mod s3;
pub mod schema;
pub mod setup;
pub mod skills;
pub mod store;
pub mod sync;
pub mod tui;

#[cfg(test)]
pub(crate) static ENV_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
