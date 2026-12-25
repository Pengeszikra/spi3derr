// MCP: an AI (Copilot, Claude, Codex, Gemini CLI…) builds and steers spi3derr's scene.
//
//   spi3derr --mcp [scene]     the MCP server on stdio (JSON-RPC, a message a line), for the AI's MCP settings
//
// The terminal program listens on 127.0.0.1:7373 (SPI3DERR_MCP_PORT; /mcp tells its state). `spi3derr --mcp` passes every tool
// call to it, so what the AI does appears in the open terminal at once (live). When no spi3derr is running it works alone, on a
// scene of its own in memory (headless): the AI can still build, look (render: a PNG) and save, and the file opens with /l.
// The terminal itself cannot be the MCP server: its stdin / stdout are the keyboard and the picture.
use crate::app::{load_scene, App, Line};
use crate::json::{self, Json};
use crate::math::*;
use crate::mesh::{EdgeEl, Face, Mesh, PointEl};
use crate::render::{self, Camera, Image};
use crate::scene::{rgb_hex, Object};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 7373;

pub fn port() -> u16 {
    std::env::var("SPI3DERR_MCP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT)
}

/// A tool call from the bridge and where its answer goes.
pub type Call = (String, Sender<String>);

/// The terminal program's side: listen on 127.0.0.1:port; each line that comes is a call `{"name", "arguments"}`, answered with
/// a line `{"content": […], "isError": bool}`. None when the port is taken (another spi3derr has it).
pub fn listen(port: u16) -> Option<Receiver<Call>> {
    let l = TcpListener::bind(("127.0.0.1", port)).ok()?;
    let (tx, rx) = channel::<Call>();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let Ok(r) = s.try_clone() else { return };
                let mut w = s;
                for line in BufReader::new(r).lines() {
                    let Ok(line) = line else { break };
                    if line.trim().is_empty() {
                        continue;
                    }
                    let (back, answer) = channel();
                    if tx.send((line, back)).is_err() {
                        return;
                    }
                    let a = answer.recv_timeout(Duration::from_secs(60)).unwrap_or_else(|_| error_result("spi3derr did not answer"));
                    if writeln!(w, "{a}").is_err() {
                        break;
                    }
                }
            });
        }
    });
    Some(rx)
}

fn error_result(msg: &str) -> String {
    json::stringify(&Json::obj_from(vec![("content", Json::Arr(vec![text(msg)])), ("isError", Json::Bool(true))]), false)
}

fn text(s: &str) -> Json {
    Json::obj_from(vec![("type", Json::str_of("text")), ("text", Json::str_of(s))])
}

fn image(png: &[u8]) -> Json {
    Json::obj_from(vec![("type", Json::str_of("image")), ("data", Json::Str(base64(png))), ("mimeType", Json::str_of("image/png"))])
}

/// Run one call line (in the terminal program, from poll; or headless) and give the answer line.
pub fn answer(a: &mut App, line: &str, live: bool) -> String {
    let Ok(req) = json::parse(line) else { return error_result("not JSON") };
    let name = req.get("name").str().unwrap_or("").to_string();
    let args = req.get("arguments");
    // (the person may be typing in the Enter box: a note must not take it away)
    let before = std::mem::replace(&mut a.line, Line::Idle);
    let r = call(a, &name, args);
    a.derive();
    let note = match &a.line {
        Line::Note { text, .. } => Some(text.clone()),
        _ => None,
    };
    if matches!(before, Line::Prompt { .. }) {
        a.line = before;
    } else if live && note.is_none() && r.is_ok() {
        a.note(format!("🕷 MCP: {name}"));
    }
    a.dirty = true;
    let (content, err) = match r {
        Ok(mut c) => {
            if let Some(n) = note.filter(|_| name != "state") {
                c.insert(0, text(&n));
            }
            (c, false)
        }
        Err(e) => (vec![text(&e)], true),
    };
    json::stringify(&Json::obj_from(vec![("content", Json::Arr(content)), ("isError", Json::Bool(err))]), false)
}

fn v3(j: &Json) -> Option<V3> {
    let a = j.arr();
    (a.len() == 3).then(|| [a[0].f(0.0), a[1].f(0.0), a[2].f(0.0)]).filter(|v| v.iter().all(|c| c.is_finite()))
}

fn color_arg(j: &Json) -> Result<Option<String>, String> {
    match j.str() {
        None => Ok(None),
        Some(s) => match crate::app::parse_bg(s) {
            Some(Some(c)) => Ok(Some(rgb_hex(c))),
            _ => Err(format!("not a colour: {s} (#rrggbb or #abc)")),
        },
    }
}

fn find(a: &App, name: &str) -> Result<usize, String> {
    let o = &a.scene.objects;
    o.iter().position(|x| x.name == name).or_else(|| o.iter().position(|x| x.name.eq_ignore_ascii_case(name))).ok_or_else(|| format!("no object called {name:?} (state lists them)"))
}

/// The objects a name stands for: the object of that name, or every member of the group of that name (a group is handled
/// exactly as one object).
fn find_all(a: &App, name: &str) -> Result<Vec<usize>, String> {
    if let Ok(i) = find(a, name) {
        return Ok(vec![i]);
    }
    let g = a.group_members(name);
    if g.is_empty() { Err(format!("no object or group called {name:?} (state lists them)")) } else { Ok(g) }
}

/// A material by its name: what the call says of it changes, a new one is made.
fn material(a: &mut App, args: &Json) -> Result<Vec<Json>, String> {
    let name = args.get("name").str().map(str::trim).filter(|n| !n.is_empty() && *n != crate::thick::NONE).ok_or("name: the material's")?;
    let color = color_arg(args.get("color"))?;
    let mut m = a.scene.material(name).cloned().unwrap_or_else(|| crate::scene::Material::new(name, "#c8c8c8", 0.0, 0.7, 1.0, 0.0));
    let num = |k: &str, lo: f64, hi: f64, v: &mut f64| -> Result<(), String> {
        match args.get(k) {
            Json::Null => Ok(()),
            Json::Num(n) if (lo..=hi).contains(n) => {
                *v = *n;
                Ok(())
            }
            _ => Err(format!("{k}: a number {lo} … {hi}")),
        }
    };
    num("metal", 0.0, 1.0, &mut m.metal)?;
    num("rough", 0.0, 1.0, &mut m.rough)?;
    num("alpha", 0.0, 1.0, &mut m.alpha)?;
    num("emit", 0.0, 5.0, &mut m.emit)?;
    num("soft", 0.0, 1.0, &mut m.soft)?;
    num("blend", 0.0, 1.0, &mut m.blend)?;
    num("curve", 0.0, 1.0, &mut m.curve)?;
    num("curve_res", 2.0, 64.0, &mut m.curve_res)?;
    match args.get("thick") {
        Json::Null => {}
        Json::Num(n) if *n >= 0.0 && n.is_finite() => m.thick = *n,
        Json::Str(t) => m.thick = crate::thick::parse_length(t).ok_or("thick: metres, or a length like 2cm (0: none)")?,
        _ => return Err("thick: metres, or a length like 2cm (0: none)".into()),
    }
    m.frame = args.get("frame").bool().unwrap_or(m.frame);
    m.organic = args.get("organic").bool().unwrap_or(m.organic);
    if (m.frame || m.organic) && m.thick <= 0.0 {
        return Err("frame and organic need a thick (metres)".into());
    }
    if let Some(c) = &color {
        m.color = c.clone();
    }
    match args.get("procedural") {
        Json::Null => {}
        Json::Str(k) if k == "none" || k.is_empty() => m.set_proc(None),
        j => {
            let kind = j.str().or(j.get("kind").str()).unwrap_or("");
            if crate::proc::Proc::new(kind).is_none() {
                return Err(format!("procedural: {} (or none)", crate::proc::KINDS.join(", ")));
            }
            let j = if j.str().is_some() { Json::obj_from(vec![("kind", Json::str_of(kind))]) } else { j.clone() };
            m.extra.retain(|(k, _)| k != "procedural");
            m.extra.push(("procedural".into(), j));
            let p = m.proc();
            m.set_proc(p);
        }
    }
    a.push_undo();
    if let Some(c) = &color {
        // (what is made of it carries its colour as a fallback)
        for f in a.scene.objects.iter_mut().flat_map(|o| o.mesh.faces.iter_mut()).filter(|f| f.mat.as_deref() == Some(name)) {
            f.color = Some(c.clone());
        }
    }
    let shape = m.shape_text();
    match a.scene.palette.iter_mut().find(|p| p.name == name) {
        Some(p) => *p = m,
        None => a.scene.palette.push(m),
    }
    Ok(vec![text(&format!("material {name}: {}", if shape.is_empty() { "plain faces".into() } else { shape }))])
}

