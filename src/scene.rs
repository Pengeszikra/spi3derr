// A 3Draft scene file: { format: "3draft-scene", version: 1 / 2 / 3, name, palette: [materials], objects: [{ name, mesh }] }
// (version 3: its meshes compact, see Mesh::from_json_in; saved as v3)
// (spider-paint's .3draft / .scene.json). Prototype instances become meshes; a sky (a starship scene: thousands of
// instances light years apart) is kept as points seen from its start eye, as spider-term draws it.
use crate::json::{self, Json};
use crate::math::*;
use crate::mesh::{instantiate, Bounds, Mesh};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub name: String,
    pub color: String,
    pub metal: f64,
    pub rough: f64,
    pub alpha: f64,
    pub emit: f64,
    pub soft: f64,
    /// what it makes of a mesh (thick.rs): a wall / a rod this thick (metres; 0: none), a frame of beams, one melted body
    pub thick: f64,
    pub frame: bool,
    pub organic: bool,
    pub blend: f64,
    /// its faces are the cage of a smooth surface (spline.rs): how strongly, and about how many segments a cage edge
    pub curve: f64,
    pub curve_res: f64,
    /// other keys of the material in the file (plot, url, base…), kept on save
    pub extra: Vec<(String, Json)>,
}

const MAT_KEYS: [&str; 13] = ["name", "color", "metal", "rough", "alpha", "emit", "soft", "thick", "frame", "organic", "blend", "curve", "curveRes"];
/// The scene file's keys this program reads (any other is kept as it is: spots, demo…).
const TOP_KEYS: [&str; 12] = ["format", "version", "name", "view", "palette", "objects", "prototypes", "unit", "vvSketch", "metadata", "start", "vehicle"];

impl Material {
    pub fn new(name: &str, color: &str, metal: f64, rough: f64, alpha: f64, emit: f64) -> Material {
        Material { name: name.into(), color: color.into(), metal, rough, alpha, emit, soft: 0.0, thick: 0.0, frame: false, organic: false, blend: 0.5, curve: 0.0, curve_res: 8.0, extra: vec![] }
    }
    /// Does it make something else of a mesh than its thin faces?
    pub fn derives(&self) -> bool {
        self.thick > 0.0 || self.curve > 0.0
    }
    /// its shape in words ("frame 2 cm · curve 0.5"; "" for a plain one)
    pub fn shape_text(&self) -> String {
        let mut v = vec![];
        if self.thick > 0.0 {
            let t = crate::thick::length_text(self.thick);
            v.push(if self.organic { format!("organic {t}, blend {}", json::num(self.blend)) } else if self.frame { format!("frame {t}") } else { format!("thick {t}") });
        }
        if self.curve > 0.0 {
            v.push(format!("curve {} res {}", json::num(self.curve), json::num(self.curve_res)));
        }
        v.join(" · ")
    }
    pub fn rgb(&self) -> [u8; 3] {
        hex_rgb(&self.color)
    }
    pub fn from_json(j: &Json) -> Option<Material> {
        let name = j.get("name").str()?.to_string();
        Some(Material {
            name,
            color: j.get("color").str().unwrap_or("#c8c8c8").to_string(),
            metal: j.get("metal").f(0.0).clamp(0.0, 1.0),
            rough: j.get("rough").f(0.7).clamp(0.0, 1.0),
            alpha: j.get("alpha").f(1.0).clamp(0.0, 1.0),
            emit: j.get("emit").f(0.0).clamp(0.0, 5.0),
            soft: j.get("soft").f(0.0).clamp(0.0, 1.0),
            thick: j.get("thick").num().filter(|t| t.is_finite()).unwrap_or(0.0).max(0.0),
            frame: j.get("frame").bool().unwrap_or(false),
            organic: j.get("organic").bool().unwrap_or(false),
            blend: j.get("blend").f(0.5).clamp(0.0, 1.0),
            curve: j.get("curve").f(0.0).clamp(0.0, 1.0),
            curve_res: j.get("curveRes").f(8.0).clamp(2.0, 64.0),
            extra: j.obj().iter().filter(|(k, _)| !MAT_KEYS.contains(&k.as_str())).cloned().collect(),
        })
    }
    pub fn to_json(&self) -> Json {
        let mut kv = vec![("name", Json::str_of(&self.name)), ("color", Json::str_of(&self.color)), ("metal", Json::Num(self.metal)), ("rough", Json::Num(self.rough)), ("alpha", Json::Num(self.alpha)), ("emit", Json::Num(self.emit))];
        if self.soft > 0.0 {
            kv.push(("soft", Json::Num(self.soft)));
        }
        if self.thick > 0.0 {
            kv.push(("thick", Json::Num(self.thick)));
        }
        if self.frame {
            kv.push(("frame", Json::Bool(true)));
        }
        if self.organic {
            kv.extend([("organic", Json::Bool(true)), ("blend", Json::Num(self.blend))]);
        }
        if self.curve > 0.0 {
            kv.extend([("curve", Json::Num(self.curve)), ("curveRes", Json::Num(self.curve_res))]);
        }
        kv.extend(self.extra.iter().map(|(k, x)| (k.as_str(), x.clone())));
        Json::obj_from(kv)
    }
}

