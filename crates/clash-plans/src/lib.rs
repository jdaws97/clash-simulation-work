//! Plans library for the offline Clash workspace.

#![forbid(unsafe_code)]

pub mod armies;
pub mod army_genome;
pub mod compile;
pub mod meta_v2;
pub mod policy;
pub mod tactical;
pub mod universal_policy;
pub use clash_engine::*;
#[cfg(test)]
mod test_support;