/// [{v, mat, color, crease}…] as a mesh's edges or points (their materials known, their points there).
fn elements(a: &App, args: &Json, key: &str, n: usize) -> Result<Vec<(Vec<u32>, Option<String>, Option<String>, bool)>, String> {
    let two = key == "edges";
    let bad = || format!("{key}: {}, the indices below {n}", if two { "[{\"v\":[i,j],\"mat\":name}…]" } else { "[{\"v\":i,\"mat\":name}…]" });
    let mut out = vec![];
    for e in args.get(key).arr() {
        let v: Vec<u32> = match e.get("v") {
            Json::Num(i) => vec![*i as u32],
            j => j.arr().iter().filter_map(|i| i.num()).map(|i| i as u32).collect(),
        };
        if v.len() != if two { 2 } else { 1 } || v.iter().any(|&i| i as usize >= n) || (two && v[0] == v[1]) {
            return Err(bad());
        }
        let mat = e.get("mat").str();
        check_mat(a, mat)?;
        let crease = two && e.get("crease").bool().unwrap_or(false);
        if mat.is_none() && !crease {
            return Err(bad());
        }
        out.push((v, mat.map(String::from), color_arg(e.get("color"))?, crease));
    }
    Ok(out)
}

fn paint(mesh: &mut Mesh, mat: Option<&str>, color: Option<&str>) {
    // (the rods and balls too, a sharp line without a material stays that)
    let els = mesh.edges.iter_mut().filter(|e| e.mat.is_some()).map(|e| (&mut e.mat, &mut e.color)).chain(mesh.points.iter_mut().map(|p| (&mut p.mat, &mut p.color)));
    for (m, c) in els.filter(|_| mat.is_some() || color.is_some()) {
        *m = mat.map(String::from);
        *c = color.map(String::from).or_else(|| c.take());
    }
    for f in &mut mesh.faces {
        if mat.is_some() || color.is_some() {
            f.mat = mat.map(String::from);
            f.color = color.map(String::from).or_else(|| f.color.take());
        }
    }
}

fn check_mat(a: &App, mat: Option<&str>) -> Result<(), String> {
    match mat {
        Some(m) if m != crate::thick::NONE && a.scene.material(m).is_none() => Err(format!("no material {m:?}: {}", a.scene.palette.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", "))),
        _ => Ok(()),
    }
}

