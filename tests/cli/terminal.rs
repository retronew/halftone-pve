//! Run the real input loop in a private Linux PTY, without opening a framebuffer.
use super::{EXE, Scratch, pack};
use std::{
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    os::fd::FromRawFd,
    os::unix::process::CommandExt,
    process::{Child, Command},
    ptr,
    thread::sleep,
    time::{Duration, Instant},
};

struct Session {
    master: File,
    child: Child,
}

impl Session {
    fn start(dir: &Scratch) -> Self {
        let size = libc::winsize {
            ws_row: 42,
            ws_col: 152,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let (mut master, mut slave) = (-1, -1);
        // SAFETY: openpty initializes two distinct owned descriptors on success.
        // Only the master is nonblocking, so the child still has a normal TTY.
        let (master, slave) = unsafe {
            assert_eq!(
                libc::openpty(&mut master, &mut slave, ptr::null_mut(), ptr::null(), &size),
                0
            );
            let pair = (File::from_raw_fd(master), File::from_raw_fd(slave));
            for fd in [master, slave] {
                assert_eq!(libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC), 0);
            }
            assert_eq!(libc::fcntl(master, libc::F_SETFL, libc::O_NONBLOCK), 0);
            pair
        };
        let mut command = Command::new(dir.0.join("halftone"));
        // Crossterm prefers /dev/tty for size queries. Detach from the test runner's
        // controlling terminal so that the PTY determines the layout even on a small VT.
        // SAFETY: the child only calls the async-signal-safe setsid before exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command
            .args(["--demo", "--interval", "60", "--color", "plain", "--config"])
            .arg(dir.0.join("settings.json"))
            .env("TERM", "xterm")
            .stdin(slave.try_clone().unwrap())
            .stdout(slave)
            .spawn()
            .unwrap();
        Self { master, child }
    }

    fn expect(&mut self, key: &[u8], labels: &[&str]) {
        self.master.write_all(key).unwrap();
        let start = Instant::now();
        let mut frame = Vec::new();
        let mut full_redraw = key.is_empty();
        let mut buf = [0; 16384];
        while start.elapsed() < Duration::from_secs(5) {
            match self.master.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    frame.extend_from_slice(&buf[..n]);
                    // Wait for the renderer's final attribute reset. Sending a resize
                    // before the key has been read can race the input readiness event.
                    if !frame.ends_with(b"\x1b[0m") {
                        continue;
                    }
                    if !full_redraw {
                        frame.clear();
                        full_redraw = true;
                        // SAFETY: the child is still owned and unreaped. One resize
                        // requests a whole screen instead of the usual cell diff.
                        assert_eq!(
                            unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGWINCH) },
                            0
                        );
                        continue;
                    }
                    let screen = String::from_utf8_lossy(&frame);
                    // Plain output can still switch bold on and off around key names.
                    let last = screen
                        .rsplit("\x1b[2J")
                        .next()
                        .unwrap()
                        .replace("\x1b[1m", "")
                        .replace("\x1b[22m", "");
                    if labels.iter().all(|s| last.contains(s)) {
                        return;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("read error waiting for {labels:?}: {e}"),
            }
        }
        let tail = &frame[frame.len().saturating_sub(240)..];
        panic!(
            "missing {labels:?} after {key:?}, tail {:?}",
            String::from_utf8_lossy(tail)
        );
    }

    fn quit(mut self) {
        self.master.write_all(b"q").unwrap();
        let start = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                return;
            }
            // Drain any final redraw so it cannot block terminal cleanup.
            let _ = self.master.read(&mut [0; 16384]);
            assert!(start.elapsed() < Duration::from_secs(5), "exit timed out");
            sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn arrows_keep_clip_and_panel_independent_and_restore_manual_view() {
    let dir = Scratch::new();
    // Auto-discovery looks beside the executable. Never touch a user's installed pack.
    fs::copy(EXE, dir.0.join("halftone")).unwrap();
    let mut app = Session::start(&dir);
    app.expect(b"", &["1-4 overview"]);
    app.expect(b"e", &["Need one valid .loops"]);
    pack(&dir.0.join("sample.loops"));
    app.expect(b"4", &["1-4 inventory", "GUESTS", "STORAGE"]);
    app.expect(b"\x1b[C", &["1-4 overview"]);
    app.expect(b"\x1b[D", &["1-4 inventory"]);
    app.expect(b"e", &["LOOP  01 / 02", "1-4 overview"]);
    app.expect(b"\x1b[A", &["1-4 inventory", "LOOP  01 / 02", "DEMO"]);
    app.expect(b"\x1b[B", &["1-4 overview", "LOOP  01 / 02", "DEMO"]);
    app.expect(b" ", &["PAUSED", "LOOP  01 / 02"]);
    app.expect(b"\x1b[A", &["1-4 inventory", "LOOP  01 / 02"]);
    app.expect(b"\x1b[B", &["1-4 overview", "LOOP  01 / 02"]);
    app.expect(b"\x1b[B", &["1-4 compute", "LOOP  01 / 02"]);
    app.expect(b"\x1b[C", &["1-4 compute", "LOOP  02 / 02"]);
    app.expect(b"\x1b[D", &["1-4 compute", "LOOP  01 / 02"]);
    app.expect(b"r", &["r hold 00:30 > flow"]);
    app.expect(
        b"\x1b[B",
        &["1-4 flow", "r hold 00:30 > inventory", "LOOP  01 / 02"],
    );
    app.expect(
        b"\x1b[B",
        &["1-4 inventory", "r hold 00:30 > overview", "LOOP  01 / 02"],
    );
    app.expect(b"2", &["1-4 compute", "r hold 00:30 > flow"]);
    app.expect(b"e", &["1-4 inventory", "PAUSED"]);
    app.quit();

    let mut reopened = Session::start(&dir);
    reopened.expect(b"", &["1-4 inventory", "GUESTS", "DEMO", "r auto"]);
    pack(&dir.0.join("second.loops"));
    reopened.expect(b"e", &["Need one valid .loops"]);
    reopened.quit();
}
