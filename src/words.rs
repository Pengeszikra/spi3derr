// What the materials make of a model, by command and key (Spider Paint's material panel and its Q keys), and the text model:
//   /thick 2cm · /frame · /organic 0.6 · /curve 0.7 · /curve res 16 (off: again plain)   on the chosen material (P)
//   /mat none      ∅: what is painted with it is not there (a window in a wall; Q still shows its lines)
//   /bake          the walls, rods and smooth surfaces as plain geometry
//   Q:  , the chosen material on the picked points, lines, faces (again: off)   ` or í: picked lines sharp / smooth
//   N N, /text words    the words where you look, on the face under the cross or in front of the eye; in Q on a text: other words
use crate::app::{App, Tgt};
use crate::edit::{self, Mode};
use crate::json::Json;
use crate::math::*;
use crate::scene::{Material, Object, Scene};
use crate::text::{centred, text_mesh, Frame};
use crate::thick::{self, length_text, parse_length, NONE};

/// The thickness a material gets when it needs one and has none.
const FIRST_THICK: f64 = 0.05;

impl Scene {
    /// The plain copy of a material for baked faces ("wood solid"; the same one again when it is there).
    fn plain_material(&mut self, name: &str) -> String {
        let Some(m) = self.material(name).cloned() else { return name.into() };
        let base = m.extra.iter().find(|(k, _)| k == "base").and_then(|(_, b)| b.str()).unwrap_or(name).to_string();
        let mut p = Material { thick: 0.0, frame: false, organic: false, blend: 0.5, curve: 0.0, curve_res: 8.0, ..m };
        p.extra.retain(|(k, _)| k != "base");
        for n in 1.. {
            p.name = if n == 1 { format!("{base} solid") } else { format!("{base} solid {n}") };
            match self.material(&p.name) {
                Some(had) if *had == p => return p.name,
                Some(_) => {}
                None => break,
            }
        }
        self.palette.push(p.clone());
        p.name
    }

    /// These objects as plain geometry; how many changed.
    pub fn bake(&mut self, objs: &[usize]) -> usize {
        let mut n = 0;
        for &i in objs {
            let palette = self.palette.clone();
            let pal = thick::pal_of(&palette);
            let m = &self.objects[i].mesh;
            if !thick::needs(m, &pal) {
                continue;
            }
            let mut plain = Scene { palette: palette.clone(), ..Scene::empty("") };
            let baked = thick::bake(m, &pal, |name| plain.plain_material(name));
            self.palette = plain.palette;
            self.objects[i].mesh = baked;
            self.objects[i].solid = None;
            n += 1;
        }
        n
    }
}

/// The frame of an object's words, as Spider Paint keeps it in the file (textFrame).
pub fn frame_json(f: &Frame) -> Json {
    Json::obj_from(vec![("origin", Json::nums(&f.origin)), ("right", Json::nums(&f.right)), ("up", Json::nums(&f.up)), ("normal", Json::nums(&f.normal)), ("height", Json::Num(f.height)), ("centered", Json::Bool(true))])
}
fn frame_of(j: &Json) -> Option<Frame> {
    Some(Frame { origin: j.get("origin").vec3()?, right: j.get("right").vec3()?, up: j.get("up").vec3()?, normal: j.get("normal").vec3()?, height: j.get("height").num()? })
}

/// The words as an object (none when no letter of them is known); `f.origin`: where their middle goes.
pub fn text_object(sc: &Scene, words: &str, f: &Frame, mat: &str, color: &str) -> Option<Object> {
    let f = centred(words, f);
    let m = text_mesh(words, &f, mat, color);
    if m.faces.is_empty() {
        return None;
    }
    let mut o = Object::new(&sc.fresh_name("text"), m);
    o.extra = vec![("text".into(), Json::str_of(words)), ("textFrame".into(), frame_json(&f))];
    Some(o)
}

impl App {
    /// A change of the chosen material's shape (one undo step), and what it is now.
    fn shape_material(&mut self, f: impl FnOnce(&mut Material)) {
        if self.scene.palette[self.mat].name == NONE {
            return self.note("∅ is no material: choose another one (P)");
        }
        self.push_undo();
        let m = &mut self.scene.palette[self.mat];
        f(m);
        let t = m.shape_text();
        let s = format!("{}: {}", m.name, if t.is_empty() { "plain faces".into() } else { t });
        self.note(s);
    }

