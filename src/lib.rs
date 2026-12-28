//! skyward — grades, assignments, schedule and attendance from Skyward.
//!
//! Point it at your district's Skyward Student/Family Access URL and it logs
//! in fresh every run (Skyward sessions die in minutes, so no cookie cache).

pub mod cli;
pub mod client;
pub mod parse;
pub mod render;
