//! Every key press of the user may pass through this process, so it must not hang. If a round of work takes too long, the
//! kernel ends the process, and the desktop gives the keyboard back.

use std::time::Duration;

/// Far above any round measured on a computer under heavy load.
const HANG: Duration = Duration::from_millis(1000);

/// A round of work begins, or a long one goes on.
pub fn working() {
    alarm(HANG);
}

/// Waiting is not hanging, also when the desktop itself stands still.
pub fn waiting() {
    alarm(Duration::ZERO);
}

/// Has the kernel end the process after `after`, whatever it is doing then. Zero: no more.
fn alarm(after: Duration) {
    let zero = libc::timeval { tv_sec: 0, tv_usec: 0 };
    let timer = libc::itimerval {
        it_interval: zero,
        it_value: libc::timeval {
            tv_sec: after.as_secs() as _,
            tv_usec: after.subsec_micros() as _,
        },
    };
    // SAFETY: the value is initialized, and the old one is not asked for.
    unsafe {
        libc::setitimer(libc::ITIMER_REAL, &timer, std::ptr::null_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs itself again as a process that hangs.
    #[test]
    fn a_process_that_hangs_is_ended_by_the_kernel() {
        use std::os::unix::process::ExitStatusExt;
        const HANGS: &str = "TYPING_TEST_HANGS";
        if std::env::var_os(HANGS).is_some() {
            alarm(Duration::from_millis(100));
            std::thread::sleep(Duration::from_secs(20));
            return;
        }
        let name = "guard::tests::a_process_that_hangs_is_ended_by_the_kernel";
        let run = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(HANGS, "1")
            .output()
            .unwrap();
        assert_eq!(run.status.signal(), Some(libc::SIGALRM));
    }
}
