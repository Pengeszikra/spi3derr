// How far a long job is (a scene of the model library, /area): what it does now, and how many bytes of how many came.
// The job's thread is handed its State once (attach); the code deep in it (library, area) says its steps and its bytes
// without passing anything round. On a thread with no State (the tests, `spi3derr --mcp`, the start) nothing is kept.
use std::cell::RefCell;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct State {
    /// what the job is (loading lark-4, /area Pomáz 2km)
    pub what: String,
    /// the step it is at (OpenStreetMap: the roads and the buildings)
    pub step: String,
    pub done: u64,
    /// 0: not known
    pub total: u64,
    pub since: Instant,
}

pub type Shared = Arc<Mutex<State>>;

pub fn new(what: impl Into<String>) -> Shared {
    Arc::new(Mutex::new(State {
        what: what.into(),
        step: String::new(),
        done: 0,
        total: 0,
        since: Instant::now(),
    }))
}

thread_local! {
    static CUR: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

/// This thread's job reports to `p` from now on.
pub fn attach(p: Shared) {
    CUR.with(|c| *c.borrow_mut() = Some(p));
}

/// This thread's job, to hand to a helper thread (attach it there).
pub fn current() -> Option<Shared> {
    CUR.with(|c| c.borrow().clone())
}

fn with(f: impl FnOnce(&mut State)) {
    CUR.with(|c| {
        if let Some(p) = &*c.borrow() {
            if let Ok(mut s) = p.lock() {
                f(&mut s);
            }
        }
    });
}

/// A new step: its bytes start from nothing.
pub fn step(t: impl Into<String>) {
    let t = t.into();
    with(|s| {
        s.step = t;
        s.done = 0;
        s.total = 0;
    });
}

/// How many bytes the step will bring (when it is known beforehand).
pub fn expect(total: u64) {
    with(|s| s.total = total);
}

/// `curl` with its output read as it comes (the bytes counted into the step, on top of what the step brought before). (ok, output, the error text)
pub fn curl(args: &[&str]) -> std::io::Result<(bool, Vec<u8>, String)> {
    let mut child = std::process::Command::new("curl")
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    // (several downloads in one step add up)
    let mut base = 0;
    with(|s| base = s.done);
    let mut out = vec![];
    if let Some(mut so) = child.stdout.take() {
        let mut buf = [0u8; 16384];
        loop {
            match so.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    out.extend_from_slice(&buf[..n]);
                    let got = base + out.len() as u64;
                    with(|s| s.done = got);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
    let mut err = String::new();
    if let Some(mut se) = child.stderr.take() {
        let _ = se.read_to_string(&mut err);
    }
    let ok = child.wait()?.success();
    Ok((ok, out, err.trim().to_string()))
}

/// A job done before there is a screen (the scene of the command line): on its own thread, its line on stderr meanwhile
/// (after the first half second, and only on a terminal), wiped when it is done.
pub fn blocking<T: Send + 'static>(
    what: impl Into<String>,
    f: impl FnOnce() -> T + Send + 'static,
) -> T {
    use std::io::{IsTerminal, Write};
    let p = new(what);
    let q = p.clone();
    let h = std::thread::spawn(move || {
        attach(q);
        f()
    });
    let tty = std::io::stderr().is_terminal();
    let mut shown = false;
    while !h.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let st = p.lock().map(|s| s.clone());
        if let (true, Ok(st)) = (tty, st) {
            if st.since.elapsed().as_millis() > 500 {
                let w = std::env::var("COLUMNS")
                    .ok()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(100usize);
                eprint!("\r\x1b[2K{}", line(&st, w.saturating_sub(1)));
                let _ = std::io::stderr().flush();
                shown = true;
            }
        }
    }
    if shown {
        eprint!("\r\x1b[2K");
    }
    h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
}

fn bytes(n: u64) -> String {
    match n {
        0..=999 => format!("{n} B"),
        1000..=999_999 => format!("{:.0} kB", n as f64 / 1e3),
        _ => format!("{:.1} MB", n as f64 / 1e6),
    }
}

/// One line: a turning mark, what, the step, a bar when the size is known (else the bytes so far), the seconds.
pub fn line(s: &State, width: usize) -> String {
    let t = s.since.elapsed().as_secs_f64();
    let spin = ['◐', '◓', '◑', '◒'][(t * 6.0) as usize % 4];
    let mut l = format!("{spin} {}", s.what);
    if !s.step.is_empty() {
        l += &format!(" · {}", s.step);
    }
    if s.total > 0 {
        let f = (s.done as f64 / s.total as f64).clamp(0.0, 1.0);
        l += &format!(
            " {} {:.0} % · {} / {}",
            bar(f, 16),
            f * 100.0,
            bytes(s.done.min(s.total)),
            bytes(s.total)
        );
    } else if s.done > 0 {
        l += &format!(" · {}", bytes(s.done));
    }
    l += &format!(" · {t:.0} s");
    let n = l.chars().count();
    if n > width {
        l.chars()
            .take(width.saturating_sub(1))
            .chain(['…'])
            .collect()
    } else {
        l
    }
}

/// A bar `w` cells long, in eighths.
pub fn bar(f: f64, w: usize) -> String {
    let eighths = (f.clamp(0.0, 1.0) * (w * 8) as f64).round() as usize;
    let part = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    (0..w)
        .map(|i| {
            let e = eighths.saturating_sub(i * 8).min(8);
            if e == 8 {
                '█'
            } else {
                part[e]
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_says_its_steps_and_bytes_and_the_line_shows_them() {
        assert_eq!(bar(0.0, 4), "    ");
        assert_eq!(bar(1.0, 4), "████");
        assert_eq!(bar(0.5, 4), "██  ");
        assert_eq!(bar(0.5 + 1.0 / 32.0, 4), "██▏ ");
        let p = new("loading lark-4");
        let q = p.clone();
        std::thread::spawn(move || {
            attach(q);
            step("3draft-models");
            expect(2_000_000);
            with(|s| s.done = 500_000);
        })
        .join()
        .unwrap();
        let l = line(&p.lock().unwrap(), 200);
        assert!(
            l.contains("loading lark-4 · 3draft-models")
                && l.contains("25 %")
                && l.contains("500 kB / 2.0 MB"),
            "{l}"
        );
        // curl's bytes count as they come (here a local file)
        let p2 = new("x");
        let q2 = p2.clone();
        let n = std::thread::spawn(move || {
            attach(q2);
            step("file");
            curl(&["-fsS", "file:///proc/self/exe"]).map(|r| r.1.len()).unwrap_or(0)
        })
        .join()
        .unwrap();
        assert_eq!(p2.lock().unwrap().done, n as u64);
        // on a thread with no job: nothing kept, nothing breaks
        step("nobody");
        assert!(line(&p.lock().unwrap(), 20).chars().count() <= 20);
    }
}
