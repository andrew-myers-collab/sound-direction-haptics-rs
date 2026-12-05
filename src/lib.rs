//! sounddir: direction of a sound from two microphones (TDOA, GCC-PHAT).
//! Rust port of the Python project `sound-direction-haptics`.

pub mod cli;
pub mod config;
pub mod direction;
pub mod dsp;
pub mod events;
pub mod gcc;
pub mod haptics;
pub mod json;
pub mod rng;
pub mod synth;
pub mod util;
pub mod wav;