fn call(a: &mut App, name: &str, args: &Json) -> Result<Vec<Json>, String> {
    let s = |k: &str| args.get(k).str();
    match name {
        "state" => Ok(vec![text(&json::stringify(&state(a), true))]),
        "search_assets" => {
            let q = s("query").ok_or("query: what to find, e.g. \"chair\"")?;
            let limit = args.get("limit").num().map(|x| x as usize).unwrap_or(20).clamp(1, 100);
            let f = crate::import::search(&crate::import::curl_fetch(), q, args.get("maxTriangles").num().map(|x| x as u64), s("source"), limit);
            let out = Json::obj_from(vec![("results", Json::Arr(f.hits.iter().map(|h| h.to_json()).collect())), ("errors", Json::Arr(f.errors.iter().map(|(s, e)| Json::obj_from(vec![("source", Json::str_of(s)), ("error", Json::str_of(e))])).collect()))]);
            Ok(vec![text(&json::stringify(&out, false))])
        }
        "import_asset" => import_asset(a, args),
        "command" => {
            let t = s("text").ok_or("text: a slash command, e.g. /l bridge")?;
            let t = if t.starts_with('/') { t.to_string() } else { format!("/{t}") };
            if matches!(t.split_whitespace().next(), Some("/q" | "/quit" | "/exit")) {
                return Err("the person quits spi3derr, not the AI".into());
            }
            a.command(&t);
            Ok(vec![])
        }
        "add_box" => {
            let size = v3(args.get("size")).ok_or("size: [x, y, z] in metres")?;
            let mat = s("mat");
            check_mat(a, mat)?;
            let color = color_arg(args.get("color"))?;
            let at = match (v3(args.get("center")), v3(args.get("foot"))) {
                (Some(c), _) => c,
                (None, Some(f)) => [f[0], f[1] + size[1] / 2.0, f[2]],
                (None, None) => [0.0, size[1] / 2.0, 0.0],
            };
            let mut m = Mesh::cube(size, at, "", "");
            for f in &mut m.faces {
                f.mat = mat.map(String::from);
                f.color = Some(color.clone().unwrap_or_else(|| "#c8c8c8".into()));
            }
            add(a, s("name").unwrap_or("box"), m)
        }
        "add_mesh" => {
            let positions: Vec<V3> = args.get("positions").arr().iter().map(v3).collect::<Option<_>>().ok_or("positions: [[x, y, z]…]")?;
            let mat = s("mat");
            check_mat(a, mat)?;
            let color = color_arg(args.get("color"))?.unwrap_or_else(|| "#c8c8c8".into());
            let mut faces = vec![];
            for f in args.get("faces").arr() {
                let (v, fc) = if f.arr().is_empty() { (f.get("v"), color_arg(f.get("color"))?) } else { (f, None) };
                let own = f.get("mat").str();
                check_mat(a, own)?;
                let v: Vec<u32> = v.arr().iter().map(|i| i.num().map(|n| n as u32)).collect::<Option<_>>().ok_or("faces: [[i, j, k…]…] or [{v, color}…]")?;
                if v.len() < 3 || v.iter().any(|&i| i as usize >= positions.len()) {
                    return Err(format!("a face needs 3+ indices below {}", positions.len()));
                }
                faces.push(Face { v, mat: own.or(mat).map(String::from), color: Some(fc.unwrap_or_else(|| color.clone())), extra: vec![] });
            }
            let edges: Vec<_> = elements(a, args, "edges", positions.len())?.into_iter().map(|(v, mat, color, crease)| EdgeEl { v: [v[0], v[1]], mat, color, crease, ..Default::default() }).collect();
            let points: Vec<_> = elements(a, args, "points", positions.len())?.into_iter().map(|(v, mat, color, _)| PointEl { v: v[0], mat, color, ..Default::default() }).collect();
            if faces.is_empty() && edges.is_empty() && points.is_empty() {
                return Err("faces: [[i, j, k…]…] (counter-clockwise seen from outside), or edges / points with a thick material".into());
            }
            add(a, s("name").unwrap_or("mesh"), Mesh { positions, faces, edges, points, extra: vec![] })
        }
        "material" => material(a, args),
        "add_text" => {
            let words = s("text").map(str::trim).filter(|t| !t.is_empty()).ok_or("text: the words (\\n: a new line)")?;
            let mat = s("mat");
            check_mat(a, mat)?;
            let color = color_arg(args.get("color"))?.or_else(|| mat.and_then(|m| a.scene.material(m)).map(|m| m.color.clone())).unwrap_or_else(|| "#c8c8c8".into());
            let height = args.get("height").f(1.0);
            if !(height > 0.0 && height.is_finite()) {
                return Err("height: the letters' height in metres".into());
            }
            // facing +z, turned as transform's rotate_y; lying: on the ground, read from +z
            let (sn, cs) = (args.get("rotate_y").f(0.0) * DEG).sin_cos();
            let (right, out) = ([cs, 0.0, sn], [-sn, 0.0, cs]);
            let up = [0.0, 1.0, 0.0];
            let (up, normal) = if args.get("lying").bool().unwrap_or(false) { (mul(out, -1.0), up) } else { (up, out) };
            let f = crate::text::Frame { origin: v3(args.get("at")).unwrap_or([0.0, height / 2.0, 0.0]), right, up, normal, height };
            let mut o = crate::words::text_object(&a.scene, words, &f, mat.unwrap_or(""), &color).ok_or("no letter of that is known: A-Z 0-9 . , : ! ? - _ + / ' ÁÉÍÓÖŐÚÜŰ")?;
            if mat.is_none() {
                o.mesh.faces.iter_mut().for_each(|f| f.mat = None);
            }
            let name = s("name").map(String::from).unwrap_or_else(|| o.name.clone());
            let extra = std::mem::take(&mut o.extra);
            let r = add(a, &name, o.mesh)?;
            a.scene.objects.last_mut().unwrap().extra = extra;
            Ok(r)
        }
        "rename" => {
            let (name, to) = (s("name").ok_or("name")?, s("to").map(str::trim).filter(|t| !t.is_empty()).ok_or("to: the new name")?);
            let got = a.rename(name, to)?;
            Ok(vec![text(&format!("{name} is {got} now"))])
        }
        "bake" => {
            let name = s("name").ok_or("name")?;
            let objs = find_all(a, name)?;
            a.push_undo();
            let n = a.scene.bake(&objs);
            Ok(vec![text(&if n == 0 { format!("{name}: plain faces already") } else { format!("{name}: baked, {} faces", objs.iter().map(|&i| a.scene.objects[i].mesh.faces.len()).sum::<usize>()) })])
        }
        "transform" => {
            let name = s("name").ok_or("name")?;
            let objs = find_all(a, name)?;
            a.push_undo();
            // (a group moves, turns and sizes as one: from the foot and round the centre of all of it)
            let all = |a: &App| a.bounds_of(&objs).unwrap_or_else(crate::mesh::Bounds::empty);
            let foot = all(a).foot();
            if let Some(k) = args.get("scale").num().map(|k| [k; 3]).or_else(|| v3(args.get("scale"))) {
                for &i in &objs {
                    for p in &mut a.scene.objects[i].mesh.positions {
                        *p = [foot[0] + (p[0] - foot[0]) * k[0], foot[1] + (p[1] - foot[1]) * k[1], foot[2] + (p[2] - foot[2]) * k[2]];
                    }
                }
            }
            if let Some(d) = args.get("rotate_y").num() {
                let (sn, cs) = (-d * DEG).sin_cos(); // (positive: counter-clockwise seen from above, as 3Draft)
                let c = all(a).center;
                for &i in &objs {
                    for p in &mut a.scene.objects[i].mesh.positions {
                        let (x, z) = (p[0] - c[0], p[2] - c[2]);
                        *p = [c[0] + x * cs + z * sn, p[1], c[2] - x * sn + z * cs];
                    }
                }
            }
            if let Some(d) = v3(args.get("move")) {
                for &i in &objs {
                    a.scene.objects[i].mesh.translate(d);
                }
            }
            if let Some(t) = v3(args.get("foot_to")) {
                let d = sub(t, all(a).foot());
                for &i in &objs {
                    a.scene.objects[i].mesh.translate(d);
                }
            }
            let b = all(a);
            Ok(vec![text(&format!("{name}: centre {:?}, size {:?}", round3(b.center), round3(b.size())))])
        }
        "recolor" => {
            let name = s("name").ok_or("name")?;
            let objs = find_all(a, name)?;
            let mat = s("mat");
            check_mat(a, mat)?;
            let color = color_arg(args.get("color"))?;
            if mat.is_none() && color.is_none() {
                return Err("color (#rrggbb) or mat".into());
            }
            a.push_undo();
            for &i in &objs {
                paint(&mut a.scene.objects[i].mesh, mat, color.as_deref());
            }
            Ok(vec![text(&format!("{name} recoloured"))])
        }
        "remove" => {
            let name = s("name").ok_or("name")?;
            let mut objs = find_all(a, name)?;
            a.push_undo();
            objs.sort_unstable();
            for &i in objs.iter().rev() {
                a.scene.objects.remove(i);
            }
            a.sel.clear();
            a.target = None;
            a.solo = None;
            a.gg = None;
            a.heal_scope();
            Ok(vec![text(&format!("{name} removed"))])
        }
        "instance" => {
            let src = s("source").ok_or("source: the object or group to copy")?;
            let objs = find_all(a, src)?;
            // (a group is copied as a group: every copy a new group beside it, under a fresh name)
            let unit = if find(a, src).is_ok() { None } else { crate::groups::path_of(a.scene.objects.iter().map(|o| o.group()), src).map(|p| p.join("/")) };
            let copies = args.get("copies").arr();
            if copies.is_empty() {
                return Err("copies: [{ at: [x, y, z], scale, rotate_y, color }…] (at: where its foot goes)".into());
            }
            if copies.len() > 2000 {
                return Err("at most 2000 copies a call".into());
            }
            let mut colors = vec![];
            for c in copies {
                colors.push(color_arg(c.get("color"))?);
            }
            a.push_undo();
            let units = vec![unit; objs.len()];
            let mut made: Vec<String> = vec![];
            for (c, color) in copies.iter().zip(colors) {
                let fresh = a.copy_objs_of(&objs, &units);
                let all = |a: &App| a.bounds_of(&fresh).unwrap_or_else(crate::mesh::Bounds::empty);
                let foot = all(a).foot();
                if let Some(k) = c.get("scale").num().map(|k| [k; 3]).or_else(|| v3(c.get("scale"))) {
                    for &i in &fresh {
                        for p in &mut a.scene.objects[i].mesh.positions {
                            *p = [foot[0] + (p[0] - foot[0]) * k[0], foot[1] + (p[1] - foot[1]) * k[1], foot[2] + (p[2] - foot[2]) * k[2]];
                        }
                    }
                }
                if let Some(d) = c.get("rotate_y").num() {
                    let (sn, cs) = (-d * DEG).sin_cos();
                    let m = all(a).center;
                    for &i in &fresh {
                        for p in &mut a.scene.objects[i].mesh.positions {
                            let (x, z) = (p[0] - m[0], p[2] - m[2]);
                            *p = [m[0] + x * cs + z * sn, p[1], m[2] - x * sn + z * cs];
                        }
                    }
                }
                if let Some(t) = v3(c.get("at")) {
                    let d = sub(t, all(a).foot());
                    for &i in &fresh {
                        a.scene.objects[i].mesh.translate(d);
                    }
                }
                if color.is_some() {
                    for &i in &fresh {
                        paint(&mut a.scene.objects[i].mesh, None, color.as_deref());
                    }
                }
                if let Some(&i) = fresh.first() {
                    let g = crate::groups::path(a.scene.objects[i].group());
                    made.push(if units[0].is_some() { g.last().cloned().unwrap_or_default() } else { a.scene.objects[i].name.clone() });
                }
            }
            a.dirty = true;
            Ok(vec![text(&format!("{} of {src}: {}", made.len(), made.iter().take(40).cloned().collect::<Vec<_>>().join(", ")))])
        }
        "group" => {
            let name = s("name").ok_or("name: the new group's name")?;
            if !crate::groups::valid_name(name) {
                return Err("name: a group name without / (at most 64 letters)".into());
            }
            if !a.group_members(name).is_empty() || a.scene.objects.iter().any(|o| o.name == name) {
                return Err(format!("{name:?} is taken (an object or a group has it)"));
            }
            let mut objs: Vec<usize> = vec![];
            for m in args.get("members").arr() {
                let n = m.str().ok_or("members: the names of objects or groups")?;
                for i in find_all(a, n)? {
                    if !objs.contains(&i) {
                        objs.push(i);
                    }
                }
            }
            if objs.is_empty() {
                return Err("members: the names of the objects or groups it takes in".into());
            }
            // (made at the top of the scene; a group among the members goes into it whole, an object out of another group
            // too: the nearest group all the members share holds the new one)
            let paths: Vec<Vec<String>> = objs.iter().map(|&i| crate::groups::path(a.scene.objects[i].group())).collect();
            let named: Vec<&str> = args.get("members").arr().iter().filter_map(|m| m.str()).collect();
            let mut common = paths[0].clone();
            for p in &paths {
                let k = common.iter().zip(p).take_while(|(x, y)| x == y).count();
                common.truncate(k);
            }
            // (a member named as a group keeps its own name in the path: the shared part stops above it)
            while common.last().is_some_and(|l| named.contains(&l.as_str())) {
                common.pop();
            }
            a.push_undo();
            for &i in &objs {
                let g = crate::groups::into(a.scene.objects[i].group(), &common, name);
                a.scene.objects[i].set_group(g);
            }
            a.dirty = true;
            Ok(vec![text(&format!("group {name}: {} objects, handled as one (transform, recolor, remove take the group's name)", objs.len()))])
        }
        "ungroup" => {
            let name = s("name").ok_or("name: the group's name")?;
            let at = crate::groups::path_of(a.scene.objects.iter().map(|o| o.group()), name).ok_or_else(|| format!("no group called {name:?}"))?;
            a.push_undo();
            for o in a.scene.objects.iter_mut() {
                if crate::groups::in_group(o.group(), &at) {
                    let g = crate::groups::without(o.group(), &at);
                    o.set_group(g);
                }
            }
            a.heal_scope();
            a.dirty = true;
            Ok(vec![text(&format!("{name} ungrouped: its objects (and the groups in it) stand on their own"))])
        }
        "camera" => {
            if a.car.is_some() {
                return Err("driving: /drive-car again (or Esc) to get out first".into());
            }
            if args.get("fit").str().is_some() || args.get("fit") == &Json::Bool(true) {
                a.fit();
            }
            if let Some(e) = v3(args.get("eye")) {
                a.cam.eye = e;
            }
            if let Some(y) = args.get("yaw").num() {
                a.cam.yaw = y * DEG;
            }
            if let Some(p) = args.get("pitch").num() {
                a.cam.pitch = (p * DEG).clamp(-89.9 * DEG, 89.9 * DEG);
            }
            if let Some(f) = args.get("fov").num() {
                a.cam.fov = f.clamp(1.0, 170.0) * DEG;
            }
            if let Some(t) = v3(args.get("look_at")) {
                a.cam.look_at(t);
            } else if let Some(n) = s("look_at_object") {
                let c = a.bounds_of(&find_all(a, n)?).ok_or("an empty object")?.center;
                a.cam.look_at(c);
            }
            a.vel = [0.0; 3];
            a.target = None;
            Ok(vec![text(&json::stringify(&camera(a), false))])
        }
        "air" => {
            if let Some(b) = s("background") {
                a.scene.background = crate::app::parse_bg(b).ok_or("background: #rrggbb, #abc, sky, dusk, night, paper or theme")?;
            }
            match args.get("fog") {
                Json::Num(n) => a.scene.fog = n.max(0.0),
                Json::Str(t) => a.scene.fog = crate::app::parse_fog(t).ok_or("fog: metres, 2k, off")?,
                Json::Bool(false) => a.scene.fog = 0.0,
                _ => {}
            }
            if let Json::Bool(l) = args.get("light") {
                a.scene.light = *l;
            }
            if let Json::Bool(g) = args.get("glow") {
                a.scene.glow = *g;
            }
            Ok(vec![text(&json::stringify(&view_of(a), false))])
        }
        "render" => {
            let w = args.get("width").f(480.0).clamp(32.0, 1600.0) as usize;
            let h = args.get("height").f(320.0).clamp(32.0, 1200.0) as usize;
            let png = picture(a, w, h);
            Ok(vec![image(&png), text(&format!("{w}×{h} from eye {:?}, {} objects", round3(a.cam.eye), a.scene.objects.len()))])
        }
        "save" => {
            let f = s("file").ok_or("file: name.3draft (in spi3derr's folder)")?;
            let p = std::path::Path::new(f);
            if p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
                return Err("file: a name inside spi3derr's folder (no absolute path, no ..)".into());
            }
            let f = if f.ends_with(".3draft") || f.ends_with(".json") { f.to_string() } else { format!("{f}.3draft") };
            let n = a.scene.save(&f)?;
            Ok(vec![text(&format!("saved {f} ({n} bytes): /l {f} opens it"))])
        }
        _ => Err(format!("no tool {name}")),
    }
}

