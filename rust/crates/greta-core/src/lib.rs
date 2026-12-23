//! Headless core of Greta: FML in; audio, feedback, body (BAP) and face (FAP) frames out.
//!
//! What is ported follows the Java class and method that a comment names, bugs included unless it says otherwise.
//! How to run it, and what the stages 1 to 4 of its scripts are: `rust/README.md`.

pub mod body;
pub mod callbacks;
pub mod character;
pub mod draw;
pub mod expressivity;
pub mod face;
pub mod fml;
pub mod gesture;
pub mod lexicon;
pub mod math;
pub mod mode;
pub mod options;
mod phones;
pub mod planner;
pub mod prepare;
pub mod realizer;
mod select;
pub mod service;
pub mod signals;
pub mod speech;
pub mod spine;
pub mod time;
pub mod voice;
pub mod ways;
mod xml;