    /// /thick, /frame, /organic, /curve. True: it was one of them.
    pub fn shape_command(&mut self, cmd: &str, arg: &str) -> bool {
        let arg = arg.trim().to_lowercase();
        let off = matches!(arg.as_str(), "off" | "0" | "none");
        match cmd {
            "thick" | "wall" => {
                if arg.is_empty() {
                    let m = &self.scene.palette[self.mat];
                    self.note(format!("{}: thick {} · /thick 2cm · 3mm · 0.5 · off", m.name, length_text(m.thick)));
                } else if off {
                    self.shape_material(|m| (m.thick, m.frame, m.organic) = (0.0, false, false));
                } else if let Some(t) = parse_length(&arg).filter(|t| *t > 0.0) {
                    self.shape_material(|m| m.thick = t);
                } else {
                    self.note("/thick 2cm · 3mm · 0.5 (metres) · off");
                }
            }
            "frame" => self.shape_material(|m| {
                m.frame = !off && (arg == "on" || !m.frame);
                if m.frame {
                    m.organic = false;
                    m.thick = if m.thick > 0.0 { m.thick } else { FIRST_THICK };
                }
            }),
            "organic" => {
                let blend = arg.parse::<f64>().ok().filter(|b| (0.0..=1.0).contains(b));
                if blend.is_none() && !off && !arg.is_empty() && arg != "on" {
                    self.note("/organic 0…1 (how far the pieces melt together) · off");
                } else {
                    // (0 is a blend here, not "off")
                    let off = arg == "off" || arg == "none";
                    self.shape_material(|m| {
                        m.organic = !off && (blend.is_some() || arg == "on" || !m.organic);
                        m.blend = blend.unwrap_or(m.blend);
                        if m.organic {
                            m.frame = false;
                            m.thick = if m.thick > 0.0 { m.thick } else { FIRST_THICK };
                        }
                    });
                }
            }
            "curve" | "smooth" => {
                let res = arg.strip_prefix("res").and_then(|r| r.trim().parse::<f64>().ok()).filter(|r| (2.0..=64.0).contains(r));
                let k = arg.parse::<f64>().ok().filter(|b| (0.0..=1.0).contains(b));
                match (res, k) {
                    (Some(r), _) => self.shape_material(|m| m.curve_res = r),
                    _ if off => self.shape_material(|m| m.curve = 0.0),
                    (_, Some(k)) => self.shape_material(|m| m.curve = k),
                    _ if arg.is_empty() || arg == "on" => self.shape_material(|m| m.curve = if m.curve > 0.0 && arg.is_empty() { 0.0 } else { 1.0 }),
                    _ => self.note("/curve 0…1 (0 flat, 1 fully smooth) · /curve res 2…64 (segments a cage edge) · off"),
                }
            }
            _ => return false,
        }
        true
    }

    /// /mat none: ∅ becomes the chosen material (made when the palette has none).
    pub fn choose_none(&mut self) {
        self.mat = self.scene.palette.iter().position(|m| m.name == NONE).unwrap_or_else(|| {
            self.scene.palette.push(Material::new(NONE, "#9aa3ad", 0.0, 1.0, 0.12, 0.0));
            self.scene.palette.len() - 1
        });
        self.note("∅: what is painted with it is not there (Q still shows its lines, and paints it back)");
    }

    /// /bake: the edited object, else the selection, the one under the cross or the target; `all`: every object.
    pub fn bake_command(&mut self, arg: &str) {
        let objs: Vec<usize> = match (&self.edit, arg.trim()) {
            (Some(e), _) => vec![e.obj],
            (None, "all") => (0..self.scene.objects.len()).filter(|&i| !self.scene.objects[i].locked()).collect(),
            _ => self.subjects(),
        };
        if objs.is_empty() {
            return self.note("/bake: put the cross on an object (or select some) · /bake all");
        }
        if self.locked_note(&objs) {
            return;
        }
        self.push_undo();
        let n = self.scene.bake(&objs);
        if let Some(e) = self.edit.as_mut() {
            e.sel.clear();
        }
        if n == 0 {
            self.drop_undo();
            return self.note("nothing to bake: plain faces already");
        }
        let faces: usize = objs.iter().map(|&i| self.scene.objects[i].mesh.faces.len()).sum();
        self.note(format!("baked: {n} object{}, {faces} faces, plain geometry now (U takes it back)", if n == 1 { "" } else { "s" }));
    }