fn add(a: &mut App, name: &str, m: Mesh) -> Result<Vec<Json>, String> {
    a.push_undo();
    let n = if a.scene.objects.iter().any(|o| o.name == name) { a.scene.fresh_name(name) } else { name.to_string() };
    a.scene.objects.push(Object::new(&n, m));
    a.derive();
    let b = a.scene.objects.last().unwrap().shown().bounds();
    Ok(vec![text(&format!("added {n}: centre {:?}, size {:?}", round3(b.center), round3(b.size())))])
}

/// import_asset: a free model (or a file, a molecule) put down with its foot at `at` (and its copies); the same as /import.
fn import_asset(a: &mut App, args: &Json) -> Result<Vec<Json>, String> {
    use crate::import::{self, Ref};
    let s = |k: &str| args.get(k).str().map(String::from);
    let fetch = import::curl_fetch();
    let r = if let Some(p) = s("pdb") {
        Ref::Pdb(p)
    } else if let Some(u) = s("url") {
        Ref::Url(u)
    } else if let Some(id) = s("id") {
        Ref::Id { source: s("source").unwrap_or_else(|| "omnimod".into()), id }
    } else if let Some(q) = s("query") {
        let f = import::search(&fetch, &q, args.get("max_triangles").num().map(|x| x as u64), s("source").as_deref(), 1);
        let why = f.errors.iter().map(|(s, e)| format!("{s}: {e}")).collect::<Vec<_>>().join("; ");
        Ref::Hit(f.hits.into_iter().next().ok_or(format!("nothing found for {q:?}{}", if why.is_empty() { String::new() } else { format!(" ({why})") }))?)
    } else {
        return Err("give source + id (from search_assets), query, url or pdb".into());
    };
    let scale = args.get("scale").num().filter(|x| *x > 0.0).unwrap_or(1.0);
    let l = import::load(&fetch, &r, scale, args.get("height").num().filter(|x| *x > 0.0))?;
    let palette = l.molecule.as_ref().map(|m| m.palette.clone()).unwrap_or_else(|| l.palette.clone());
    for m in palette {
        if a.scene.material(&m.name).is_none() {
            a.scene.palette.push(m);
        }
    }
    let base = s("name").unwrap_or_else(|| l.name.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect());
    let at = v3(args.get("at")).unwrap_or([0.0; 3]);
    let mut places = vec![(at, args.get("rotate_y").f(0.0))];
    for c in args.get("copies").arr().iter().take(2000) {
        places.push((v3(c.get("at")).unwrap_or(at), c.get("rotate_y").f(0.0)));
    }
    a.push_undo();
    let mut made = vec![];
    for (k, (p, yaw)) in places.iter().enumerate() {
        let name = if k == 0 { base.clone() } else { format!("{base}-{}", k + 1) };
        // (a free group name: the members follow it)
        let mut g = name.clone();
        let mut n = 2;
        while a.scene.objects.iter().any(|o| o.name == g || o.name.starts_with(&format!("{g}."))) {
            g = format!("{name}-{n}");
            n += 1;
        }
        for mut o in import::objects(&l, &g, *p, *yaw) {
            o.name = a.scene.fresh_name(&o.name);
            made.push(o.name.clone());
            a.scene.objects.push(o);
        }
    }
    a.dirty = true;
    let info = Json::obj_from(vec![
        ("objects", Json::Arr(made.iter().take(40).map(|n| Json::str_of(n)).collect())),
        ("count", Json::Num(made.len() as f64)),
        ("asset", l.asset.clone()),
        ("triangles", Json::Num(l.stats.triangles as f64)),
        ("size", Json::nums(&round3(l.stats.size))),
        ("notes", Json::Arr(l.notes.iter().map(|n| Json::str_of(n)).collect())),
    ]);
    Ok(vec![text(&json::stringify(&info, false))])
}

fn round3(v: V3) -> [f64; 3] {
    v.map(|c| (c * 1000.0).round() / 1000.0)
}

fn camera(a: &App) -> Json {
    Json::obj_from(vec![("eye", Json::nums(&round3(a.cam.eye))), ("yaw", Json::Num((a.cam.yaw / DEG * 10.0).round() / 10.0)), ("pitch", Json::Num((a.cam.pitch / DEG * 10.0).round() / 10.0)), ("fov", Json::Num((a.cam.fov / DEG).round()))])
}

fn view_of(a: &App) -> Json {
    let mut v = vec![("light", Json::Bool(a.scene.light)), ("glow", Json::Bool(a.scene.glow)), ("fog", Json::Num(a.scene.fog))];
    v.push(("background", a.scene.background.map(|c| Json::Str(rgb_hex(c))).unwrap_or(Json::Null)));
    Json::obj_from(v)
}

fn state(a: &App) -> Json {
    let b = a.scene.bounds();
    let objects: Vec<Json> = a
        .scene
        .objects
        .iter()
        .take(300)
        .map(|o| {
            let ob = o.shown().bounds();
            let mut v = vec![("name", Json::str_of(&o.name)), ("faces", Json::Num(o.mesh.faces.len() as f64)), ("center", Json::nums(&round3(ob.center))), ("size", Json::nums(&round3(ob.size())))];
            if !o.group().is_empty() {
                v.push(("group", Json::str_of(o.group())));
            }
            if !o.mesh.edges.is_empty() || !o.mesh.points.is_empty() {
                v.push(("edges", Json::Num(o.mesh.edges.len() as f64)));
                v.push(("points", Json::Num(o.mesh.points.len() as f64)));
            }
            Json::obj_from(v)
        })
        .collect();
    let mut s = vec![
        ("scene", Json::str_of(&a.scene.name)),
        ("objects_total", Json::Num(a.scene.objects.len() as f64)),
        ("faces_total", Json::Num(a.scene.face_count() as f64)),
        ("bounds", Json::obj_from(vec![("min", Json::nums(&round3(b.min))), ("max", Json::nums(&round3(b.max)))])),
        ("camera", camera(a)),
        ("view", view_of(a)),
        ("materials", Json::Arr(a.scene.palette.iter().map(|m| Json::Str(if m.derives() { format!("{} ({})", m.name, m.shape_text()) } else { m.name.clone() })).collect())),
        ("busy", Json::Bool(a.busy())),
    ];
    if let Some(c) = &a.car {
        s.push(("driving", Json::obj_from(vec![("kmh", Json::Num(c.kmh().round())), ("at", Json::nums(&round3(c.p)))])));
    }
    s.push(("objects", Json::Arr(objects)));
    Json::obj_from(s)
}

