//! One small service that puts text into other programs, shared by the apps that need it. COSMIC lets only one program
//! be the input method. This one is, and the apps ask it over a socket. An app hears that one of
//! its abbreviations was typed, and nothing else of what the user types.

pub mod client;
mod ends;
pub mod engine;
mod focus;
mod grab;
mod guard;
pub mod proto;
pub mod service;
mod target;
mod type_out;
mod wl;

/// This copy of the service. A higher number takes over from a lower one: raise it with every change to the program.
pub const COPY: u32 = 9;
