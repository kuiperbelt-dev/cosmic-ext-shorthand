//! `typing`: the service itself. Apps start it, nobody calls it by hand.

fn main() {
    // No memory dump after a crash, and other programs of the user cannot read the memory.
    // SAFETY: only a flag of this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
    if let Err(e) = cosmic_ext_typing::service::serve() {
        eprintln!("typing: {e}");
        std::process::exit(1);
    }
}