/// The viewer's starting palette (spider-paint's mcp/materials.js).
pub fn builtin_materials() -> Vec<Material> {
    vec![
        Material::new("plaster", "#e9e4d8", 0.0, 0.9, 1.0, 0.0),
        Material::new("sand", "#c9b79a", 0.0, 0.95, 1.0, 0.0),
        Material::new("wood", "#8a5a36", 0.0, 0.8, 1.0, 0.0),
        Material::new("dark-wood", "#5a3d2b", 0.0, 0.7, 1.0, 0.0),
        Material::new("concrete", "#8c8c88", 0.0, 1.0, 1.0, 0.0),
        Material::new("slate", "#4f5358", 0.0, 0.6, 1.0, 0.0),
        Material::new("grass", "#7d9b4e", 0.0, 1.0, 1.0, 0.0),
        Material::new("brick", "#b5473a", 0.0, 0.85, 1.0, 0.0),
        Material::new("steel", "#9aa7b4", 1.0, 0.3, 1.0, 0.0),
        Material::new("gold", "#d9b04a", 1.0, 0.25, 1.0, 0.0),
        Material::new("glass", "#a9d3e8", 0.2, 0.05, 0.3, 0.0),
        Material::new("copper", "#c87533", 1.0, 0.3, 1.0, 0.0),
        Material::new("ruby-glass", "#c0263a", 0.2, 0.05, 0.45, 0.0),
        Material::new("lacquer-blue", "#2257b8", 0.15, 0.12, 1.0, 0.0),
        Material::new("lamp", "#ffd36b", 0.0, 0.5, 1.0, 1.0),
    ]
}

pub fn hex_rgb(h: &str) -> [u8; 3] {
    let h = h.trim().trim_start_matches('#');
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { format!("{h:0<6}") };
    let p = |i: usize| u8::from_str_radix(full.get(i..i + 2).unwrap_or("c8"), 16).unwrap_or(200);
    [p(0), p(2), p(4)]
}

#[allow(dead_code)]
pub fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    pub name: String,
    pub mesh: Mesh,
    /// other keys of the object in the file (wire, text, frame…), kept on save
    pub extra: Vec<(String, Json)>,
    /// O: the pointer sees through it; / shows one alone (not saved)
    pub ghost: bool,
    /// a story's emission channel: its emitting faces glow this much (pulsing lamps; 1 otherwise, not saved)
    pub emit_k: f64,
    /// what its materials make of the mesh (thick.rs), when that is something else than the mesh: Scene::derive keeps it
    pub solid: Option<std::sync::Arc<crate::thick::Solid>>,
}

