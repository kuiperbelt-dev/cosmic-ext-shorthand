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
pub const COPY: u32 = 5;

pub(crate) fn log(text: impl std::fmt::Display) {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let day = s.as_secs() % 86_400;
    eprintln!(
        "{:02}:{:02}:{:02}.{:03}Z typing: {text}",
        day / 3600,
        day / 60 % 60,
        day % 60,
        s.subsec_millis()
    );
}
