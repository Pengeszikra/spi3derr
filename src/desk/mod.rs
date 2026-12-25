// The desktop window (spi3derr --desk; it was the program spi3desker): the same App as in the terminal (the keys, the
// commands, the help, the store, the stories, the car, the MCP), the picture drawn on the GPU (OpenGL 3.3 core) and the
// text (status line, Enter box, help, lists) with a glyph atlas over it. Nothing but the standard library: the window is
// Cocoa (macOS) or Xlib + GLX (Linux), opened with dlopen. The Cargo feature `desk` (on by default) builds it in.
//
//   spi3derr --desk [scene] [--size WxH] [--do "/cmd; /cmd"] [--shot file.png [--frames N]]
//
// --shot: draw N frames (default 3), save the last as a PNG, quit (a check that the GPU path works).
mod font;
mod gl;
mod gpu;
#[allow(dead_code)]
mod platform;
mod sky;

use crate::app::{self, App};
use crate::args::Args;
use crate::term::{self, Key};
use platform::Ev;
use std::time::{Duration, Instant};

/// `spi3derr --desk …`: the window, until it closes.
pub fn start(mut a: App, args: &Args) -> Result<(), String> {
    let (w, h) = match args.opt("--size") {
        None => (1280, 800),
        Some(s) => s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).ok_or_else(|| format!("--size {s}: WIDTHxHEIGHT, as 1280x800"))?,
    };
    a.gpu = true;
    a.sp_lens = true;
    a.hud.on = !args.flag("--no-hud"); // the window starts with the HUD (/hud off, --no-hud: without)
    let shot = args.opt("--shot");
    let start = Start { cam: args.opt("--cam"), run: args.opt("--do") };
    run(&mut a, w, h, shot.as_deref(), args.opt("--frames").and_then(|n| n.parse().ok()).unwrap_or(3), start)
}

/// The text's cell height in points: SPI3DERR_FONT (or spi3desker's SPI3DESKER_FONT), 18.
fn font_points() -> f64 {
    ["SPI3DERR_FONT", "SPI3DESKER_FONT"].iter().find_map(|n| std::env::var(n).ok()?.parse().ok()).unwrap_or(18.0)
}

/// What the command line asks for once the window is there: --cam, --do.
struct Start {
    cam: Option<String>,
    run: Option<String>,
}