/// The view as the terminal shows it (twice as fine, averaged), as a PNG.
pub(crate) fn picture(a: &App, w: usize, h: usize) -> Vec<u8> {
    let ss = 2;
    let near = if a.car.is_some() { 0.05 } else { (a.unit * 0.005).max(1e-5) };
    let cam = Camera::new(a.cam.eye, a.cam.yaw, a.cam.pitch, a.lens(w as f64, h as f64), w * ss, h * ss, near);
    let mut big = Image::new(w * ss, h * ss, a.backdrop());
    if let Some(sky) = &a.scene.sky {
        render::draw_sky(&sky.points, &cam, &mut big, ss);
    }
    render::draw_scene(&a.scene, &cam, &a.look(), &mut big);
    let img = render::downsample(&big, ss);
    png(img.w, img.h, &img.rgb)
}

// ---- the stdio server

const INSTRUCTIONS: &str = "spi3derr: a 3D scene in the person's terminal (1 unit = 1 metre, y is up, the ground is y = 0; faces are listed counter-clockwise seen from outside, flat colours or palette materials, no textures). When spi3derr is running in a terminal the tools change what the person sees at once; otherwise they work on a scene in memory: save it, and the person opens it with /l file. Start with state; build with add_box / add_mesh, make one object of the parts of a thing with group (its name then works wherever an object's does), place every repeat of a thing with instance (never model it again), shape with transform, recolor, remove; the material tool makes walls, frames, rods, melted organic bodies and smooth curved surfaces of simple faces, edges and points (thick, frame, organic, curve), add_text puts down words; look with render (a PNG) and camera; set the air with air (background, fog, light); free models (furniture, trees, buildings, vehicles, molecules) with search_assets then import_asset; anything else the program does is a slash command through command (/l bridge, /fit, /view top, /drive-car, /fog 2k, /bg dusk, /w file, /help word).";

fn tool(name: &str, desc: &str, props: &str, required: &[&str]) -> Json {
    let props = json::parse(props).unwrap_or(Json::Obj(vec![]));
    Json::obj_from(vec![
        ("name", Json::str_of(name)),
        ("description", Json::str_of(desc)),
        ("inputSchema", Json::obj_from(vec![("type", Json::str_of("object")), ("properties", props), ("required", Json::Arr(required.iter().map(|r| Json::str_of(r)).collect()))])),
    ])
}

