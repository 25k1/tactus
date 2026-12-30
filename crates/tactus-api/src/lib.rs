#![forbid(unsafe_code)]

mod capabilities;
pub mod error;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod hex;
pub mod json;
pub mod labels;
mod listed;
pub mod model;
mod provider;
pub mod proxy;
mod service;
pub mod sync;
pub mod wave;

pub use capabilities::Capabilities;
pub use model::*;
pub use provider::*;
pub use service::*;