impl Object {
    pub fn new(name: &str, mesh: Mesh) -> Object {
        Object { name: name.into(), mesh, extra: vec![], ghost: false, emit_k: 1.0, solid: None }
    }
    /// The mesh as it is seen: made solid by its materials, or its own.
    pub fn shown(&self) -> &Mesh {
        self.solid.as_ref().map(|s| &s.mesh).unwrap_or(&self.mesh)
    }
    /// The face of its own mesh a seen face came from (-1: none), or an edge or a point of it (-2 - k: edges, then points).
    pub fn cage_face(&self, seen: i32) -> i32 {
        match &self.solid {
            Some(s) if seen >= 0 => s.src.get(seen as usize).copied().unwrap_or(-1),
            _ => seen,
        }
    }
    /// /lock: it cannot be deleted, moved or edited (only painted); saved with the scene ("locked": true, as Spider Paint's)
    pub fn locked(&self) -> bool {
        self.extra.iter().any(|(k, v)| k == "locked" && matches!(v, Json::Bool(true)))
    }
    /// The path of the groups it is in, outermost first, joined with '/' ("room/table"; "" in none): see groups.rs.
    pub fn group(&self) -> &str {
        self.extra.iter().find(|(k, _)| k == "group").and_then(|(_, v)| v.str()).unwrap_or("")
    }
    pub fn set_group(&mut self, g: Option<String>) {
        self.extra.retain(|(k, _)| k != "group");
        if let Some(g) = g.filter(|g| !g.is_empty()) {
            self.extra.push(("group".into(), Json::Str(g)));
        }
    }
    pub fn set_locked(&mut self, on: bool) {
        self.extra.retain(|(k, _)| k != "locked");
        if on {
            self.extra.push(("locked".into(), Json::Bool(true)));
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkyPoint {
    pub name: String,
    pub kind: String,
    pub at: V3,
    pub rgb: [u8; 3],
    /// brightness 0..1
    pub b: f32,
    /// pixel radius of the smudge (the biggest galaxies)
    pub big: i32,
}

#[derive(Clone, Debug)]
pub struct Sky {
    pub points: Vec<SkyPoint>,
    /// the star map's file as it was read: a window draws more of it (galaxies from their recipes, black holes, planets, the
    /// glow of the stars, the Milky Way's cloud) than these points
    pub eye: V3,
    pub yaw: f64,
    pub pitch: f64,
    pub raw: std::sync::Arc<Json>,
    /// the objects as bodies (where, how big, far or not) for the starship; points[first_obj + k] is bodies[k]
    pub bodies: Vec<crate::ship::Body>,
    pub first_obj: usize,
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub name: String,
    pub palette: Vec<Material>,
    pub objects: Vec<Object>,
    pub sky: Option<Sky>,
    /// where the file came from (save writes back there with /w)
    pub file: Option<String>,
    /// the file's `view`: the light on (else only what glows shows), and glow (emitting faces light what is near them)
    pub light: bool,
    pub glow: bool,
    /// the file's `view.background` (the colour behind the scene; none: the program's own) and `view.fog` (the distance fog,
    /// scene units; 0: none), as spider-paint keeps them
    pub background: Option<[u8; 3]>,
    pub fog: f64,
    /// spider-paint's `view.edges` (its EDGES switch: the outline) and `view.cam` (the camera it was saved with: an orbit of
    /// `dist` round `center`, `yaw` / `pitch` as spider-paint counts them), when the file has them
    pub edges: Option<bool>,
    pub cam: Option<SceneCam>,
    /// the file's `metadata` (where its data came from, its licence: an /area scene names OpenStreetMap and Copernicus), kept
    pub metadata: Option<Json>,
    /// the file's `unit` ("m": a map scene in metres, as spider-paint's), kept
    pub unit: Option<String>,
    /// a story (a Spider Build file): the scene is its moment; the player is in app.rs
    pub story: Option<std::sync::Arc<crate::story::Story>>,
    /// Spider Paint's `vvSketch`: the VV strokes and what they lie on (the app reads it into its sketch, and writes it back)
    pub vv_sketch: Option<Json>,
    /// the file's other keys (Spider Paint's spots, demo…), kept on save
    pub extra: Vec<(String, Json)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneCam {
    pub center: V3,
    /// the eye's distance (none: spider-paint's framing of `radius`, r × 1.25 / sin 17.5°)
    pub dist: Option<f64>,
    pub radius: f64,
    pub yaw: f64,
    pub pitch: f64,
}

impl SceneCam {
    /// spider-paint's start angles (index.html START)
    pub const START: (f64, f64) = (-0.6, 0.45);
    /// The eye: spider-paint's orbit (engine camera.js orbit: the eye lies along [-sin yaw cos pitch, sin pitch, cos yaw cos pitch]).
    pub fn eye(&self, dist: f64) -> V3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        add(self.center, mul([-sy * cp, sp, cy * cp], dist))
    }
}

impl Scene {
    pub fn empty(name: &str) -> Scene {
        Scene { name: name.into(), palette: builtin_materials(), objects: vec![], sky: None, file: None, light: true, glow: false, background: None, fog: 0.0, edges: None, cam: None, metadata: None, unit: None, story: None, vv_sketch: None, extra: vec![] }
    }
    /// A map scene, in metres (its file says `unit: "m"`, or its metadata `units: metres`, as an /area or OpenStreetMap
    /// scene): its speeds read in km/h, its distances in m and km.
    pub fn metric(&self) -> bool {
        let m = |u: &str| matches!(u.to_lowercase().as_str(), "m" | "metre" | "metres" | "meter" | "meters");
        self.unit.as_deref().map(m).unwrap_or(false) || self.metadata.as_ref().and_then(|j| j.get("units").str()).map(m).unwrap_or(false)
    }

    pub fn material(&self, name: &str) -> Option<&Material> {
        self.palette.iter().find(|m| m.name == name)
    }
    pub fn palette_map(&self) -> HashMap<String, Material> {
        self.palette.iter().map(|m| (m.name.clone(), m.clone())).collect()
    }
    pub fn bounds(&self) -> Bounds {
        let mut b: Option<Bounds> = None;
        for o in &self.objects {
            if o.mesh.positions.is_empty() {
                continue;
            }
            let ob = o.shown().bounds();
            b = Some(match b {
                None => ob,
                Some(a) => Bounds::union(&a, &ob),
            });
        }
        b.unwrap_or(Bounds { min: [-1.0; 3], max: [1.0; 3], center: [0.0; 3], radius: 1.7 })
    }
    /// Works out what the materials make of each object (walls, frames, rods, smooth surfaces: thick.rs), where something has
    /// changed since. `light`: the objects being dragged get a coarser one.
    pub fn derive(&mut self, light: &[usize]) {
        let pal = crate::thick::pal_of(&self.palette);
        for (i, o) in self.objects.iter_mut().enumerate() {
            if !crate::thick::needs(&o.mesh, &pal) {
                o.solid = None;
                continue;
            }
            let budget = if light.contains(&i) { crate::spline::DRAG_BUDGET } else { crate::spline::FACE_BUDGET };
            let key = crate::thick::key_of(&o.mesh, &pal, budget);
            if o.solid.as_ref().is_none_or(|s| s.key != key) {
                o.solid = crate::thick::solid(&o.mesh, &pal, budget).map(|(mesh, src)| std::sync::Arc::new(crate::thick::Solid { mesh, src, key }));
            }
        }
    }
    pub fn face_count(&self) -> usize {
        self.objects.iter().map(|o| o.mesh.faces.len()).sum()
    }
    /// a name not used yet: "cube", "cube 2", "cube 3"…
    pub fn fresh_name(&self, base: &str) -> String {
        if !self.objects.iter().any(|o| o.name == base) {
            return base.to_string();
        }
        (2..).map(|k| format!("{base} {k}")).find(|n| !self.objects.iter().any(|o| &o.name == n)).unwrap()
    }

    pub fn from_json(s: &Json, file: &str) -> Result<Scene, String> {
        if crate::story::is_story(s) {
            // a story: its first moment, with the story kept for the player
            let st = crate::story::Story::from_json(s)?;
            let mut sc = st.scene_at(0.0);
            sc.file = None;
            sc.story = Some(std::sync::Arc::new(st));
            return Ok(sc);
        }
        if !matches!(s, Json::Obj(_)) {
            return Err(format!("{file}: not a scene (an object was expected)"));
        }
        let mut palette = builtin_materials();
        for m in s.get("palette").arr().iter().filter_map(Material::from_json) {
            if let Some(e) = palette.iter_mut().find(|e| e.name == m.name) {
                *e = m;
            } else {
                palette.push(m);
            }
        }
        let name = s.get("name").str().map(String::from).unwrap_or_else(|| short_name(file));
        let objs = s.get("objects").arr();
        let meshes = objs.iter().any(|o| !o.get("mesh").is_null());
        // a star map: a starship scene, or thousands of placed prototypes and no mesh (an interior full of placed props,
        // like wyoming-open, has meshes too: a scene)
        let starship = s.get("vehicle").str() == Some("starship") || (!s.get("start").get("eye").is_null() && !meshes) || (!s.get("prototypes").is_null() && objs.len() > 1500 && !meshes);
        let view = s.get("view");
        let (light, glow) = (view.get("light").bool().unwrap_or(true), view.get("glow").bool().unwrap_or(false));
        let background = view.get("background").str().filter(|h| h.len() == 7 && h.starts_with('#') && h[1..].chars().all(|c| c.is_ascii_hexdigit())).map(hex_rgb);
        let fog = view.get("fog").num().filter(|f| f.is_finite() && *f > 0.0).unwrap_or(0.0);
        let edges = view.get("edges").bool();
        let c = view.get("cam");
        // (as spider-paint's jumpTo: a centre and a radius are needed, the distance and the angles may be missing)
        let cam = match (c.get("center").arr(), c.get("radius").num()) {
            (p, Some(radius)) if p.len() == 3 && radius.is_finite() && radius > 0.0 => Some(SceneCam {
                center: [p[0].f(0.0), p[1].f(0.0), p[2].f(0.0)],
                dist: c.get("dist").num().filter(|d| d.is_finite() && *d > 0.0),
                radius,
                yaw: c.get("yaw").num().unwrap_or(SceneCam::START.0),
                pitch: c.get("pitch").num().unwrap_or(SceneCam::START.1),
            }),
            _ => None,
        };
        let extra: Vec<(String, Json)> = s.obj().iter().filter(|(k, _)| !TOP_KEYS.contains(&k.as_str())).cloned().collect();
        if starship {
            return Ok(Scene { name, palette: palette.clone(), objects: vec![], sky: Some(load_sky(s, &palette)), file: Some(file.into()), light, glow, background, fog, edges, cam, metadata: match s.get("metadata") { m @ Json::Obj(_) => Some(m.clone()), _ => None }, unit: s.get("unit").str().map(String::from), story: None, vv_sketch: match s.get("vvSketch") { j @ Json::Obj(_) => Some(j.clone()), _ => None }, extra });
        }
        // (a v3 file's faces get their material's colour from the palette)
        let colors: HashMap<String, String> = palette.iter().map(|m| (m.name.clone(), m.color.clone())).collect();
        let mut protos: HashMap<String, Mesh> = HashMap::new();
        for (k, p) in s.get("prototypes").obj() {
            if let Some(m) = Mesh::from_json_in(p.get("lods").at(0), &colors) {
                protos.insert(k.clone(), m);
            }
        }
        let mut objects = vec![];
        for (n, o) in objs.iter().enumerate() {
            let mut mesh = Mesh::from_json_in(o.get("mesh"), &colors);
            if mesh.is_none() {
                if let (Some(p), Some(at)) = (o.get("proto").str().and_then(|p| protos.get(p)), o.get("at").vec3()) {
                    let rot = o.get("rot").arr();
                    let rot = if rot.len() >= 2 { Some([rot[0].f(0.0), rot[1].f(0.0)]) } else { None };
                    mesh = Some(instantiate(p, at, o.get("scale"), rot, o.get("mats"), o.get("color").str()));
                }
            }
            let Some(mesh) = mesh else { continue };
            let extra = o.obj().iter().filter(|(k, _)| !matches!(k.as_str(), "name" | "mesh" | "proto" | "at" | "scale" | "rot" | "mats" | "color")).cloned().collect();
            let name = o.get("name").str().map(String::from).unwrap_or_else(|| format!("object {}", n + 1));
            objects.push(Object { name, mesh, extra, ghost: false, emit_k: 1.0, solid: None });
        }
        Ok(Scene { name, palette, objects, sky: None, file: Some(file.into()), light, glow, background, fog, edges, cam, metadata: match s.get("metadata") { m @ Json::Obj(_) => Some(m.clone()), _ => None }, unit: s.get("unit").str().map(String::from), story: None, vv_sketch: match s.get("vvSketch") { j @ Json::Obj(_) => Some(j.clone()), _ => None }, extra })
    }

    pub fn load(path: &str) -> Result<Scene, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
        let j = json::parse(&text).map_err(|e| format!("{}: {e}", short_name(path)))?;
        Scene::from_json(&j, path)
    }

    /// The scene file: only the materials its faces use (with their numbers), as spider-paint saves it.
    pub fn to_json(&self) -> Json {
        let mut used: Vec<&str> = vec![];
        for o in &self.objects {
            for m in o.mesh.materials() {
                if !used.contains(&m) {
                    used.push(m);
                }
            }
        }
        let palette = Json::Arr(self.palette.iter().filter(|m| used.contains(&m.name.as_str())).map(|m| m.to_json()).collect());
        let colors: HashMap<String, String> = self.palette.iter().map(|m| (m.name.clone(), m.color.clone())).collect();
        let objects = Json::Arr(
            self.objects
                .iter()
                .map(|o| {
                    let mut kv = vec![("name".to_string(), Json::str_of(&o.name)), ("mesh".to_string(), o.mesh.to_json_packed(&colors))];
                    kv.extend(o.extra.iter().cloned());
                    Json::Obj(kv)
                })
                .collect(),
        );
        let mut view = vec![("light".to_string(), Json::Bool(self.light)), ("glow".to_string(), Json::Bool(self.glow))];
        if let Some(c) = self.background {
            view.push(("background".to_string(), Json::str_of(&rgb_hex(c))));
        }
        if self.fog > 0.0 {
            view.push(("fog".to_string(), Json::Num(self.fog)));
        }
        if let Some(e) = self.edges {
            view.push(("edges".to_string(), Json::Bool(e)));
        }
        if let Some(c) = self.cam {
            let mut kv = vec![("center", Json::nums(&c.center)), ("radius", Json::Num(c.radius)), ("yaw", Json::Num(c.yaw)), ("pitch", Json::Num(c.pitch))];
            if let Some(d) = c.dist {
                kv.push(("dist", Json::Num(d)));
            }
            view.push(("cam".to_string(), Json::obj_from(kv)));
        }
        let mut top = vec![("format", Json::str_of("3draft-scene")), ("version", Json::Num(3.0)), ("name", Json::str_of(&self.name)), ("view", Json::Obj(view)), ("palette", palette), ("objects", objects)];
        if let Some(u) = &self.unit {
            top.push(("unit", Json::str_of(u)));
        }
        if let Some(v) = &self.vv_sketch {
            top.push(("vvSketch", v.clone()));
        }
        if let Some(m) = &self.metadata {
            top.push(("metadata", m.clone()));
        }
        top.extend(self.extra.iter().map(|(k, x)| (k.as_str(), x.clone())));
        Json::obj_from(top)
    }

    pub fn save(&self, path: &str) -> Result<usize, String> {
        if self.sky.is_some() {
            return Err("a sky scene is read only here".into());
        }
        let text = json::stringify(&self.to_json(), true);
        if let Some(dir) = std::path::Path::new(path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(path, &text).map_err(|e| format!("{path}: {e}"))?;
        Ok(text.len())
    }
}

pub fn short_name(path: &str) -> String {
    let f = path.rsplit('/').next().unwrap_or(path);
    f.trim_end_matches(".json").trim_end_matches(".scene").trim_end_matches(".3draft").to_string()
}

/// A starship scene's objects as points from its start eye; brightness: how big they look, spread per kind (5%…95%).
pub(crate) fn load_sky(s: &Json, palette: &[Material]) -> Sky {
    let start = s.get("start");
    let eye = start.get("eye").vec3().unwrap_or([0.0; 3]);
    let mut pts: Vec<(SkyPoint, f64, bool)> = vec![];
    let mut bodies = vec![];
    for o in s.get("objects").arr() {
        let Some(at) = o.get("at").vec3() else { continue };
        let core_size = match o.get("scale") {
            Json::Num(n) => *n,
            sc => sc.get("core").num().or_else(|| sc.get("*").num()).unwrap_or(1.0),
        };
        bodies.push(crate::ship::Body { at, size: core_size, far: o.get("far").bool().unwrap_or(false), galaxy: o.get("mats").get("core").str() == Some("gal-ghost") });
        let d = len(sub(at, eye)).max(1e-12);
        let core = o.get("mats").get("core").str();
        let hex = o.get("glowColor").str().or_else(|| core.and_then(|c| palette.iter().find(|m| m.name == c)).map(|m| m.color.as_str())).or_else(|| o.get("color").str()).unwrap_or("#c8c8c8");
        let size = o.get("glow").num().or_else(|| o.get("scale").num()).unwrap_or(1.0);
        let kind = o.get("category").str().or_else(|| o.get("proto").str()).unwrap_or("").to_string();
        let galaxy = o.get("proto").str() == Some("ghost") || match o.get("galaxy") { Json::Null => false, Json::Bool(b) => *b, _ => true };
        pts.push((SkyPoint { name: o.get("name").str().unwrap_or("").into(), kind, at, rgb: hex_rgb(hex), b: 0.0, big: 0 }, (size / d).max(1e-300).log10(), galaxy));
    }
    let kinds: Vec<String> = {
        let mut k: Vec<String> = pts.iter().map(|p| p.0.kind.clone()).collect();
        k.sort();
        k.dedup();
        k
    };
    for kind in kinds {
        let mut l: Vec<f64> = pts.iter().filter(|p| p.0.kind == kind).map(|p| p.1).collect();
        l.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let lo = l[(l.len() as f64 * 0.05) as usize];
        let hi = l[((l.len() - 1) as f64 * 0.95) as usize];
        for p in pts.iter_mut().filter(|p| p.0.kind == kind) {
            p.0.b = (0.3 + 0.7 * (p.1 - lo) / (hi - lo).max(1e-9)).clamp(0.28, 1.0) as f32;
            p.0.big = i32::from(p.2 && p.0.b > 0.85);
        }
    }
    let mut points: Vec<SkyPoint> = vec![];
    // the dust cloud (the Milky Way's band): faint points under everything
    let c = s.get("cloud");
    let unit = c.get("unit").f(1.0);
    let cp = c.get("p").arr();
    for k in (0..cp.len().saturating_sub(2)).step_by(3) {
        points.push(SkyPoint { name: String::new(), kind: "cloud".into(), at: [cp[k].f(0.0) * unit, cp[k + 1].f(0.0) * unit, cp[k + 2].f(0.0) * unit], rgb: [150, 160, 200], b: 0.22, big: 0 });
    }
    let first_obj = points.len();
    points.extend(pts.into_iter().map(|p| p.0));
    // spider's start yaw / pitch are a lookFrom's (pitch > 0 looks down); here pitch > 0 looks up
    Sky { points, eye, yaw: start.get("yaw").f(0.0) * DEG, pitch: -start.get("pitch").f(0.0) * DEG, raw: std::sync::Arc::new(s.clone()), bodies, first_obj }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_v3_file_reads_and_saves_back_as_v3() {
        // (testdata/v3-sample.3draft: spider-paint's src/scene-pack.js wrote it)
        let sc = Scene::load("testdata/v3-sample.3draft").unwrap();
        assert_eq!(sc.objects.len(), 2);
        let ball = &sc.objects[0].mesh;
        assert_eq!(ball.positions.len(), 8);
        assert_eq!(ball.faces.len(), 6);
        assert_eq!(ball.faces[0].mat.as_deref(), Some("snow"));
        assert_eq!(ball.faces[0].color.as_deref(), Some("#f4f6f8"), "the material's colour comes back");
        assert_eq!(ball.faces[4].mat.as_deref(), Some("rock"));
        assert_eq!(ball.faces[5].color.as_deref(), Some("#ff0000"), "a colour of its own");
        assert_eq!(ball.faces[2].v, vec![1, 2, 6, 5]);
        assert_eq!(sc.objects[1].mesh.faces.len(), 6, "the prototype's copy");
        assert!((sc.objects[1].mesh.positions[1][0] - 2.5).abs() < 1e-9);
        // saved: v3 again, the same faces when read back
        let j = sc.to_json();
        assert_eq!(j.get("version").num(), Some(3.0));
        let m = j.get("objects").at(0).get("mesh");
        assert_eq!(m.get("mats").arr().len(), 2);
        assert!(m.get("positions").is_null() && !m.get("pos").is_null());
        let back = Scene::from_json(&json::parse(&json::stringify(&j, true)).unwrap(), "x").unwrap();
        assert_eq!(back.objects[0].mesh.faces, ball.faces);
    }

    #[test]
    fn what_a_newer_file_says_is_kept() {
        let src = r##"{"format":"3draft-scene","version":3,"name":"t","spots":[{"name":"door"}],"palette":[
            {"name":"wall","color":"#dddddd","metal":0,"rough":0.9,"alpha":1,"emit":0,"thick":0.1,"plot":"sin"},
            {"name":"clay","color":"#c98d6b","metal":0,"rough":0.9,"alpha":1,"emit":0,"thick":0.05,"organic":true,"blend":0.6},
            {"name":"smooth","color":"#ffffff","metal":0,"rough":0.9,"alpha":1,"emit":0,"curve":0.7,"curveRes":16}],
            "objects":[{"name":"o","text":"hi","mesh":{"pos":[0,0,0,1,0,0,1,1,0,0,1,0],"faces":[[0,1,2,3]],"mats":["wall"],"faceMats":[0,1],
            "edges":[{"v":[0,1],"mat":"clay"},{"v":[1,2],"crease":true},{"v":[2,3],"c":[0,1],"odd":7}],"points":[{"v":3,"mat":"smooth"}],"own":[1]}}]}"##;
        let j = json::parse(src).unwrap();
        let mut sc = Scene::from_json(&j, "t").unwrap();
        assert_eq!(sc.material("clay").unwrap().blend, 0.6);
        assert_eq!(sc.objects[0].mesh.edges.len(), 3);
        sc.derive(&[]);
        let back = sc.to_json();
        for k in ["edges", "points", "own", "faces", "pos"] {
            assert_eq!(back.get("objects").at(0).get("mesh").get(k), j.get("objects").at(0).get("mesh").get(k), "{k}");
        }
        assert_eq!(back.get("spots"), j.get("spots"));
        assert_eq!(back.get("palette").arr().len(), 3, "an edge's and a point's material too");
        for (a, b) in back.get("palette").arr().iter().zip(j.get("palette").arr()) {
            for (k, x) in b.obj() {
                assert_eq!(a.get(k), x, "{k}");
            }
        }
    }

    use super::*;
    const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/models/");
    const LIB: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/library/");
    #[test]
    fn loads_the_models() {
        for f in ["bridge", "human", "betterman", "tr74", "ex27", "station-screen", "mechanics", "service-droid", "command-bridge"] {
            let s = Scene::load(&format!("{LIB}{f}.scene.json")).unwrap();
            assert!(!s.objects.is_empty(), "{f}");
            assert!(s.sky.is_none());
        }
        let g = Scene::load(&format!("{DIR}globe.scene.json")).unwrap();
        assert_eq!(g.objects.len(), 8);
        let sky = Scene::load(&format!("{DIR}stars.scene.json")).unwrap();
        let sky = sky.sky.unwrap();
        assert!(sky.points.iter().any(|p| p.name == "Rigil Kentaurus"));
    }
    #[test]
    fn many_placed_props_with_meshes_are_a_scene_not_a_star_map() {
        let cube = r##"{"positions":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],"faces":[{"v":[0,1,2,3],"color":"#ffffff"}]}"##;
        let props: Vec<String> = (0..1600).map(|i| format!(r#"{{"name":"p{i}","proto":"box","at":[{i},0,0],"scale":1}}"#)).collect();
        let text = format!(r#"{{"format":"3draft-scene","version":2,"view":{{"light":false,"glow":true}},"prototypes":{{"box":{{"lods":[{cube}]}}}},"objects":[{{"name":"hall","mesh":{cube}}},{}]}}"#, props.join(","));
        let s = Scene::from_json(&json::parse(&text).unwrap(), "t.3draft").unwrap();
        assert!(s.sky.is_none());
        assert_eq!(s.objects.len(), 1601);
        assert!(!s.light && s.glow, "the file's view: light off, glow on");
    }
    #[test]
    fn save_and_load_again() {
        let s = Scene::load(&format!("{LIB}bridge.scene.json")).unwrap();
        let p = std::env::temp_dir().join(format!("spi3derr-test-{}.3draft", std::process::id()));
        s.save(p.to_str().unwrap()).unwrap();
        let t = Scene::load(p.to_str().unwrap()).unwrap();
        assert_eq!(t.objects.len(), s.objects.len());
        assert_eq!(t.objects[3].mesh, s.objects[3].mesh);
        let _ = std::fs::remove_file(p);
    }
    #[test]
    fn colours() {
        assert_eq!(hex_rgb("#fff"), [255, 255, 255]);
        assert_eq!(hex_rgb("8a5a36"), [0x8a, 0x5a, 0x36]);
        assert_eq!(rgb_hex([1, 2, 255]), "#0102ff");
    }
}