    /// `,` in Q: the chosen material on what is picked; points and lines that have it already lose it.
    pub fn paint_picked(&mut self) {
        self.pick_under();
        let Some(e) = self.edit.clone() else { return };
        let m = self.scene.palette[self.mat].clone();
        let n = e.sel.count(e.mode);
        if n == 0 {
            return self.note(", gives the picked points (1), lines (2), faces (3) the material: pick some, or put the cross on one");
        }
        self.push_undo();
        let mesh = &mut self.scene.objects[e.obj].mesh;
        let mut on = m.name != NONE;
        let what = match e.mode {
            Mode::Points => {
                on &= !e.sel.points.iter().all(|v| mesh.points.iter().any(|p| p.v == *v && p.mat.as_ref() == Some(&m.name)));
                thick::set_points(mesh, &e.sel.points, on.then_some(m.name.as_str()));
                "point"
            }
            Mode::Lines => {
                on &= !e.sel.lines.iter().all(|l| mesh.edges.iter().any(|x| edit::line_key(x.v[0], x.v[1]) == *l && x.mat.as_ref() == Some(&m.name)));
                thick::set_edges(mesh, &e.sel.lines, on.then_some(m.name.as_str()));
                "line"
            }
            Mode::Faces => {
                on = true;
                for &f in &e.sel.faces {
                    mesh.faces[f].mat = Some(m.name.clone());
                    mesh.faces[f].color = Some(m.color.clone());
                }
                "face"
            }
        };
        let hint = if on && e.mode != Mode::Faces && m.thick <= 0.0 { " · /thick 2cm makes rods and balls of it" } else { "" };
        self.note(format!("{n} {what}{}: {}{hint}", if n == 1 { "" } else { "s" }, if on { m.name.as_str() } else { "no material" }));
    }

    /// ` or í in Q: the picked lines (the lines between the picked points, round the picked faces) sharp in a smooth surface,
    /// again: smooth.
    pub fn crease_picked(&mut self) {
        if self.edit.as_ref().is_some_and(|e| e.mode == Mode::Lines) {
            self.pick_under();
        }
        let Some(e) = self.edit.clone() else { return };
        let m = &self.scene.objects[e.obj].mesh;
        let lines = edit::lines_of(m, e.mode, &e.sel);
        if lines.is_empty() {
            return self.note("` (í) makes lines sharp in a smooth surface: pick lines (2), points (1) or faces (3)");
        }
        let on = !lines.iter().all(|l| m.edges.iter().any(|x| x.crease && edit::line_key(x.v[0], x.v[1]) == *l));
        self.push_undo();
        crate::spline::set_crease(&mut self.scene.objects[e.obj].mesh, &lines, on);
        self.note(format!("{} line{}: {}", lines.len(), if lines.len() == 1 { "" } else { "s" }, if on { "sharp" } else { "smooth" }));
    }

    /// Shift+M in Q: the picked points become one, in their middle.
    pub fn merge_picked(&mut self) {
        let Some(e) = self.edit.clone() else { return };
        let pts = edit::points_of(&self.scene.objects[e.obj].mesh, e.mode, &e.sel);
        if pts.len() < 2 {
            return self.note("Shift+M merges points: pick two or more (1), lines (2) or faces (3)");
        }
        self.push_undo();
        let mut m = self.scene.objects[e.obj].mesh.clone();
        edit::merge(&mut m, &pts);
        if m.faces.is_empty() && m.edges.is_empty() && m.points.is_empty() {
            self.drop_undo();
            return self.note("Shift+M: nothing would be left of it");
        }
        self.scene.objects[e.obj].mesh = m;
        self.edit.as_mut().unwrap().sel.clear();
        self.note(format!("{} points merged into one", pts.len()));
    }

    /// Where words go: on the face under the cross (on a floor they stand up away from you), else in front of the eye.
    fn text_frame(&self) -> Frame {
        let (at, normal) = self.drop_point();
        let dir = norm(sub(at, self.cam.eye));
        let on = self.aim_hit().is_some_and(|h| h.0 >= 0);
        // (letters a readable part of the picture's height: a terminal's pixels are big)
        let height = (self.cam.fov * if self.gpu { 0.035 } else { 0.12 }).tan() * len(sub(at, self.cam.eye));
        let (_, cam_up, _) = self.cam.basis();
        let normal = if on { norm(normal) } else { mul(dir, -1.0) };
        let along = |d: V3| sub(d, mul(normal, dot(d, normal)));
        let up = if !on { along(cam_up) } else if normal[1].abs() > 0.9 { along(dir) } else { along([0.0, 1.0, 0.0]) };
        let up = if len(up) > 1e-3 { norm(up) } else { norm(along(cam_up)) };
        Frame { origin: at, right: cross(up, normal), up, normal, height: height.max(1e-4) }
    }