pub fn tools() -> Json {
    let v3 = r#"{"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}"#;
    Json::Arr(vec![
        tool("state", "What is in the scene: its objects (name, faces, centre, size), bounds, the camera, the view (light, fog, background), the materials, the car when driving.", "{}", &[]),
        tool("command", "Run any spi3derr slash command, as the person would type it after Enter: /l name (a scene of the model library or a file), /merge, /new, /fit, /view front|top|iso, /mat, /fov, /outline, /drive-car, /fog 2k, /bg dusk, /w file, /help word; /import chair (a list of free models: better through search_assets + import_asset) · /area 47.6475 19.002 3km or /area Pomáz 2km res 4 makes a real place into a model (terrain, roads, buildings from OpenStreetMap and Copernicus DEM; res 1 … 6 the terrain's detail, the higher the finer, 2 the default; where nothing is mapped, the terrain alone; it takes a while: call state until busy is false). Answers with what the program said.", r#"{"text":{"type":"string","description":"e.g. /l bridge"}}"#, &["text"]),
        tool("add_box", "Add a box (metres). foot: the middle of its bottom (default [0,0,0], standing on the ground); or center.", &format!(r##"{{"name":{{"type":"string"}},"size":{v3},"foot":{v3},"center":{v3},"color":{{"type":"string","description":"#rrggbb"}},"mat":{{"type":"string","description":"a palette material (state lists them)"}}}}"##), &["size"]),
        tool("add_mesh", "Add an object from points and faces (each face a convex polygon, counter-clockwise seen from outside), and rods and balls from edges and points whose material has a thick (a table's legs, a railing, a tree's branches: one line each). The face material \"∅\" leaves a face out (a window in a wall).", r##"{"name":{"type":"string"},"positions":{"type":"array","items":{"type":"array","items":{"type":"number"}}},"faces":{"type":"array","description":"[[i,j,k…]…] or [{\"v\":[…],\"color\":\"#rrggbb\",\"mat\":name}…]"},"edges":{"type":"array","description":"[{\"v\":[i,j],\"mat\":name}…]: rods as thick as their material says (its radius); \"crease\":true keeps a line sharp in a curved surface"},"points":{"type":"array","description":"[{\"v\":i,\"mat\":name}…]: balls of the material's thick as radius"},"color":{"type":"string"},"mat":{"type":"string"}}"##, &["positions"]),
        tool("material", "Make or change a palette material; what is made of it changes at once. color, metal, rough, alpha, emit (0…5: glows), soft. thick (metres or \"2cm\"; 0: none): its faces become walls that thick (inward in a closed mesh), its edges rods and its points balls of that radius. frame: its faces become a frame of beams along their edges (a scaffold, a window frame). organic + blend (0…1): its rods and balls melt into one smooth body. curve (0…1): its faces are the cage of a smooth surface (Catmull-Clark; curve_res 2…64: how fine): model a rounded thing with few faces. procedural: a pattern computed from the point in space, a name or {kind, seed, scale (metres), amount 0…1, edge (metres; rust, worn)}: rust, marble, wood, granite, patina, worn (paint chipped at the edges), or cloud and foliage, which fill a closed mesh with voxels (a crown, a cloud); none takes it off.", r#"{"name":{"type":"string"},"color":{"type":"string"},"metal":{"type":"number"},"rough":{"type":"number"},"alpha":{"type":"number"},"emit":{"type":"number"},"soft":{"type":"number"},"thick":{},"frame":{"type":"boolean"},"organic":{"type":"boolean"},"blend":{"type":"number"},"curve":{"type":"number"},"curve_res":{"type":"number"},"procedural":{}}"#, &["name"]),
        tool("add_text", "Words as a solid object in a blocky stroke font (A-Z 0-9 . , : ! ? - _ + / ' and the Hungarian accents; lower case is upper case; \\n: a new line). at: the middle of the words (default: standing on the ground at 0, 0); height: a letter's, in metres; facing +z, turned by rotate_y (degrees); lying: flat on the ground.", &format!(r#"{{"text":{{"type":"string"}},"name":{{"type":"string"}},"at":{v3},"height":{{"type":"number"}},"rotate_y":{{"type":"number"}},"lying":{{"type":"boolean"}},"mat":{{"type":"string"}},"color":{{"type":"string"}}}}"#), &["text"]),
        tool("rename", "Give an object or a group another name (a taken one gets a number after it).", r#"{"name":{"type":"string"},"to":{"type":"string"}}"#, &["name", "to"]),
        tool("bake", "Turn what the materials make of an object or a group (walls, rods, frames, organic and curved surfaces) into plain faces.", r#"{"name":{"type":"string"}}"#, &["name"]),
        tool("group", "Make a group of objects (and groups: they nest): from then on the group's name works wherever an object's does (transform, recolor, remove, camera look_at_object) and the person handles it as one model. state shows each object's group as a path (room/table).", r#"{"name":{"type":"string"},"members":{"type":"array","items":{"type":"string"}}}"#, &["name", "members"]),
        tool("instance", "Place copies of an object or of a whole group (the prototype stays): each copy with its foot at `at`, optionally sized (scale: a number or [x,y,z], from its foot), turned (rotate_y, degrees) and recoloured (color). Model a repeated thing ONCE and place every further one with this, never build the same geometry again. A group's copy is a new group under a fresh name.", &format!(r#"{{"source":{{"type":"string"}},"copies":{{"type":"array","items":{{"type":"object","properties":{{"at":{v3},"scale":{{}},"rotate_y":{{"type":"number"}},"color":{{"type":"string"}}}}}}}}}}"#), &["source", "copies"]),
        tool("ungroup", "Take a group apart by one level: its objects and the groups in it stand on their own again.", r#"{"name":{"type":"string"}}"#, &["name"]),
        tool("transform", "Change an object or a whole group (by the group's name): scale (a number or [x,y,z], from its foot), rotate_y (degrees round its centre), move ([dx,dy,dz]), foot_to (put its foot there). In that order.", &format!(r#"{{"name":{{"type":"string"}},"scale":{{}},"rotate_y":{{"type":"number"}},"move":{v3},"foot_to":{v3}}}"#), &["name"]),
        tool("recolor", "Give the faces of an object (or of a whole group) a colour or a palette material.", r#"{"name":{"type":"string"},"color":{"type":"string"},"mat":{"type":"string"}}"#, &["name"]),
        tool("remove", "Take an object (or a whole group) out of the scene (u in the terminal undoes it).", r#"{"name":{"type":"string"}}"#, &["name"]),
        tool("camera", "Place the view: fit (the whole scene), eye [x,y,z], yaw / pitch (degrees; yaw 0 looks along -z, positive turns right), fov, look_at [x,y,z] or look_at_object.", &format!(r#"{{"fit":{{"type":"boolean"}},"eye":{v3},"yaw":{{"type":"number"}},"pitch":{{"type":"number"}},"fov":{{"type":"number"}},"look_at":{v3},"look_at_object":{{"type":"string"}}}}"#), &[]),
        tool("air", "The air: background (#rrggbb, sky, dusk, night, paper, theme; black while the light is off), fog (metres, \"2k\", 0 or \"off\"), light, glow.", r#"{"background":{"type":"string"},"fog":{},"light":{"type":"boolean"},"glow":{"type":"boolean"}}"#, &[]),
        tool("render", "What the camera sees, as a PNG picture (the terminal's renderer, finer).", r#"{"width":{"type":"number"},"height":{"type":"number"}}"#, &[]),
        tool("search_assets", "Search free, key-free 3D model libraries: omnimod (about 6000 low-poly CC0 Kenney + KayKit models; kenney / kaykit pick one), 3dassets (3DAssets.dev, CC0 GLB), grab3d (Grab3D, CC0 GLB), polyhaven (only with source: polyhaven). Low-poly first; an unknown triangle count is null, never 0. Then import_asset { source, id }.", r#"{"query":{"type":"string"},"maxTriangles":{"type":"integer"},"source":{"type":"string"},"limit":{"type":"integer"}}"#, &["query"]),
        tool("import_asset", "Put a free model into the scene as ordinary objects (one a part, a group when there are several), its foot at `at`: source + id from search_assets, or query (+ max_triangles: the best match), or url (OBJ + MTL, glTF, GLB, STL, PLY), or pdb (a Protein Data Bank id: real atoms and bonds, 1 unit = 1 nm). Geometry and material colours only; a textured model's faces take the texture's colours. copies: [{at, rotate_y}] puts more of it down. Every object keeps its source and licence (asset).", &format!(r#"{{"source":{{"type":"string"}},"id":{{"type":"string"}},"query":{{"type":"string"}},"max_triangles":{{"type":"integer"}},"url":{{"type":"string"}},"pdb":{{"type":"string"}},"name":{{"type":"string"}},"at":{v3},"rotate_y":{{"type":"number"}},"scale":{{"type":"number"}},"height":{{"type":"number"}},"copies":{{"type":"array","items":{{"type":"object"}}}}}}"#), &[]),
        tool("save", "Save the scene as a .3draft file in spi3derr's folder (/l file opens it).", r#"{"file":{"type":"string"}}"#, &["file"]),
        tool("modeling_skill", "How to model a kind of thing well here: the workflow and checks of a modeling skill. Call it before modeling (no name: the list; name: one skill), e.g. low-poly-modeling for a stylized prop, hard-surface-modeling for a machine or furniture, architectural-modeling for a building, character-modeling for a figure, and geometry-validation at the end. Read-only.", &skill_props(), &[]),
    ])
}

fn skill_props() -> String {
    let names: Vec<String> = crate::skills::SKILLS.iter().map(|(n, _)| format!("\"{n}\"")).collect();
    format!(r#"{{"name":{{"type":"string","description":"the skill (no name: the list)","enum":[{}]}}}}"#, names.join(","))
}

fn text_result(text: &str, error: bool) -> Json {
    let mut v = vec![("content", Json::Arr(vec![Json::obj_from(vec![("type", Json::str_of("text")), ("text", Json::str_of(text))])]))];
    if error {
        v.push(("isError", Json::Bool(true)));
    }
    Json::obj_from(v)
}

/// the modeling skills as MCP resources / prompts (src/skills.rs)
fn skill_resources() -> Json {
    Json::Arr(
        crate::skills::SKILLS
            .iter()
            .map(|(n, t)| {
                Json::obj_from(vec![
                    ("uri", Json::Str(format!("skill://{n}"))),
                    ("name", Json::Str(format!("Modeling skill: {n}"))),
                    ("description", Json::str_of(crate::skills::description(t))),
                    ("mimeType", Json::str_of("text/markdown")),
                ])
            })
            .collect(),
    )
}

fn skill_prompts() -> Json {
    Json::Arr(
        crate::skills::SKILLS
            .iter()
            .map(|(n, t)| {
                let brief = Json::obj_from(vec![("name", Json::str_of("brief")), ("description", Json::str_of("what to model (optional)")), ("required", Json::Bool(false))]);
                Json::obj_from(vec![("name", Json::str_of(n)), ("description", Json::str_of(crate::skills::description(t))), ("arguments", Json::Arr(vec![brief]))])
            })
            .collect(),
    )
}

fn reply(id: &Json, result: Json) -> String {
    json::stringify(&Json::obj_from(vec![("jsonrpc", Json::str_of("2.0")), ("id", id.clone()), ("result", result)]), false)
}

fn rpc_error(id: &Json, code: f64, msg: &str) -> String {
    json::stringify(&Json::obj_from(vec![("jsonrpc", Json::str_of("2.0")), ("id", id.clone()), ("error", Json::obj_from(vec![("code", Json::Num(code)), ("message", Json::str_of(msg))]))]), false)
}

/// Pass a call to the running terminal program; None when none listens.
fn forward(port: u16, line: &str) -> Option<String> {
    let s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(90))).ok()?;
    let mut w = s.try_clone().ok()?;
    writeln!(w, "{line}").ok()?;
    let mut out = String::new();
    BufReader::new(s).read_line(&mut out).ok()?;
    (!out.trim().is_empty()).then(|| out.trim().to_string())
}

/// `spi3derr --mcp [scene]`: the MCP server on stdio.
pub fn serve(scene_arg: Option<String>) -> i32 {
    let port = port();
    let mut alone: Option<App> = None;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = json::parse(&line) else {
            let _ = writeln!(out, "{}", rpc_error(&Json::Null, -32700.0, "parse error"));
            continue;
        };
        let id = msg.get("id").clone();
        let method = msg.get("method").str().unwrap_or("");
        if id.is_null() {
            continue; // a notification (initialized, cancelled…)
        }
        let r = match method {
            "initialize" => {
                let pv = msg.get("params").get("protocolVersion").str().unwrap_or("2025-06-18").to_string();
                reply(
                    &id,
                    Json::obj_from(vec![
                        ("protocolVersion", Json::Str(pv)),
                        ("capabilities", Json::obj_from(vec![("tools", Json::obj_from(vec![])), ("resources", Json::obj_from(vec![])), ("prompts", Json::obj_from(vec![]))])),
                        ("serverInfo", Json::obj_from(vec![("name", Json::str_of("spi3derr")), ("version", Json::str_of(env!("CARGO_PKG_VERSION")))])),
                        ("instructions", Json::Str(format!("{INSTRUCTIONS}{}", crate::skills::NOTE))),
                    ]),
                )
            }
            "ping" => reply(&id, Json::obj_from(vec![])),
            "tools/list" => reply(&id, Json::obj_from(vec![("tools", tools())])),
            "tools/call" if msg.get("params").get("name").str() == Some("modeling_skill") => {
                // the modeling skills are built in: no scene needed
                match msg.get("params").get("arguments").get("name").str() {
                    None | Some("") => reply(&id, text_result(&crate::skills::list(), false)),
                    Some(n) => match crate::skills::text(n) {
                        Some(t) => reply(&id, text_result(&t, false)),
                        None => reply(&id, text_result(&format!("no skill \"{n}\". {}", crate::skills::list()), true)),
                    },
                }
            }
            "tools/call" => {
                let p = msg.get("params");
                let call = json::stringify(&Json::obj_from(vec![("name", p.get("name").clone()), ("arguments", p.get("arguments").clone())]), false);
                let res = match forward(port, &call) {
                    Some(r) => r,
                    None => {
                        let a = alone.get_or_insert_with(|| headless(scene_arg.as_deref()));
                        let r = answer(a, &call, false);
                        // a scene of the model library comes on another thread: wait for it (a little)
                        for _ in 0..3600 {
                            if !a.busy() {
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(50));
                            a.poll();
                        }
                        r
                    }
                };
                match json::parse(&res) {
                    Ok(j) => reply(&id, j),
                    Err(_) => rpc_error(&id, -32603.0, "bad answer from spi3derr"),
                }
            }
            "resources/list" => reply(&id, Json::obj_from(vec![("resources", skill_resources())])),
            "resources/read" => {
                let uri = msg.get("params").get("uri").str().unwrap_or("").to_string();
                match uri.strip_prefix("skill://").and_then(crate::skills::text) {
                    Some(t) => reply(&id, Json::obj_from(vec![("contents", Json::Arr(vec![Json::obj_from(vec![("uri", Json::Str(uri)), ("mimeType", Json::str_of("text/markdown")), ("text", Json::Str(t))])]))])),
                    None => rpc_error(&id, -32002.0, "resource not found"),
                }
            }
            "prompts/list" => reply(&id, Json::obj_from(vec![("prompts", skill_prompts())])),
            "prompts/get" => {
                let p = msg.get("params");
                let name = p.get("name").str().unwrap_or("").to_string();
                let brief = p.get("arguments").get("brief").str().unwrap_or("").trim().to_string();
                match crate::skills::text(&name) {
                    Some(t) => {
                        let ask = if brief.is_empty() { " for the next model".to_string() } else { format!(" to model: {brief}") };
                        let text = format!("{t}\n\nFollow this skill{ask}. Use the 3D tools of this server.");
                        let msg = Json::obj_from(vec![("role", Json::str_of("user")), ("content", Json::obj_from(vec![("type", Json::str_of("text")), ("text", Json::Str(text))]))]);
                        reply(&id, Json::obj_from(vec![("messages", Json::Arr(vec![msg]))]))
                    }
                    None => rpc_error(&id, -32602.0, &format!("no prompt: {name}")),
                }
            }
            _ => rpc_error(&id, -32601.0, &format!("no method {method}")),
        };
        if writeln!(out, "{r}").and_then(|_| out.flush()).is_err() {
            break;
        }
    }
    0
}

fn headless(scene_arg: Option<&str>) -> App {
    let scene = scene_arg.and_then(|s| load_scene(s).ok()).unwrap_or_else(|| crate::scene::Scene::empty("mcp"));
    let mut a = App::new(scene, crate::store::Store::open(crate::store::default_dir()));
    a.fit();
    a
}

// ---- PNG (stored deflate blocks: no compression library) and base64

fn crc32(data: &[u8], mut c: u32) -> u32 {
    c = !c;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

pub fn png(w: usize, h: usize, rgb: &[[u8; 3]]) -> Vec<u8> {
    let mut raw = Vec::with_capacity(h * (w * 3 + 1));
    for y in 0..h {
        raw.push(0);
        for p in &rgb[y * w..(y + 1) * w] {
            raw.extend_from_slice(p);
        }
    }
    let mut z = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, c) in chunks.iter().enumerate() {
        z.push((i + 1 == chunks.len()) as u8);
        let n = c.len() as u16;
        z.extend_from_slice(&n.to_le_bytes());
        z.extend_from_slice(&(!n).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32(data, crc32(kind, 0)).to_be_bytes());
    };
    let mut ihdr = vec![];
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

pub fn base64(d: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(d.len().div_ceil(3) * 4);
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_json(a: &mut App, name: &str, args: &str) -> Json {
        let line = format!(r#"{{"name":"{name}","arguments":{args}}}"#);
        json::parse(&answer(a, &line, false)).unwrap()
    }

    #[test]
    fn walls_rods_curves_and_words_over_mcp() {
        let mut a = headless(None);
        let said = |j: &Json| j.get("content").arr().iter().filter_map(|c| c.get("text").str().map(String::from)).collect::<Vec<_>>().join(" ");
        let ok = |a: &mut App, n: &str, x: &str| {
            let r = call_json(a, n, x);
            assert!(r.get("isError") != &Json::Bool(true), "{n}: {}", said(&r));
            said(&r)
        };
        assert!(ok(&mut a, "material", r##"{"name":"pipe","color":"#889099","thick":"5cm"}"##).contains("5 cm"));
        let t = ok(&mut a, "add_mesh", r#"{"name":"leg","positions":[[0,0,0],[0,1,0]],"edges":[{"v":[0,1],"mat":"pipe"}],"points":[{"v":1,"mat":"pipe"}]}"#);
        assert!(t.contains("0.1"), "{t}");
        assert!((a.scene.objects[0].shown().bounds().max[1] - 1.05).abs() < 1e-9);
        assert!(call_json(&mut a, "add_mesh", r#"{"positions":[[0,0,0]],"edges":[{"v":[0,3],"mat":"pipe"}]}"#).get("isError") == &Json::Bool(true));
        ok(&mut a, "material", r#"{"name":"iron","procedural":{"kind":"rust","scale":0.3}}"#);
        assert_eq!(a.scene.material("iron").unwrap().proc().unwrap().scale, 0.3);
        assert!(call_json(&mut a, "material", r#"{"name":"iron","procedural":"lava"}"#).get("isError") == &Json::Bool(true));
        assert!(call_json(&mut a, "material", r#"{"name":"x","curve":3}"#).get("isError") == &Json::Bool(true));
        assert!(call_json(&mut a, "material", r#"{"name":"x","frame":true}"#).get("isError") == &Json::Bool(true));
        ok(&mut a, "material", r#"{"name":"soft","curve":1}"#);
        ok(&mut a, "add_box", r#"{"name":"pebble","size":[1,1,1],"mat":"soft"}"#);
        assert_eq!(a.scene.objects[1].shown().faces.len(), 384);
        assert!(ok(&mut a, "bake", r#"{"name":"pebble"}"#).contains("384"));
        ok(&mut a, "add_text", r#"{"text":"Szia","at":[0,2,0],"height":0.5,"rotate_y":90}"#);
        let b = a.scene.objects[2].mesh.bounds();
        assert!(b.size()[2] > 1.0 && b.size()[0] < 0.2 && (b.center[1] - 2.0).abs() < 0.1, "{b:?}");
        ok(&mut a, "rename", r#"{"name":"text","to":"sign"}"#);
        assert!(ok(&mut a, "state", "{}").contains("pipe (thick 5 cm)"));
        ok(&mut a, "render", r#"{"width":64,"height":48}"#);
        // every tool's schema reads
        for t in tools().arr() {
            assert!(!t.get("inputSchema").get("properties").is_null() && (t.get("name").str() == Some("state") || !t.get("inputSchema").get("properties").obj().is_empty()), "{:?}", t.get("name"));
        }
    }

    #[test]
    fn png_and_base64_are_well_formed() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(crc32(b"IEND", 0), 0xAE42_6082);
        let p = png(2, 1, &[[255, 0, 0], [0, 0, 255]]);
        assert_eq!(&p[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&p[p.len() - 8..p.len() - 4], b"IEND");
    }

    #[test]
    fn free_models_through_mcp() {
        std::env::set_var("SPI3DERR_ASSETS_LOCAL", concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import"));
        let mut a = App::new(crate::scene::Scene::empty("t"), crate::store::Store::open(None));
        let r = call_json(&mut a, "search_assets", r#"{"query":"spaceship","maxTriangles":500,"source":"omnimod"}"#);
        let t = r.get("content").at(0).get("text").str().unwrap().to_string();
        let j = json::parse(&t).unwrap();
        assert_eq!(j.get("results").at(0).get("name").str(), Some("craft_speederA"));
        let r = call_json(&mut a, "import_asset", r#"{"source":"omnimod","id":"kenney/nature-kit/tree_default","name":"Tree","at":[3,0,4],"copies":[{"at":[6,0,4],"rotate_y":90}]}"#);
        assert_eq!(r.get("isError").bool(), Some(false), "{r:?}");
        let names: Vec<&str> = a.scene.objects.iter().map(|o| o.name.as_str()).collect();
        assert!(names.iter().any(|n| n.starts_with("Tree")) && names.iter().any(|n| n.starts_with("Tree-2")), "{names:?}");
        let b = a.scene.objects.iter().filter(|o| o.name == "Tree" || o.name.starts_with("Tree.")).fold(crate::mesh::Bounds::empty(), |b, o| crate::mesh::Bounds::union(&b, &o.mesh.bounds()));
        assert!((b.foot()[0] - 3.0).abs() < 1e-6 && b.foot()[1].abs() < 1e-9, "its foot at `at`: {:?}", b.foot());
        let r = call_json(&mut a, "import_asset", r#"{"query":"chair","source":"kaykit"}"#);
        assert_eq!(r.get("isError").bool(), Some(false));
        let r = call_json(&mut a, "import_asset", r#"{"pdb":"ETOH"}"#);
        assert_eq!(r.get("isError").bool(), Some(false));
        assert!(a.scene.objects.iter().any(|o| o.name == "ETOH.bonds-inferred"));
        let r = call_json(&mut a, "import_asset", r#"{"source":"omnimod","id":"no/such"}"#);
        assert_eq!(r.get("isError").bool(), Some(true));
        assert!(tools().arr().iter().any(|t| t.get("name").str() == Some("import_asset")));
    }

    #[test]
    fn a_group_is_one_object_over_mcp() {
        let mut a = App::new(crate::scene::Scene::empty("t"), crate::store::Store::open(None));
        call_json(&mut a, "add_box", r##"{"name":"top","size":[2,0.2,1],"center":[0,1,0],"color":"#8a5a36"}"##);
        call_json(&mut a, "add_box", r##"{"name":"leg","size":[0.2,0.9,0.2],"foot":[0,0,0],"color":"#8a5a36"}"##);
        call_json(&mut a, "add_box", r##"{"name":"lamp","size":[0.3,0.6,0.3],"foot":[3,0,0],"color":"#ffee88"}"##);
        let r = call_json(&mut a, "group", r#"{"name":"table","members":["top","leg"]}"#);
        assert_eq!(r.get("isError"), &Json::Bool(false), "{}", json::stringify(&r, false));
        assert_eq!(a.scene.objects[0].group(), "table");
        // the group's name moves, turns and sizes all of it as one (from the foot of the whole group)
        call_json(&mut a, "transform", r#"{"name":"table","scale":2,"move":[5,0,0]}"#);
        let (top, leg) = (a.scene.objects[0].mesh.bounds(), a.scene.objects[1].mesh.bounds());
        assert!((top.center[0] - 5.0).abs() < 1e-9 && (top.center[1] - 2.0).abs() < 1e-9 && (leg.size()[1] - 1.8).abs() < 1e-9, "{:?} {:?}", top.center, leg.size());
        assert!((a.scene.objects[2].mesh.bounds().center[0] - 3.0).abs() < 1e-9);
        call_json(&mut a, "recolor", r##"{"name":"table","color":"#112233"}"##);
        assert_eq!(a.scene.objects[1].mesh.faces[0].color.as_deref(), Some("#112233"));
        // groups nest; state shows the path; a taken name is refused
        let r = call_json(&mut a, "group", r#"{"name":"room","members":["table","lamp"]}"#);
        assert_eq!(r.get("isError"), &Json::Bool(false));
        assert_eq!((a.scene.objects[0].group(), a.scene.objects[2].group()), ("room/table", "room"));
        let st = call_json(&mut a, "state", "{}");
        assert!(st.get("content").at(0).get("text").str().unwrap().contains(r#""group":"room/table""#));
        assert_eq!(call_json(&mut a, "group", r#"{"name":"room","members":["lamp"]}"#).get("isError"), &Json::Bool(true));
        // a group made of a group inside another stays inside it
        call_json(&mut a, "group", r#"{"name":"set","members":["table"]}"#);
        assert_eq!(a.scene.objects[0].group(), "room/set/table");
        call_json(&mut a, "ungroup", r#"{"name":"set"}"#);
        assert_eq!(a.scene.objects[0].group(), "room/table");
        // instance: copies of the whole group, each a group of its own beside it, sized, turned, put down and recoloured
        let r = call_json(&mut a, "instance", r##"{"source":"table","copies":[{"at":[10,0,0]},{"at":[20,0,5],"scale":0.5,"rotate_y":90,"color":"#ff0000"}]}"##);
        assert_eq!(r.get("isError"), &Json::Bool(false), "{}", json::stringify(&r, false));
        assert_eq!(a.scene.objects.len(), 7);
        assert_eq!((a.scene.objects[3].group(), a.scene.objects[5].group()), ("room/table-1", "room/table-2"));
        let (t0, t1, t2) = (a.bounds_of(&a.group_members("table")).unwrap(), a.bounds_of(&a.group_members("table-1")).unwrap(), a.bounds_of(&a.group_members("table-2")).unwrap());
        assert!(len(sub(t1.foot(), [10.0, 0.0, 0.0])) < 1e-9 && len(sub(t1.size(), t0.size())) < 1e-9);
        assert!(len(sub(t2.foot(), [20.0, 0.0, 5.0])) < 1e-9 && (t2.size()[2] - t0.size()[0] / 2.0).abs() < 1e-9 && (t2.size()[1] - t0.size()[1] / 2.0).abs() < 1e-9);
        assert_eq!(a.scene.objects[5].mesh.faces[0].color.as_deref(), Some("#ff0000"));
        call_json(&mut a, "instance", r#"{"source":"lamp","copies":[{"at":[0,0,9]}]}"#);
        assert_eq!((a.scene.objects[7].name.as_str(), a.scene.objects[7].group()), ("lamp 2", "room"));
        call_json(&mut a, "remove", r#"{"name":"lamp 2"}"#);
        call_json(&mut a, "remove", r#"{"name":"table-1"}"#);
        call_json(&mut a, "remove", r#"{"name":"table-2"}"#);
        // remove takes the whole group
        call_json(&mut a, "remove", r#"{"name":"table"}"#);
        assert_eq!(a.scene.objects.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["lamp"]);
    }

    #[test]
    fn tools_build_look_and_set_the_air() {
        let mut a = App::new(crate::scene::Scene::empty("t"), crate::store::Store::open(None));
        let r = call_json(&mut a, "add_box", r##"{"name":"table","size":[2,0.8,1],"color":"#8a5a36"}"##);
        assert_eq!(r.get("isError"), &Json::Bool(false), "{}", json::stringify(&r, false));
        assert_eq!(a.scene.objects.len(), 1);
        assert!((a.scene.objects[0].mesh.bounds().min[1]).abs() < 1e-9); // on the ground
        call_json(&mut a, "add_mesh", r#"{"name":"tri","positions":[[0,1,0],[1,1,0],[0,1,1]],"faces":[[0,2,1]]}"#);
        call_json(&mut a, "transform", r#"{"name":"table","move":[0,0,-3],"rotate_y":90}"#);
        let b = a.scene.objects[0].mesh.bounds();
        assert!((b.size()[0] - 1.0).abs() < 1e-9 && (b.center[2] + 3.0).abs() < 1e-9);
        call_json(&mut a, "recolor", r#"{"name":"TABLE","mat":"gold"}"#);
        assert_eq!(a.scene.objects[0].mesh.faces[0].mat.as_deref(), Some("gold"));
        call_json(&mut a, "air", r#"{"background":"dusk","fog":"2k"}"#);
        assert_eq!((a.scene.background, a.scene.fog), (Some([0xe8, 0xa2, 0x7a]), 2000.0));
        call_json(&mut a, "camera", r#"{"fit":true}"#);
        let r = call_json(&mut a, "render", r#"{"width":64,"height":40}"#);
        let img = &r.get("content").arr()[0];
        assert_eq!(img.get("mimeType").str(), Some("image/png"));
        let st = call_json(&mut a, "state", "{}");
        let s = st.get("content").arr()[0].get("text").str().unwrap().to_string();
        assert!(s.contains("\"table\"") && s.contains("\"tri\""), "{s}");
        let r = call_json(&mut a, "command", r#"{"text":"/fog off"}"#);
        assert_eq!(a.scene.fog, 0.0);
        assert!(r.get("content").arr()[0].get("text").str().unwrap().contains("fog off"));
        let r = call_json(&mut a, "remove", r#"{"name":"nope"}"#);
        assert_eq!(r.get("isError"), &Json::Bool(true));
        let r = call_json(&mut a, "save", r#"{"file":"/etc/x"}"#);
        assert_eq!(r.get("isError"), &Json::Bool(true));
    }

    #[test]
    fn the_terminal_program_answers_over_its_port() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let rx = listen(port).unwrap();
        let t = std::thread::spawn(move || forward(port, r#"{"name":"state","arguments":{}}"#));
        let mut a = App::new(crate::scene::Scene::empty("live"), crate::store::Store::open(None));
        let (line, back) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        back.send(answer(&mut a, &line, true)).unwrap();
        let r = t.join().unwrap().unwrap();
        assert!(r.contains(r#"\"scene\":\"live\""#), "{r}");
    }
}
