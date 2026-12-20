// spi3derr: the newest member of the spi3der / Spider-Paint family, in Rust with nothing but the standard library: a 3D
// workshop for 3Draft scenes in the terminal (first written as spid3err--opus from Spider-Paint v26.11.26003).
//
//   spi3derr [scene] [--once] [--cols N --rows N] [--store DIR | --no-store]
//   spi3derr --md file.md [more.md …] [--width N] [--plain] [--no-images]
//   spi3derr --mcp [scene]   (the MCP server on stdio: see mcp.rs)
//   spi3derr --pack FILE.3draft | DIR … [--to DIR]   (v1 / v2 scene files rewritten in the compact v3 form: see pack.rs)
//
// scene: a built-in model (globe, stars), a scene of the model library 3draft-models (bridge, lark-4, UP-Explorer-deployed…,
// fetched with curl and kept), or a .3draft / .scene.json file. Default: globe.
// --once (or a pipe): one frame printed, then out. ? in the program: the help.
use spi3derr::{app, mcp, mdprint, pack, store, term, view};

use std::io::{IsTerminal, Write};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--pack") {
        std::process::exit(pack::run(&args));
    }
    if args.iter().any(|a| a == "--md" || a == "-md") {
        std::process::exit(mdprint::run(&args));
    }
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{}", USAGE);
        return;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("spi3derr {} (from spider-paint v26.11.26003)", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--mcp") {
        let scene = args.iter().find(|a| !a.starts_with("--")).cloned();
        std::process::exit(mcp::serve(scene));
    }
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let mut skip = vec![];
    for n in ["--cols", "--rows", "--store"] {
        if let Some(i) = args.iter().position(|a| a == n) {
            skip.push(i + 1);
        }
    }
    let scene_arg = args.iter().enumerate().find(|(i, a)| !a.starts_with("--") && !skip.contains(i)).map(|(_, a)| a.clone()).unwrap_or_else(|| "globe".into());
    let scene = match {
        let a = scene_arg.clone();
        spi3derr::progress::blocking(format!("loading {scene_arg}"), move || app::load_scene(&a))
    } {
        Ok(s) => s,
        Err(e) => {
            eprintln!("spi3derr: {e}");
            std::process::exit(1);
        }
    };
    let dir = if flag("--no-store") { None } else { opt("--store").map(std::path::PathBuf::from).or_else(store::default_dir) };
    let st = store::Store::open(dir);
    let mut a = app::App::new(scene, st);
    let tty = std::io::stdout().is_terminal() && std::io::stdin().is_terminal();
    if flag("--once") || !tty {
        let (c, r) = if tty { term::size() } else { (100, 32) };
        let cols = opt("--cols").and_then(|v| v.parse().ok()).unwrap_or(c).max(10);
        let rows = opt("--rows").and_then(|v| v.parse().ok()).unwrap_or(r.saturating_sub(1)).max(4);
        a.zen = true;
        a.line = app::Line::Idle;
        // the picture only: no status line, no box (zen draws rows - 1 picture rows and the box: drop the box)
        let g = a.draw(cols, rows + 1);
        let mut out = std::io::stdout().lock();
        for l in view::lines_of(&g).iter().take(rows) {
            let _ = writeln!(out, "{l}");
        }
        return;
    }
    run(a);
}

const USAGE: &str = "spi3derr: spider-paint in a terminal (Rust, no dependencies)

  spi3derr [scene] [--store DIR | --no-store]     the program (? inside: the help)
  spi3derr [scene] --once [--cols N --rows N]     one frame printed
  spi3derr --md file.md [more…] [--width N] [--plain] [--no-images]   markdown in colour
  spi3derr --pack FILE.3draft | DIR … [--to DIR]   v1 / v2 scene files rewritten in the compact v3 form (in place, or into DIR)
  spi3derr --mcp [scene]                         the MCP server on stdio, for an AI (Copilot, Claude, Codex…): it steers
                                                 the running spi3derr (127.0.0.1:7373, SPI3DERR_MCP_PORT), or a scene of its own

scenes: globe stars (built in),
a scene of the model library 3draft-models (lark-4, UP-Explorer-deployed…; fetched with curl, then kept), or a file";

fn run(mut a: app::App) {
    a.mcp_port = mcp::port();
    a.mcp = mcp::listen(a.mcp_port);
    let raw = term::Raw::enter();
    let rx = term::events();
    let mut prev: Option<term::Grid> = None;
    let mut last = Instant::now();
    let mut frames: Vec<Instant> = vec![];
    let mut last_draw = Instant::now();
    let mut out = std::io::stdout();
    // a panic gives the terminal back before it prints
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let _ = write!(std::io::stdout(), "\x1b[0m\x1b[?2004l{}\x1b[?25h\x1b[?1049l", term::MOUSE_OFF);
        let _ = std::process::Command::new("stty").arg("sane").stdin(std::process::Stdio::inherit()).status();
        hook(p);
    }));
    loop {
        let moving = a.in_motion() || a.store_open || a.busy() || matches!(a.line, app::Line::Note { .. });
        // ~60 frames a second while something moves: the time the last frame took is taken off the wait
        let wait = if moving { Duration::from_millis(16).saturating_sub(last_draw.elapsed()).max(Duration::from_millis(1)) } else { Duration::from_millis(120) };
        match rx.recv_timeout(wait) {
            Ok(e) => {
                a.event(e);
                // the mouse sends a report for every cell it crosses: take all that came, draw once
                while let Ok(e) = rx.try_recv() {
                    a.event(e);
                    if a.quit {
                        break;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if a.quit {
            break;
        }
        a.poll();
        let now = Instant::now();
        let dt = (now - last).as_secs_f64().min(0.1);
        last = now;
        if a.tick(dt) {
            a.dirty = true;
            if a.tool.is_some() {
                a.apply_tool();
            }
        }
        if let app::Line::Note { until, .. } = a.line {
            if until <= now {
                a.line = app::Line::Idle;
                a.dirty = true;
            }
        }
        let fast = a.in_motion();
        if a.fast && !fast {
            a.dirty = true; // (stopped: once more, sharp)
        }
        a.fast = fast;
        if !(a.dirty || a.store_open) {
            continue;
        }
        a.dirty = false;
        last_draw = Instant::now();
        let (cols, rows) = term::size();
        let g = a.draw(cols, rows);
        frames.push(Instant::now());
        frames.retain(|t| t.elapsed() < Duration::from_secs(1));
        a.fps = frames.len() as f64;
        let mut s = String::from("\x1b[?2026h");
        if prev.as_ref().is_some_and(|p| p.w != g.w || p.h != g.h) {
            s.push_str("\x1b[2J");
        }
        s.push_str(&term::diff(prev.as_ref(), &g));
        if let app::Line::Prompt { text, .. } = &a.line {
            let n = text.chars().count().min(cols.saturating_sub(4));
            s.push_str(&format!("\x1b[{};{}H", rows, 3 + n));
        }
        s.push_str("\x1b[?2026l");
        let _ = out.write_all(s.as_bytes());
        let _ = out.flush();
        prev = Some(g);
    }
    drop(raw);
}