    /// /text words (\n: a new line); in Q on a text object: other words, the same middle.
    pub fn text_command(&mut self, words: &str) {
        let words = words.replace("\\n", "\n");
        let words = words.trim();
        if words.is_empty() {
            return self.note("/text words (\\n: a new line) · N N");
        }
        let m = self.scene.palette[self.mat].clone();
        if let Some(e) = self.edit.clone() {
            let o = &self.scene.objects[e.obj];
            let get = |k: &str| o.extra.iter().find(|(x, _)| x == k).map(|x| &x.1);
            let (Some(old), Some(f)) = (get("text").and_then(|t| t.str()), get("textFrame").and_then(frame_of)) else {
                return self.note("/text in Q gives a text object other words: this is none");
            };
            // (the middle of the old words: where the frame would have been centred on)
            let shift = sub(f.origin, centred(old, &f).origin);
            let f = centred(words, &Frame { origin: add(f.origin, shift), ..f });
            let mesh = text_mesh(words, &f, &m.name, &m.color);
            if mesh.faces.is_empty() {
                return self.note("no letter of that is known: A-Z 0-9 . , : ! ? - _ + / ' ÁÉÍÓÖŐÚÜŰ");
            }
            self.push_undo();
            let o = &mut self.scene.objects[e.obj];
            o.mesh = mesh;
            for (k, v) in o.extra.iter_mut() {
                match k.as_str() {
                    "text" => *v = Json::str_of(words),
                    "textFrame" => *v = frame_json(&f),
                    _ => {}
                }
            }
            self.edit.as_mut().unwrap().sel.clear();
            return self.note(format!("text: {}", words.replace('\n', " / ")));
        }
        let Some(mut o) = text_object(&self.scene, words, &self.text_frame(), &m.name, &m.color) else {
            return self.note("no letter of that is known: A-Z 0-9 . , : ! ? - _ + / ' ÁÉÍÓÖŐÚÜŰ");
        };
        self.push_undo();
        o.set_group(crate::groups::join(&self.scope));
        let name = o.name.clone();
        self.scene.objects.push(o);
        self.sel = vec![self.scene.objects.len() - 1];
        self.note(format!("{name}: {} (G: the gizmo, Q then /text: other words)", words.replace('\n', " / ")));
    }

    /// /rename name: the object under the cross (or the target); a group is renamed as one.
    pub fn rename_command(&mut self, want: &str) {
        let Some(i) = self.edit.as_ref().map(|e| e.obj).or_else(|| match self.target {
            Some(Tgt::Obj(i)) => Some(i),
            _ => self.subjects().first().copied(),
        }) else {
            return self.note("/rename name: put the cross on an object (or target it, T) first");
        };
        let old = if self.edit.is_some() { self.scene.objects[i].name.clone() } else { self.unit_name(i) };
        let want = want.split_whitespace().collect::<Vec<_>>().join(" ");
        if want.is_empty() {
            return self.note(format!("/rename name (now: {old})"));
        }
        if want == old {
            return self.note(format!("{want}: the name already"));
        }
        match self.rename(&old, &want) {
            Ok(n) => self.note(format!("{old} → {n}{}", if n == want { String::new() } else { format!(" ({want} was taken)") })),
            Err(e) => self.note(e),
        }
    }

    /// An object (or a group) of this name gets another one, a free one; the name it got.
    pub fn rename(&mut self, old: &str, want: &str) -> Result<String, String> {
        let Some(i) = self.scene.objects.iter().position(|o| o.name == old) else {
            let at = crate::groups::path_of(self.scene.objects.iter().map(|o| o.group()), old).ok_or_else(|| format!("no object or group called {old:?}"))?;
            if !crate::groups::valid_name(want) {
                return Err("a group's name: without / (at most 64 letters)".into());
            }
            let name = self.fresh_group_name(want, &[]);
            self.push_undo();
            for o in self.scene.objects.iter_mut().filter(|o| crate::groups::in_group(o.group(), &at)) {
                let mut p = crate::groups::path(o.group());
                p[at.len() - 1] = name.clone();
                o.set_group(crate::groups::join(&p));
                if let Some(rest) = o.name.strip_prefix(&format!("{old}.")) {
                    o.name = format!("{name}.{rest}");
                }
            }
            self.heal_scope();
            return Ok(name);
        };
        let taken = |n: &str| self.scene.objects.iter().any(|o| o.name == n) || !self.group_members(n).is_empty();
        let name = if taken(want) { (2..).map(|k| format!("{want}-{k}")).find(|n| !taken(n)).unwrap() } else { want.to_string() };
        self.push_undo();
        self.scene.objects[i].name = name.clone();
        self.dirty = true;
        Ok(name)
    }
}
