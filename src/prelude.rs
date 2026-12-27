//! Application basic imports.
#![allow(unused_imports)]

pub use crate::config::{Config, Lang};

pub use atoman::{
    config::ConfigExt,
    logger::{error, info, log, warn, Logger},
    Result, StateGuard,
};
pub use macron::path;

// pub use serde::{Deserialize, Serialize};
