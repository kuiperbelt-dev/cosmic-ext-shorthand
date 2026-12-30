//! `typing`: the service itself. Apps start it, nobody calls it by hand.

fn main() {
    cosmic_ext_log::start_quietly("cosmic-ext-typing", env!("CARGO_PKG_VERSION"));
    // No memory dump after a crash, and other programs of the user cannot read the memory.
    // SAFETY: only a flag of this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
    // The service has logged why.
    if cosmic_ext_typing::service::serve().is_err() {
        std::process::exit(1);
    }
}