fn run(a: &mut App, w: usize, h: usize, shot: Option<&str>, frames: usize, start: Start) -> Result<(), String> {
    let mut win = platform::open("spi3derr", w, h)?;
    let gl = gl::Gl::load(&mut |n| win.proc_address(n))?;
    let mut r = gpu::Renderer::new(gl)?;
    {
        // the start view framed for this window (Spider Paint's lens), then what the command line asked for
        let font_pt = font_points();
        let (sc, size) = (win.scale(), win.size());
        let cell = ((font_pt * sc / 2.0).round().max(4.0), (font_pt * sc).round().max(8.0));
        a.size = (((size.0 as f64) / cell.0).floor().max(10.0) as usize, ((size.1 as f64) / cell.1).floor().max(4.0) as usize);
        a.fit();
        a.spots_loaded();
        // --cam ex,ey,ez,tx,ty,tz[,fov°]: the eye, looking at a point (to line the picture up with another viewer's); the lens
        // as Spider Paint counts it (across the longer side)
        if let Some(c) = &start.cam {
            let v: Vec<f64> = c.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() >= 6 {
                a.cam.eye = [v[0], v[1], v[2]];
                a.cam.look_at([v[3], v[4], v[5]]);
                if let Some(f) = v.get(6) {
                    a.cam.fov = f.to_radians();
                }
            }
        }
        // --do "/fog 2k; /bg dusk": commands as if typed after Enter
        for c in start.run.as_deref().unwrap_or("").split(';').map(str::trim).filter(|c| !c.is_empty()) {
            // a - first counts as / here too (Hungarian keyboards)
            a.command(&c.strip_prefix('-').map_or_else(|| c.to_string(), |r| format!("/{r}")));
        }
    }
    if shot.is_none() {
        a.mcp_port = crate::mcp::port();
        a.mcp = crate::mcp::listen(a.mcp_port);
    }
    let font_pt = font_points();
    let mut last = Instant::now();
    let mut px = (0.0, 0.0);
    let mut buttons = [false; 3];
    // the car's keys while they are held (a window knows when they are let go): pressed again every frame
    let mut held: Vec<Key> = vec![];
    let mut drawn = 0;
    let mut prev_size = (0, 0);
    let mut title = String::new();
    let mut frames_at: Vec<Instant> = vec![];
    let mut last_cam = (a.cam.eye, a.cam.yaw, a.cam.pitch, a.cam.fov, a.cam.roll);
    let mut cam_moved = Instant::now() - Duration::from_secs(1);
    loop {
        let scale = win.scale();
        let cell = ((font_pt * scale / 2.0).round().max(4.0), (font_pt * scale).round().max(8.0));
        let size = win.size();
        let (cols, rows) = (((size.0 as f64) / cell.0).floor().max(10.0) as usize, ((size.1 as f64) / cell.1).floor().max(4.0) as usize);
        for e in win.poll() {
            a.dirty = true;
            match e {
                Ev::Close => return Ok(()),
                Ev::Key { key, down } => {
                    let car_key = matches!(key, Key::Up | Key::Down | Key::Left | Key::Right | Key::Char('w' | 'a' | 's' | 'd' | 'W' | 'A' | 'S' | 'D' | ' '));
                    if a.car.is_some() && car_key && matches!(a.line, app::Line::Idle | app::Line::Note { .. }) {
                        if down {
                            if !held.contains(&key) {
                                held.push(key);
                                a.key(key);
                            }
                        } else {
                            held.retain(|k| *k != key);
                            a.key_up(key);
                        }
                    } else if down {
                        a.key(key);
                    }
                }
                Ev::Move { x, y } => {
                    // every pixel counts (the cursor and a drag follow the pointer, not the cells)
                    if (x, y) == px {
                        continue;
                    }
                    px = (x, y);
                    let c = ((x / cell.0).max(0.0) as usize, (y / cell.1).max(0.0) as usize);
                    a.fine = Some(((x / cell.0).max(0.0), (y / cell.1).max(0.0)));
                    let b = buttons.iter().position(|b| *b).map(|b| b as u32).unwrap_or(3) + 32 + mods_bits(win.mods());
                    a.event(term::Ev::Mouse { b, x: c.0 + 1, y: c.1 + 1, release: false });
                }
                Ev::Button { b, down } => {
                    buttons[b as usize] = down;
                    let c = ((px.0 / cell.0).max(0.0) as usize, (px.1 / cell.1).max(0.0) as usize);
                    a.event(term::Ev::Mouse { b: b + mods_bits(win.mods()), x: c.0 + 1, y: c.1 + 1, release: !down });
                }
                Ev::Wheel(dy) => {
                    let c = ((px.0 / cell.0).max(0.0) as usize, (px.1 / cell.1).max(0.0) as usize);
                    let steps = dy.abs().round().clamp(1.0, 5.0) as usize;
                    for _ in 0..steps {
                        a.event(term::Ev::Mouse { b: if dy > 0.0 { 64 } else { 65 }, x: c.0 + 1, y: c.1 + 1, release: false });
                    }
                }
            }
        }
        if a.quit {
            return Ok(());
        }
        if a.car.is_none() {
            held.clear();
        }
        for k in held.clone() {
            a.key(k);
        }
        a.step(&mut last);
        // the view moving (flight, a drag, the wheel, the arrows): the picture for the pointer waits until it has stood a moment
        let cam_now = (a.cam.eye, a.cam.yaw, a.cam.pitch, a.cam.fov, a.cam.roll);
        if cam_now != last_cam {
            last_cam = cam_now;
            cam_moved = Instant::now();
        }
        let fast = a.in_motion() || cam_moved.elapsed() < Duration::from_millis(160);
        if a.fast && !fast {
            a.dirty = true;
        }
        a.fast = fast;
        if size != prev_size {
            a.dirty = true;
            prev_size = size;
        }
        let t = format!("spi3derr · {}", a.scene.name);
        if t != title {
            win.set_title(&t);
            title = t;
        }
        if !(a.dirty || a.store_open || a.busy() || shot.is_some()) {
            std::thread::sleep(Duration::from_millis(8));
            continue;
        }
        a.dirty = false;
        // the picture for the pointer twice as fine as the cells; the overlays (cursor, ticks) a picture pixel = k × k window
        // pixels, at most ~2 million of them
        a.pick_scale = 2;
        let k = (cell.1 / 2.0 / a.pick_scale as f64).round().max(1.0) as usize;
        let pic = (cols * rows * 2 * a.pick_scale * a.pick_scale).max(1) as f64;
        a.over_k = k.min((2.0e6 / pic).sqrt().floor().max(1.0) as usize);
        let g = a.draw(cols, rows);
        r.dpr = scale;
        r.draw(a, &g, size, cell);
        drawn += 1;
        frames_at.push(Instant::now());
        frames_at.retain(|t| t.elapsed() < Duration::from_secs(1));
        a.fps = frames_at.len() as f64;
        if let Some(file) = shot {
            if drawn >= frames {
                let img = r.read(size);
                let png = crate::mcp::png(size.0, size.1, &img);
                std::fs::write(file, png).map_err(|e| format!("{file}: {e}"))?;
                println!("{file}: {}×{} · {}", size.0, size.1, r.info);
                return Ok(());
            }
        }
        win.swap();
    }
}

fn mods_bits(m: platform::Mods) -> u32 {
    (m.shift as u32) * 4 + (m.alt as u32) * 8 + (m.ctrl as u32) * 16
}
