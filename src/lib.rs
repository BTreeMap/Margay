#![doc = include_str!("../README.md")]

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub mod kernel;
pub mod model;
mod rapid;
