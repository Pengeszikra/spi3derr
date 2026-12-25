// The program: a scene, a camera that flies (spider-paint's W A S D R F speed steps, a target to orbit), the objects
// tools outside the edit mode (G move, R turn, S size, M put down, Ctrl+D copy, Shift+X delete, B select…), the edit
// mode (Q), the store (7), the palette (P), the help (?), and the Enter box (find a target, or a /command).
// The drawing is in view.rs.
use crate::bevel;
use crate::car::{self, Car, Pedal};
use crate::ship::{self, Ship};
use crate::edit::{self, Mode, Sel, Xf};
use crate::help::{self, Help};
use crate::library::{self, Entry};
use crate::math::*;
use crate::mesh::{Bounds, Mesh};
use crate::render::{Camera, Image};
use crate::scene::{Material, Object, Scene};
use crate::store::Store;
use crate::term::{Ev, Key};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

/// The models inside the program: the globe and the star map. Everything else is the model library's (3draft-models).
pub const MODELS: &[(&str, &str)] = &[
    ("globe", include_str!("../models/globe.scene.json")),
    ("stars", include_str!("../models/stars.scene.json")),
];

/// The built-in model a name means: the exact name, then the start of a name, then a part of one.
pub fn builtin_hit(q: &str) -> Option<&'static str> {
    let q = q.to_lowercase();
    MODELS.iter().find(|(n, _)| *n == q).or_else(|| MODELS.iter().find(|(n, _)| n.starts_with(&q))).or_else(|| MODELS.iter().find(|(n, _)| n.contains(&q))).map(|m| m.0)
}

/// A scene by name (one of the built-in models, then the model library; part of a name is enough) or a path.
pub fn load_scene(arg: &str) -> Result<Scene, String> {
    let a = arg.trim();
    if a.contains('/') || a.ends_with(".json") || a.ends_with(".3draft") || std::path::Path::new(a).exists() {
        return Scene::load(a);
    }
    let q = a.to_lowercase();
    let hit = builtin_hit(&q).and_then(|b| MODELS.iter().find(|(n, _)| *n == b));
    let Some((name, text)) = hit else {
        // the model library (3draft-models)
        let (list, _) = library::catalogue().map_err(|e| format!("no scene \"{a}\" among {} ({e})", MODELS.iter().map(|m| m.0).collect::<Vec<_>>().join(" ")))?;
        let e = library::find(&list, a).ok_or_else(|| format!("no scene \"{a}\" (/l lists them)"))?;
        return library_scene(e);
    };
    let j = crate::json::parse(text).map_err(|e| format!("{name}: {e}"))?;
    let mut s = Scene::from_json(&j, name)?;
    s.file = None; // (a built-in model: /w asks for a path)
    Ok(s)
}

/// A scene of the model library (it has no file here: /w asks for a path, so the cache is never written over).
pub fn library_scene(e: &Entry) -> Result<Scene, String> {
    let text = library::model_text(e)?;
    let j = crate::json::parse(&text).map_err(|err| format!("{}: {err}", e.value))?;
    let mut s = Scene::from_json(&j, e.file.as_deref().unwrap_or(&e.value))?;
    s.file = None;
    Ok(s)
}

/// The built-in models as entries of the list.
pub fn builtin_entries() -> Vec<Entry> {
    MODELS.iter().map(|(n, _)| Entry { value: n.to_string(), label: n.to_string(), kind: "built-in".into(), file: None, bytes: 0 }).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cam {
    pub eye: V3,
    pub yaw: f64,
    pub pitch: f64,
    pub fov: f64,
    /// the camera banked to the right (a spot's; radians)
    pub roll: f64,
}

impl Cam {
    pub fn f(&self) -> V3 {
        forward(self.yaw, self.pitch)
    }
    pub fn basis(&self) -> (V3, V3, V3) {
        let f = self.f();
        let r = norm(cross(f, [0.0, 1.0, 0.0]));
        let r = if len(r) < 0.5 { [self.yaw.cos(), 0.0, self.yaw.sin()] } else { r };
        let u = cross(r, f);
        if self.roll == 0.0 {
            return (r, u, f);
        }
        let (s, c) = self.roll.sin_cos();
        (sub(mul(r, c), mul(u, s)), add(mul(u, c), mul(r, s)), f)
    }
    pub fn look_at(&mut self, p: V3) {
        let d = sub(p, self.eye);
        if len(d) > 1e-12 {
            let (y, pi) = angles_of(d);
            self.yaw = y;
            self.pitch = pi.clamp(-89.9 * DEG, 89.9 * DEG);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tgt {
    Obj(usize),
    Sky(usize),
    /// the orbit mode's middle (App::pin)
    Pin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Grab,
    Turn,
    Size,
    /// Ctrl+B in the edit mode: the lines bevelled, the width by the pointer (or typed), ↑ ↓ the segments
    Bevel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pivot {
    /// the middle of the bottom of the box round them all
    Foot,
    Centre,
    /// each object about its own foot
    Own,
    /// the point under the cross when the tool started
    Hit,
}

impl Pivot {
    pub fn name(self) -> &'static str {
        match self {
            Pivot::Foot => "foot",
            Pivot::Centre => "centre",
            Pivot::Own => "each its own foot",
            Pivot::Hit => "the point under the cross",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Scope {
    Objects(Vec<usize>),
    /// points of an object in the edit mode
    Points(usize, Vec<u32>),
}

/// A tool at work (G, R, S; E and Ctrl+D start a G): the meshes as they were, and what changes them.
#[derive(Clone, Debug)]
pub struct Tool {
    pub kind: Kind,
    pub scope: Scope,
    pub orig: Vec<Mesh>,
    pub pivot: Pivot,
    pub hit: Option<V3>,
    pub center: V3,
    pub own: Vec<V3>,
    pub radius: f64,
    /// a world axis (x y z), the view's (v) or a normal (n); None: free (G, S)
    pub axis: Option<char>,
    pub normal: Option<V3>,
    /// E on a curved region: each point's own way out (aligned with Scope::Points), used while the axis is the normal ('n')
    pub dirs: Option<Vec<V3>>,
    pub typed: String,
    /// where the pointer was and is (picture pixels; the arrow keys move it too)
    pub m0: (f64, f64),
    pub m: (f64, f64),
    /// R: degrees from the keys; S: steps of 10 %
    pub keys: f64,
    pub snap: bool,
    /// what it did (for the line under the picture)
    pub said: String,
    /// Ctrl+B: the lines bevelled and the segments of the strip
    pub lines: Vec<(u32, u32)>,
    pub segs: usize,
}

#[derive(Clone, Debug)]
pub struct EditState {
    pub obj: usize,
    pub mode: Mode,
    pub sel: Sel,
    pub back: (Cam, Option<Tgt>),
}

#[derive(Clone, Debug)]
struct Snap {
    objects: Vec<Object>,
    palette: Vec<Material>,
    spots: Vec<crate::demo::Spot>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Idle,
    Prompt { text: String, hist: Option<usize> },
    Note { text: String, until: Instant },
}

/// The scene list (/l or /merge with no name): the built-in models and the model library, found by typing.
pub struct Picker {
    pub q: String,
    pub at: usize,
    pub top: usize,
    /// /merge: the chosen scene's objects are added to this one
    pub merge: bool,
    /// /import: the list shows what the model libraries found (Enter imports the chosen one)
    pub import: Option<ImportPick>,
}

/// What /import found: the hits, the sources that did not answer, the words searched; and where the browsing is.
#[derive(Clone, Debug, Default)]
pub struct ImportPick {
    pub hits: Vec<crate::import::Hit>,
    pub errors: Vec<(String, String)>,
    pub words: String,
    pub browse: Browse,
}

/// /import without words browses: the sources, then a source's categories, then a category's models (Esc: a step back).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Browse {
    /// the hits of /import words
    #[default]
    Search,
    Sources,
    Categories { source: String, cats: Vec<crate::import::Cat> },
    /// the hits of one category (the categories kept for the way back)
    Models { source: String, cat: crate::import::Cat, cats: Vec<crate::import::Cat> },
}

/// The story player (a Spider Build file is open): the playhead, play / pause, the speed, the recorded camera.
pub struct Player {
    pub story: std::sync::Arc<crate::story::Story>,
    /// the playhead, ms
    pub t: f64,
    pub playing: bool,
    /// 0.5–8×
    pub speed: f64,
    /// the recorded camera drives the view (moving the camera yourself lets go; /cam takes it back)
    pub cam: bool,
    /// the camera as the story put it last (anything else: the user moved it)
    last_cam: Option<Cam>,
    /// the construction step the objects show, and whether the story moves them (then every frame is a new pose)
    shown: Option<usize>,
}

/// What a background job (the network) brings back.
pub enum Job {
    Catalogue(Result<(Vec<Entry>, &'static str), String>),
    /// a library model of the store fetched (its id): then it is the brush
    Fetched { id: String, result: Result<(), String> },
    Scene { merge: bool, result: Result<Scene, String> },
    /// /area: a piece of the world made into a model (and what to say about it)
    Area(Result<(Scene, String), String>),
    /// /import words (or a category chosen): what the model libraries found
    ImportFound { words: String, found: crate::import::Found, browse: Browse },
    /// /import: a source's categories
    ImportCats { source: String, cats: Result<Vec<crate::import::Cat>, String> },
    /// /import: a model (or a molecule) read, to put down at the cross
    Imported(Result<crate::import::Loaded, String>),
}

/// The picture as last drawn: what the pointer finds.
/// What a window's overlays drew (the cursor, the ticks…): the layer's size (w × h), and the box drawn in (x, y, sw × sh) as RGBA,
/// transparent where nothing was drawn.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub w: usize,
    pub h: usize,
    pub x: usize,
    pub y: usize,
    pub sw: usize,
    pub sh: usize,
    pub rgba: Vec<u8>,
}

pub struct Frame {
    pub img: Image,
    pub cam: Camera,
    pub x0: usize,
}

pub const STEP_KEYS: &str = "wasdrf";
/// The rows of the material panel (P).
pub const PROPS: [&str; 7] = ["metal", "rough", "alpha", "emit", "soft", "thick", "curve"];

pub struct App {
    pub scene: Scene,
    pub cam: Cam,
    /// speed in the camera's frame: right, up, forward (units a second)
    pub vel: V3,
    pub unit: f64,
    pub target: Option<Tgt>,
    pub sel: Vec<usize>,
    /// the group that is entered (its path, outermost first; empty: the top of the scene): what a command takes as one
    /// (a UNIT) is seen from here, see groups.rs
    pub scope: Vec<String>,
    pub hover: Option<usize>,
    pub mouse: Option<(usize, usize)>,
    pub drag: Option<(usize, usize, bool)>,
    pub tool: Option<Tool>,
    pub edit: Option<EditState>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// every change to the scene's objects counts here (undo, redo, an edit): the window's cached picture for the pointer
    pub edits: u64,
    pub store: Store,
    pub store_open: bool,
    pub store_focus: bool,
    pub store_q: String,
    pub store_at: usize,
    pub store_top: usize,
    pub store_del: Option<(String, Instant)>,
    pub brush: Option<String>,
    /// the model /import put down last: the brush "import:last" (M puts down another), its objects with the foot at the origin
    pub imported: Option<(Vec<Object>, Vec<Material>, String)>,
    pub preview: Option<(String, Scene)>,
    pub palette_open: bool,
    pub mat: usize,
    pub prop: usize,
    pub help: Help,
    pub help_on: bool,
    pub line: Line,
    pub hist: Vec<String>,
    pub outline: bool,
    pub zen: bool,
    pub solo: Option<usize>,
    pub frame: Option<Frame>,
    pub fps: f64,
    pub dirty: bool,
    pub quit: bool,
    pub last_key: Option<(Key, Instant)>,
    pub last_click: Option<(usize, usize, Instant)>,
    pub size: (usize, usize),
    pub started: Instant,
    pub picker: Option<Picker>,
    pub player: Option<Player>,
    /// the camera is moving: the picture is drawn without the supersampling (main.rs sets it)
    pub fast: bool,
    /// the model library's catalogue, once it came, and where from (online, offline, local)
    pub library: Option<Vec<Entry>>,
    pub library_state: String,
    /// /drive-car: the arrows drive a car on the ground (the camera sits in it)
    pub car: Option<Car>,
    /// the MCP link: tool calls from `spi3derr --mcp` (None: the port was taken, or --once)
    pub mcp: Option<Receiver<crate::mcp::Call>>,
    pub mcp_port: u16,
    /// a desktop window draws the picture itself (desk/, on the GPU): the grid leaves the picture's cells empty ('\0'),
    /// the software frame is still made (once a pixel) for the pointer, and what the overlays drew on it (the cursor, the
    /// ticks, the tools, the edit mode's points and lines) is kept in `overlay` as RGBA, transparent elsewhere
    pub gpu: bool,
    pub overlay: Option<Overlay>,
    /// the last picture for the pointer and what it was drawn for (frame_key)
    pub frame_base: Option<(u64, Image)>,
    /// a window's overlays at k × k pixels a picture pixel (sharp cursor and ticks); 1: in the picture itself
    pub over_k: usize,
    pub over_frame: Option<Frame>,
    pub over_buf: Option<Image>,
    /// Spider Paint's lens (a desktop window): the field of view across the picture's longer side (35° at the start), and
    /// the start view framed as Spider Paint frames it; off: spi3derr's own (across the shorter side, 60°)
    pub sp_lens: bool,
    /// where the picture is in the cells (x, y, w, h): a window draws its own picture there (the status line lies over its
    /// top row)
    pub pic_rect: (usize, usize, usize, usize),
    /// the starship (a star map starts as one; /vehicle starship · none)
    pub ship: Option<Ship>,
    /// the pointer between the cells (a window knows it to the pixel): cells, with a fraction; the picture for the pointer is
    /// then `pick_scale` times finer than the cells
    pub fine: Option<(f64, f64)>,
    pub pick_scale: usize,
    drag_fine: Option<(f64, f64)>,
    /// the background jobs, each with how far it is (the bottom line shows it)
    jobs: Vec<(Receiver<Job>, crate::progress::Shared)>,
    job_tick: u64,
    /// the HUD (/hud): the sticks, the round keys, the modes (off in the terminal at the start; --desk turns it on)
    pub hud: crate::hud::Hud,
    /// VV, the vector sketch (V V, /vv): its strokes, the preview, the virtual sphere
    pub vv: crate::vv_mode::Vv,
    /// /stand, . .: walking on the surface
    pub walk: Option<crate::walk::Walk>,
    /// the scene's spots, the demo and its tour
    pub spots: crate::demo::Spots,
    /// /stand: the eye stays, the view turns and zooms
    pub stand: Option<crate::demo::Stand>,
    /// 0, the orbit mode: the middle it goes round (the target is then Tgt::Pin) and its size
    pub pin: Option<(V3, f64)>,
    /// the first . of `. .` turned something (the second takes that back)
    dot_turned: bool,
    /// G G: the gizmo on a model
    pub gg: Option<crate::gizmo::Gg>,
    /// which gizmo G G puts on: the free one (\ or ű switches), or the one standing on the surface
    pub gg_free: bool,
    /// when G put the gizmo on (a second G soon after: the free move)
    pub g_at: Option<Instant>,
    /// Y Y: the blade (a katana on the surface; . cuts)
    pub blade: Option<crate::blade::Blade>,
}

/// Spider Paint's speed of a level (index.html pace): 1, 2.7, 5.6, 10.6 … for levels 1, 2, 3, 4 (the sign kept).
pub fn pace(l: f64) -> f64 {
    l.signum() * (1.7f64.powf(l.abs()) - 1.0) / 0.7
}
/// Spider Paint's target flight: rad/s a speed unit round the target (A D, R F), and the distance's change a second a unit (W S).
pub const SWING: f64 = 0.175;
pub const ZOOM: f64 = 0.09;

pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' | 'ö' | 'ő' => 'o',
            'ú' | 'ü' | 'ű' => 'u',
            c => c,
        })
        .collect()
}

fn hist_file() -> Option<std::path::PathBuf> {
    std::env::var("HOME").ok().filter(|h| !h.is_empty()).map(|h| std::path::Path::new(&h).join(".spi3derr_history"))
}

impl App {
    pub fn new(scene: Scene, store: Store) -> App {
        let hist = hist_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| t.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect::<Vec<_>>()).unwrap_or_default();
        let mut a = App {
            scene,
            cam: Cam { eye: [0.0, 0.0, 5.0], yaw: 0.0, pitch: 0.0, fov: 60.0 * DEG, roll: 0.0 },
            vel: [0.0; 3],
            unit: 0.1,
            target: None,
            sel: vec![],
            scope: vec![],
            hover: None,
            mouse: None,
            drag: None,
            tool: None,
            edit: None,
            undo: vec![],
            edits: 0,
            redo: vec![],
            store,
            store_open: false,
            store_focus: false,
            store_q: String::new(),
            store_at: 0,
            store_top: 0,
            store_del: None,
            brush: None,
            imported: None,
            preview: None,
            palette_open: false,
            mat: 0,
            prop: 0,
            help: Help::new(),
            help_on: false,
            line: Line::Idle,
            hist,
            outline: false, // (as spider-paint's picture: no edge lines; /outline puts them on)
            zen: false,
            solo: None,
            frame: None,
            fps: 0.0,
            dirty: true,
            quit: false,
            last_key: None,
            last_click: None,
            size: (100, 30),
            started: Instant::now(),
            picker: None,
            player: None,
            fast: false,
            library: None,
            library_state: String::new(),
            car: None,
            mcp: None,
            mcp_port: 0,
            gpu: false,
            overlay: None,
            frame_base: None,
            over_k: 1,
            over_frame: None,
            over_buf: None,
            sp_lens: false,
            pic_rect: (0, 0, 0, 0),
            ship: None,
            fine: None,
            pick_scale: 1,
            drag_fine: None,
            jobs: vec![],
            job_tick: 0,
            hud: Default::default(),
            vv: Default::default(),
            blade: None,
            gg: None,
            gg_free: false,
            g_at: None,
            walk: None,
            spots: Default::default(),
            stand: None,
            pin: None,
            dot_turned: false,
        };
        a.mat = a.scene.palette.iter().position(|m| m.name == "wood").unwrap_or(0);
        if let Some(e) = a.scene.edges {
            a.outline = e;
        }
        a.ship = a.scene.sky.as_ref().map(|_| Ship::new());
        a.spots_read();
        a.fit();
        if a.scene.story.is_some() {
            // (a story from the command line: the player starts as with /l)
            let s = a.scene.clone();
            a.set_scene(s);
        }
        a
    }

    // ---- the camera

    /// The start view: the whole scene from the upper left front (a sky: its own start eye).
    pub fn fit(&mut self) {
        self.vel = [0.0; 3];
        self.target = None;
        if let Some(sky) = &self.scene.sky {
            self.cam = Cam { eye: sky.eye, yaw: sky.yaw, pitch: sky.pitch, fov: 60.0 * DEG, roll: 0.0 };
            let mut d: Vec<f64> = sky.points.iter().filter(|p| !p.name.is_empty()).map(|p| len(sub(p.at, sky.eye))).collect();
            d.sort_by(|a, b| a.partial_cmp(b).unwrap());
            self.unit = d.get(d.len() / 2).copied().unwrap_or(1.0).max(1e-6) * 0.02;
            return;
        }
        let b = self.scene.bounds();
        let r = b.radius.max(0.05);
        self.unit = r * 0.05;
        // Spider Paint: the eye r × 1.25 / sin(17.5°) away (engine makeCamera), backed off by the picture's long side / short
        // side (the drawing covers the stage), its 35° lens across the longer side; the file's own camera when it has one
        let cover = self.picture_aspect().max(1.0 / self.picture_aspect());
        let lens = 35.0 * DEG;
        // (spi3derr's own lens shows as much across the short side: the same framing at the distance that gives it)
        let own = |d: f64| d * (lens / 2.0).tan() / (30.0 * DEG).tan();
        let frame = |r: f64| r * 1.25 / (lens / 2.0).sin();
        let (center, sp_dist, dir_eye) = match self.scene.cam {
            Some(c) => (c.center, c.dist.unwrap_or_else(|| frame(c.radius)), c.eye(1.0)),
            // (spider-paint's start: from the upper right front)
            None => {
                let c = crate::scene::SceneCam { center: b.center, dist: None, radius: r, yaw: crate::scene::SceneCam::START.0, pitch: crate::scene::SceneCam::START.1 };
                (b.center, frame(r), c.eye(1.0))
            }
        };
        let dir = norm(sub(dir_eye, center));
        let (dist, fov) = if self.sp_lens {
            (sp_dist * cover, lens)
        } else if self.scene.cam.is_some() {
            (own(sp_dist), 60.0 * DEG)
        } else {
            (r / (30.0 * DEG).tan() * 0.85, 60.0 * DEG)
        };
        self.cam = Cam { eye: add(center, mul(dir, dist)), yaw: 0.0, pitch: 0.0, fov, roll: 0.0 };
        self.cam.look_at(center);
    }

    /// The picture's width / height (in square pixels), as the last frame was drawn (1.6 before the first).
    pub fn picture_aspect(&self) -> f64 {
        let (c, r) = self.size;
        if c < 10 || r < 3 {
            return 1.6;
        }
        let sw = self.store_width(c);
        let ph = self.picture_rows(r);
        (c - sw) as f64 / (ph.max(1) * 2) as f64
    }

    /// Is the bottom line shown? Only while it has something: the Enter box, a note, the help's keys, the scene list.
    pub fn bottom_shown(&self) -> bool {
        self.help_on || self.picker.is_some() || !self.jobs.is_empty() || matches!(&self.line, Line::Prompt { .. }) || matches!(&self.line, Line::Note { until, .. } if *until > Instant::now())
    }

    /// The picture's rows: all of them; the status line lies over its top row, the bottom line (when shown) over its last, so
    /// the picture keeps its size when a note comes and goes.
    pub fn picture_rows(&self, rows: usize) -> usize {
        rows
    }

    /// The field of view across the picture's shorter side (`w` × `h`), whichever way the lens is counted.
    pub fn lens(&self, w: f64, h: f64) -> f64 {
        if self.sp_lens {
            2.0 * ((self.cam.fov / 2.0).tan() * w.min(h) / w.max(h).max(1e-9)).atan()
        } else {
            self.cam.fov
        }
    }

    pub fn tgt_pos(&self, t: Tgt) -> Option<V3> {
        match t {
            Tgt::Obj(i) => self.unit_bounds(i).map(|b| b.center),
            Tgt::Sky(i) => self.scene.sky.as_ref().and_then(|s| s.points.get(i)).map(|p| p.at),
            Tgt::Pin => self.pin.map(|p| p.0),
        }
    }
    /// The target as a body (its middle and size) for the starship.
    pub fn tgt_body(&self, t: Tgt) -> Option<ship::Body> {
        match t {
            Tgt::Obj(i) => self.unit_bounds(i).map(|b| ship::Body { at: b.center, size: b.radius, far: false, galaxy: false }),
            Tgt::Pin => self.pin.map(|(at, size)| ship::Body { at, size, far: false, galaxy: false }),
            Tgt::Sky(i) => {
                let s = self.scene.sky.as_ref()?;
                match i.checked_sub(s.first_obj).and_then(|k| s.bodies.get(k)) {
                    Some(b) => Some(*b),
                    None => s.points.get(i).map(|p| ship::Body { at: p.at, size: 0.0, far: true, galaxy: false }),
                }
            }
        }
    }

    /// Is the camera moving by itself (flying, driving, a story playing)? The window draws again while it is.
    pub fn in_motion(&self) -> bool {
        self.vel.iter().any(|v| *v != 0.0) || self.car.as_ref().is_some_and(|c| c.moving()) || self.ship.as_ref().is_some_and(|s| s.moving()) || self.playing() || self.demo_moving()
    }

    pub fn tgt_name(&self, t: Tgt) -> String {
        match t {
            Tgt::Obj(i) => self.unit_name(i),
            Tgt::Sky(i) => self.scene.sky.as_ref().and_then(|s| s.points.get(i)).map(|p| if p.kind.is_empty() { p.name.clone() } else { format!("{} · {}", p.name, p.kind) }).unwrap_or_default(),
            Tgt::Pin => "orbit".into(),
        }
    }

    pub fn set_target(&mut self, t: Option<Tgt>) {
        self.target = t;
        // the starship turns towards it by itself, keeping its speed (and brakes at it)
        if let Some(sh) = self.ship.as_mut() {
            if t.is_some() {
                sh.aim();
            } else {
                sh.steer = false;
            }
            self.dirty = true;
            return;
        }
        if let Some(p) = t.and_then(|t| self.tgt_pos(t)) {
            self.cam.look_at(p);
            // too close or too far: a view that shows it
            if let Some(Tgt::Obj(i)) = t {
                let r = self.unit_bounds(i).map(|b| b.radius).unwrap_or(0.0).max(0.02);
                let d = len(sub(p, self.cam.eye));
                let want = r / (self.cam.fov / 2.0).tan() * 1.4;
                if d < r * 1.05 || d > want * 6.0 {
                    self.cam.eye = sub(p, mul(self.cam.f(), want));
                }
            }
        }
        self.dirty = true;
    }

    /// One turn of the program's loop, in the terminal and in the window: what arrived in the background, the time since
    /// `last`, a note that has run out.
    pub fn step(&mut self, last: &mut Instant) {
        self.poll();
        let now = Instant::now();
        let dt = (now - *last).as_secs_f64().min(0.1);
        *last = now;
        if self.tick(dt) {
            self.dirty = true;
            if self.tool.is_some() {
                self.apply_tool();
            }
        }
        if let Line::Note { until, .. } = self.line {
            if until <= now {
                self.line = Line::Idle;
                self.dirty = true;
            }
        }
    }
    /// Time passes: the camera flies with its speed (round the target when there is one).
    pub fn tick(&mut self, dt: f64) -> bool {
        let hud = self.hud_tick(dt);
        let demo = self.demo_tick(dt);
        // (between two spots the camera is on its way: nothing else moves it)
        let world = !self.gliding() && self.tick_world(dt);
        self.demo_hold();
        world || hud || demo
    }

    fn tick_world(&mut self, dt: f64) -> bool {
        if self.walk.is_some() && self.car.is_none() {
            let story = self.story_tick(dt);
            return self.walk_tick(dt) || story;
        }
        if self.ship.is_some() && self.car.is_none() && self.player.is_none() {
            let target = self.target.and_then(|t| self.tgt_body(t));
            let empty = vec![];
            let bodies = self.scene.sky.as_ref().map(|s| &s.bodies).unwrap_or(&empty);
            let sh = self.ship.as_mut().unwrap();
            let was = sh.moving();
            let (eye, yaw, pitch, keep) = sh.step(dt, self.cam.eye, self.cam.yaw, self.cam.pitch, &ship::Ctx { bodies, target });
            self.cam.eye = eye;
            self.cam.yaw = yaw;
            self.cam.pitch = pitch.clamp(-89.9 * DEG, 89.9 * DEG);
            let now = sh.moving();
            if !keep {
                self.target = None;
                self.note("the target is behind: free flight");
            }
            return was || now;
        }
        if let Some(c) = self.car.as_mut() {
            let was = c.moving();
            c.step(dt);
            self.cam.eye = c.eye();
            self.cam.yaw = c.heading;
            self.cam.pitch = car::PITCH;
            let kmh = c.kmh().round();
            let gauge = format!("🚗 {kmh:.0} km/h{}", if c.throttle < 0.0 && c.v <= 0.05 { " · reverse" } else { "" });
            let show = match &self.line {
                Line::Idle => kmh != 0.0,
                Line::Note { text, .. } => text.starts_with('🚗') && *text != gauge,
                _ => false,
            };
            if show {
                self.note(gauge);
            }
            return was || self.story_tick(dt);
        }
        let story = self.story_tick(dt);
        let moving = self.vel.iter().any(|v| *v != 0.0);
        if story && !moving && self.target.is_none() {
            return true;
        }
        if !moving {
            if let Some(t) = self.target.and_then(|t| self.tgt_pos(t)) {
                // (the target moved: keep looking at it)
                let before = (self.cam.yaw, self.cam.pitch);
                self.cam.look_at(t);
                return before != (self.cam.yaw, self.cam.pitch);
            }
            return false;
        }
        let (r, u, f) = self.cam.basis();
        let lv = self.levels();
        if let Some(t) = self.target.and_then(|t| self.tgt_pos(t)) {
            // Spider Paint's target flight: A D / R F swing round it at SWING rad/s a speed unit (so as fast near as far),
            // W S change the distance by ZOOM of it a second a speed unit
            let d0 = len(sub(t, self.cam.eye)).max(1e-9);
            let side = add(mul(r, pace(lv[0]) * SWING * d0 * dt), mul(u, pace(lv[1]) * SWING * d0 * dt));
            let mut e = add(self.cam.eye, side);
            e = add(t, mul(norm(sub(e, t)), d0)); // (round it: the distance stays)
            let d1 = (d0 * (-pace(lv[2]) * ZOOM * dt).exp()).max(self.unit * 0.2);
            self.cam.eye = add(t, mul(norm(sub(e, t)), d1));
            self.cam.look_at(t);
        } else {
            let v = self.flight();
            self.cam.eye = add(self.cam.eye, mul(add(add(mul(r, v[0]), mul(u, v[1])), mul(f, v[2])), dt));
        }
        true
    }

    /// The speed levels of the free flight / the target swing (W S, A D, R F presses): [side, up, forward].
    pub fn levels(&self) -> V3 {
        let u = self.unit.max(1e-12);
        [self.vel[0] / u, self.vel[1] / u, self.vel[2] / u]
    }

    /// The free flight's velocity, units a second [side, up, forward]: Spider Paint's levels, pace(level) × the unit, the same
    /// on every axis (a level more is 1.7 times faster, not one unit more).
    pub fn flight(&self) -> V3 {
        let l = self.levels();
        [pace(l[0]) * self.unit, pace(l[1]) * self.unit, pace(l[2]) * self.unit]
    }

    /// Arrow keys / a drag: the view turns (round the target when there is one).
    pub fn turn(&mut self, dyaw: f64, dpitch: f64) {
        if let Some(sh) = self.ship.as_mut() {
            sh.steer = false; // (the hand takes the helm)
        }
        if let Some(t) = self.target.filter(|_| self.ship.is_none()).and_then(|t| self.tgt_pos(t)) {
            let d = len(sub(t, self.cam.eye));
            self.cam.yaw += dyaw;
            self.cam.pitch = (self.cam.pitch + dpitch).clamp(-89.9 * DEG, 89.9 * DEG);
            self.cam.eye = sub(t, mul(self.cam.f(), d));
        } else {
            self.cam.yaw += dyaw;
            self.cam.pitch = (self.cam.pitch + dpitch).clamp(-89.9 * DEG, 89.9 * DEG);
        }
        self.dirty = true;
    }

    fn dolly(&mut self, k: f64) {
        let f = self.cam.f();
        let d = match self.target.and_then(|t| self.tgt_pos(t)) {
            Some(t) => len(sub(t, self.cam.eye)),
            None => self.aim_hit().map(|h| len(sub(h.2, self.cam.eye))).unwrap_or(self.unit * 20.0),
        };
        self.cam.eye = add(self.cam.eye, mul(f, d * k));
        self.dirty = true;
    }

    // ---- what the pointer finds

    /// The picture cell the tools aim at: the pointer, or the middle of the picture before the mouse moved.
    pub fn aim_px(&self) -> Option<(usize, usize)> {
        let fr = self.frame.as_ref()?;
        let (w, h) = (fr.img.w, fr.img.h);
        let s = if self.gpu { self.pick_scale.max(1) } else { 1 };
        // a window: the pointer to the pixel (fine), the picture s times finer than the cells
        if let (Some((fx, fy)), Some(_)) = (self.fine.filter(|_| self.gpu), self.mouse) {
            let (px, py) = ((fx - fr.x0 as f64) * s as f64, fy * 2.0 * s as f64);
            if px >= 0.0 && py >= 0.0 && (px as usize) < w && (py as usize) < h {
                return Some((px as usize, py as usize));
            }
            return Some((w / 2, (h / 4) * 2));
        }
        match self.mouse {
            Some((x, y)) if x >= fr.x0 && (x - fr.x0) * s < w && y * 2 * s < h => Some(((x - fr.x0) * s + s / 2, y * 2 * s + s / 2)),
            _ => Some((w / 2, (h / 4) * 2)),
        }
    }

    /// (object or sky id, face, the point) under a picture pixel; ids: 0… objects, -2 - k the sky's points.
    pub fn hit_at(&self, px: usize, py: usize) -> Option<(i32, i32, V3)> {
        let fr = self.frame.as_ref()?;
        let img = &fr.img;
        for y in [py, py + 1] {
            if px >= img.w || y >= img.h {
                continue;
            }
            let k = y * img.w + px;
            if img.obj[k] == -1 {
                continue;
            }
            let ray = fr.cam.ray(px as f64 + 0.5, y as f64 + 0.5);
            let z = img.depth[k] as f64;
            let p = if z.is_finite() { add(fr.cam.eye, mul(ray, z / dot(ray, fr.cam.f).max(1e-9))) } else { add(fr.cam.eye, ray) };
            return Some((img.obj[k], img.face[k], p));
        }
        None
    }
    pub fn aim_hit(&self) -> Option<(i32, i32, V3)> {
        let (x, y) = self.aim_px()?;
        self.hit_at(x, y)
    }
    pub fn aim_obj(&self) -> Option<usize> {
        self.aim_hit().and_then(|h| if h.0 >= 0 { Some(h.0 as usize) } else { None }).filter(|&i| i < self.scene.objects.len())
    }
    pub fn aim_tgt(&self) -> Option<Tgt> {
        let h = self.aim_hit()?;
        if h.0 >= 0 {
            Some(Tgt::Obj(h.0 as usize))
        } else if h.0 <= -2 {
            Some(Tgt::Sky((-2 - h.0) as usize))
        } else {
            None
        }
    }
    /// The objects a tool works on: the selection, else the one under the cross, else the target (each with its group).
    pub fn subjects(&self) -> Vec<usize> {
        // (a group is one: whatever names a member names its whole unit, seen from the entered group)
        if !self.sel.is_empty() {
            return self.units_of(&self.sel);
        }
        if let Some(i) = self.aim_obj().filter(|&i| self.in_scope(i)) {
            return self.unit_of(i);
        }
        if let Some(Tgt::Obj(i)) = self.target {
            return self.unit_of(i);
        }
        vec![]
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.line = Line::Note { text: s.into(), until: Instant::now() + std::time::Duration::from_millis(4500) };
        self.dirty = true;
    }

    // ---- undo

    fn snap(&self) -> Snap {
        Snap { objects: self.scene.objects.clone(), palette: self.scene.palette.clone(), spots: self.spots.list.clone() }
    }
    pub fn push_undo(&mut self) {
        self.edits += 1;
        self.undo.push(self.snap());
        if self.undo.len() > 64 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }
    pub(crate) fn undo_is_empty(&self) -> bool {
        self.undo.is_empty()
    }
    /// The last undo step dropped (it changed nothing).
    pub(crate) fn drop_undo(&mut self) {
        self.undo.pop();
    }
    fn restore(&mut self, s: Snap) {
        // (the gizmo's foot and up, VV's height handle belong to the model as it was)
        self.gg = None;
        self.vv.mark = None;
        self.scene.objects = s.objects;
        self.scene.palette = s.palette;
        if self.spots.list != s.spots {
            self.spots_set(s.spots);
        }
        self.mat = self.mat.min(self.scene.palette.len().saturating_sub(1));
        self.after_change();
    }
    pub fn undo(&mut self) {
        self.edits += 1;
        if self.tool.is_some() {
            return self.cancel_tool();
        }
        match self.undo.pop() {
            Some(s) => {
                self.redo.push(self.snap());
                self.restore(s);
                self.note(format!("undo ({} more)", self.undo.len()));
            }
            None => self.note("nothing to undo"),
        }
    }
    pub fn redo(&mut self) {
        self.edits += 1;
        match self.redo.pop() {
            Some(s) => {
                self.undo.push(self.snap());
                self.restore(s);
                self.note(format!("redo ({} more)", self.redo.len()));
            }
            None => self.note("nothing to redo"),
        }
    }
    /// Indices that point past the objects go (after an undo, a delete).
    pub(crate) fn after_change(&mut self) {
        let n = self.scene.objects.len();
        self.sel.retain(|&i| i < n);
        if matches!(self.target, Some(Tgt::Obj(i)) if i >= n) {
            self.target = None;
        }
        if self.hover.is_some_and(|i| i >= n) {
            self.hover = None;
        }
        if self.solo.is_some_and(|i| i >= n) {
            self.solo = None;
        }
        if let Some(e) = &mut self.edit {
            if e.obj >= n {
                self.edit = None;
            } else {
                let m = &self.scene.objects[e.obj].mesh;
                let (np, nf) = (m.positions.len() as u32, m.faces.len());
                e.sel.points.retain(|&p| p < np);
                e.sel.lines.retain(|l| l.1 < np);
                e.sel.faces.retain(|&f| f < nf);
            }
        }
        self.heal_scope();
        self.dirty = true;
    }
    fn removed(&mut self, gone: &[usize]) {
        let shift = |i: usize| i - gone.iter().filter(|&&g| g < i).count();
        self.sel = self.sel.iter().filter(|i| !gone.contains(i)).map(|&i| shift(i)).collect();
        self.target = match self.target {
            Some(Tgt::Obj(i)) if gone.contains(&i) => None,
            Some(Tgt::Obj(i)) => Some(Tgt::Obj(shift(i))),
            t => t,
        };
        self.hover = None;
        self.solo = self.solo.filter(|i| !gone.contains(i)).map(shift);
        if self.vv.mark.as_ref().is_some_and(|m| gone.contains(&m.obj)) {
            self.vv.mark = None;
        } else if let Some(m) = self.vv.mark.as_mut() {
            m.obj = shift(m.obj);
        }
        if self.gg.as_ref().is_some_and(|g| g.objs.iter().any(|i| gone.contains(i))) {
            self.gg = None;
        } else if let Some(g) = self.gg.as_mut() {
            g.obj = shift(g.obj);
            g.objs = g.objs.iter().map(|&i| shift(i)).collect();
        }
        self.after_change();
    }

    // ---- objects outside the edit mode

    /// The locked one among these objects, if any (and says so).
    pub(crate) fn locked_note(&mut self, objs: &[usize]) -> bool {
        if let Some(&i) = objs.iter().find(|&&i| self.scene.objects.get(i).is_some_and(|o| o.locked())) {
            let n = self.scene.objects[i].name.clone();
            self.note(format!("{n} is locked (/unlock frees it)"));
            return true;
        }
        false
    }

    /// /lock, /unlock: the target or the object under the cross.
    fn lock_command(&mut self, on: bool) {
        let i = match self.target {
            Some(Tgt::Obj(i)) => Some(i),
            _ => self.aim_obj(),
        };
        let Some(i) = i else { return self.note(if on { "/lock: target a model, or put the cross on it" } else { "/unlock: target a model, or put the cross on it" }) };
        self.push_undo();
        for k in self.unit_of(i) {
            self.scene.objects[k].set_locked(on);
        }
        let n = self.unit_name(i);
        self.note(if on { format!("{n} locked: it cannot be deleted, moved or edited (only painted) · /unlock frees it") } else { format!("{n} unlocked") });
    }

    pub fn delete(&mut self) {
        let mut subj = self.subjects();
        if subj.is_empty() {
            return self.note("nothing under the cross");
        }
        if self.locked_note(&subj) {
            return;
        }
        self.push_undo();
        subj.sort_unstable();
        subj.dedup();
        let names: Vec<String> = subj.iter().map(|&i| self.scene.objects[i].name.clone()).collect();
        for &i in subj.iter().rev() {
            self.scene.objects.remove(i);
        }
        self.removed(&subj);
        self.note(format!("deleted {}", names.join(", ")));
    }

    pub fn duplicate(&mut self) {
        let subj = self.subjects();
        if subj.is_empty() {
            return self.note("nothing under the cross to copy");
        }
        self.push_undo();
        let fresh = self.copy_objs(&subj);
        self.sel = fresh.clone();
        self.start_tool_on(Kind::Grab, Scope::Objects(fresh), false);
        if let Some(t) = &mut self.tool {
            t.said = "copy".into();
        }
    }

    /// M: the brush (a model of the store, or a cube of the current material) put down at the cross: standing on the
    /// face under it, or in front of the camera over empty space.
    pub fn put_brush(&mut self) {
        let (mut objs, pal) = match &self.brush {
            Some(id) if id == "import:last" => match &self.imported {
                Some((o, p, _)) => (o.clone(), p.clone()),
                None => return self.note("nothing imported yet: /import chair"),
            },
            Some(id) => match self.store.load(&id.clone()) {
                Ok(x) => x,
                Err(e) => return self.note(e),
            },
            None => {
                let m = &self.scene.palette[self.mat];
                let r = (self.scene.bounds().radius * 0.08).clamp(0.05, 1.0);
                let s = if self.scene.objects.is_empty() { 1.0 } else { (r * 10.0).round().max(1.0) / 10.0 };
                (vec![Object::new("prism", Mesh::cube([s; 3], [0.0, s / 2.0, 0.0], &m.name, &m.color))], vec![])
            }
        };
        for m in pal {
            if self.scene.material(&m.name).is_none() {
                self.scene.palette.push(m);
            }
        }
        let (at, up) = self.drop_point();
        self.push_undo();
        let names = self.put_objects(&mut objs, at, up);
        self.note(format!("put down {} (G moves it, R turns it, U takes it back)", names.join(", ")));
    }

    /// Objects (their foot at the origin) put down at `at`, their up turned to `up`, with fresh names (a group of them gets a
    /// fresh group name, its members follow it); they become the selection. Their names.
    fn put_objects(&mut self, objs: &mut [Object], at: V3, up: V3) -> Vec<String> {
        let mut names = vec![];
        let first = self.scene.objects.len();
        // every group of the model gets a fresh name (its members follow it), and the model lands in the entered group
        let mut renamed: Vec<(String, String)> = vec![];
        for o in objs.iter_mut() {
            o.mesh = edit::place(&o.mesh, at, up);
            let mut path = self.scope.clone();
            for g in crate::groups::path(o.group()) {
                let ng = match renamed.iter().find(|(a, _)| a == &g) {
                    Some((_, b)) => b.clone(),
                    None => {
                        let ng = self.fresh_group_name(&g, &renamed.iter().map(|(_, b)| b.clone()).collect::<Vec<_>>());
                        renamed.push((g.clone(), ng.clone()));
                        ng
                    }
                };
                if let Some(rest) = o.name.strip_prefix(&format!("{g}.")) {
                    o.name = format!("{ng}.{rest}");
                }
                path.push(ng);
            }
            o.set_group(crate::groups::join(&path));
            o.name = self.scene.fresh_name(&o.name);
            names.push(o.name.clone());
            self.scene.objects.push(o.clone());
        }
        self.sel = (first..self.scene.objects.len()).collect();
        names
    }

    /// Where M would put a thing down: the face under the cross (and its normal), or in front of the camera.
    pub(crate) fn drop_point(&self) -> (V3, V3) {
        match self.aim_hit() {
            Some((o, f, p)) if o >= 0 => {
                let n = self.scene.objects.get(o as usize).and_then(|ob| ob.shown().faces.get(f as usize).map(|fc| crate::mesh::newell(&ob.shown().face_points(fc)))).unwrap_or([0.0, 1.0, 0.0]);
                // (an open shell seen from behind: the side facing the eye)
                let n = if dot(n, sub(self.cam.eye, p)) < 0.0 { mul(n, -1.0) } else { n };
                (p, n)
            }
            _ => {
                let (x, y) = self.aim_px().unwrap_or((0, 0));
                let ray = self.frame.as_ref().map(|f| f.cam.ray(x as f64 + 0.5, y as f64 + 0.5)).unwrap_or(self.cam.f());
                let d = self.target.and_then(|t| self.tgt_pos(t)).map(|t| len(sub(t, self.cam.eye))).unwrap_or(self.unit * 40.0);
                (add(self.cam.eye, mul(ray, d)), [0.0, 1.0, 0.0])
            }
        }
    }

    // ---- /import: free models, model files, molecules (src/import)

    pub fn import_command(&mut self, arg: &str) {
        let a = crate::import::parse_args(arg);
        let fetch = crate::import::curl_fetch();
        if let Some(u) = a.url.clone() {
            return self.spawn(format!("importing {u}"), move || Job::Imported(crate::import::load(&fetch, &crate::import::Ref::Url(u), 1.0, None)));
        }
        if let Some(id) = a.pdb.clone() {
            return self.spawn(format!("importing pdb:{id}"), move || Job::Imported(crate::import::load(&fetch, &crate::import::Ref::Pdb(id), 1.0, None)));
        }
        if a.query.is_empty() {
            // no words: browse: a source's categories (--source), or the sources first
            if let Some(src) = a.source.clone() {
                return self.import_browse_source(src);
            }
            self.picker = Some(Picker { q: String::new(), at: 0, top: 0, merge: false, import: Some(ImportPick { browse: Browse::Sources, ..Default::default() }) });
            return;
        }
        let words = arg.trim().to_string();
        self.spawn(format!("/import {words}"), move || Job::ImportFound { found: crate::import::search(&fetch, &a.query, a.max, a.source.as_deref(), 60), words, browse: Browse::Search });
    }

    /// /import browsing: the chosen source's categories (read off the drawing thread).
    fn import_browse_source(&mut self, source: String) {
        let fetch = crate::import::curl_fetch();
        let what = format!("/import: the categories of {source}");
        self.spawn(what, move || Job::ImportCats { cats: crate::import::categories(&fetch, &source), source });
    }

    /// /import browsing: the models of a category.
    fn import_browse_category(&mut self, source: String, cat: crate::import::Cat, cats: Vec<crate::import::Cat>) {
        let fetch = crate::import::curl_fetch();
        let what = format!("/import: {} · {}", source, cat.name);
        self.spawn(what, move || Job::ImportFound { found: crate::import::in_category(&fetch, &source, &cat.id), words: format!("{source} · {}", cat.name), browse: Browse::Models { source, cat, cats } });
    }

    /// The browsing list at a level (the sources, the categories): opened fresh, the cursor on `at`.
    fn import_level(&mut self, browse: Browse, at: usize) {
        self.picker = Some(Picker { q: String::new(), at, top: 0, merge: false, import: Some(ImportPick { browse, ..Default::default() }) });
    }

    /// A model read by /import: put down at the cross like the brush (it stands on the face under it), selected; it becomes
    /// the brush (M puts down another). A molecule is added where it stands (its foot at the origin).
    pub fn take_import(&mut self, l: crate::import::Loaded) {
        let palette = l.molecule.as_ref().map(|m| m.palette.clone()).unwrap_or_else(|| l.palette.clone());
        for m in &palette {
            if self.scene.material(&m.name).is_none() {
                self.scene.palette.push(m.clone());
            }
        }
        let base = l.name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' }).collect::<String>();
        let licence = l.asset.get("license").str().unwrap_or("").to_string();
        if let Some(m) = &l.molecule {
            self.push_undo();
            let first = self.scene.objects.len();
            let mut objs = crate::import::objects(&l, &base, [0.0; 3], 0.0);
            for o in objs.iter_mut() {
                o.name = self.scene.fresh_name(&o.name);
            }
            self.scene.objects.extend(objs);
            self.sel = (first..self.scene.objects.len()).collect();
            self.dirty = true;
            return self.note(format!("{}: {} atoms, {} stated + {} inferred bonds · {} · /fit", l.name, m.atoms, m.stated, m.inferred, if m.title.is_empty() { "PDB".into() } else { m.title.clone() }));
        }
        let mut objs = crate::import::objects(&l, &base, [0.0; 3], 0.0);
        self.imported = Some((objs.clone(), palette.clone(), l.name.clone()));
        let (at, up) = self.drop_point();
        self.push_undo();
        let names = self.put_objects(&mut objs, at, up);
        self.brush = Some("import:last".into());
        self.dirty = true;
        let s = &l.stats;
        let note = l.notes.first().map(|n| format!(" · {n}")).unwrap_or_default();
        self.note(format!("{}: {} part{}, {} triangles, {:.2} × {:.2} × {:.2} · {licence} · G moves it, M puts down another, U takes it back{note}", names.first().cloned().unwrap_or_default(), s.parts, if s.parts == 1 { "" } else { "s" }, s.triangles, s.size[0], s.size[1], s.size[2]));
    }

    /// K: the selection (or the object under the cross) kept in the store.
    pub fn keep(&mut self, name: Option<String>, tags: Vec<String>) {
        let subj = self.subjects();
        if subj.is_empty() {
            return self.note("nothing to keep: put the cross on an object (or select some with B)");
        }
        let objs: Vec<Object> = subj.iter().map(|&i| self.scene.objects[i].clone()).collect();
        let name = name.unwrap_or_else(|| objs[0].name.clone());
        let pal = self.scene.palette.clone();
        match self.store.add(&objs, &pal, &name, &tags) {
            Ok((id, true)) => {
                let n = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
                self.note(format!("kept in the store as \"{n}\" ({}){}", self.store.dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "this run only".into()), if self.store_open { "" } else { " · 7 opens it" }));
            }
            Ok((id, false)) => {
                let n = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
                self.note(format!("already in the store as \"{n}\""));
            }
            Err(e) => self.note(format!("not kept: {e}")),
        }
        if let Some(w) = self.store.warn.take() {
            self.note(format!("the store's index could not be written: {w}"));
        }
    }

    pub fn toggle_ghost(&mut self, all: bool) {
        if all {
            for o in &mut self.scene.objects {
                o.ghost = false;
            }
            self.dirty = true;
            return self.note("every object is back");
        }
        let subj = self.subjects();
        let Some(&first) = subj.first() else { return self.note("nothing under the cross") };
        let on = !self.scene.objects[first].ghost;
        for &i in &subj {
            self.scene.objects[i].ghost = on;
        }
        self.dirty = true;
        self.note(if on { "see-through: the pointer goes through it (O again, Shift+O: all back)" } else { "solid again" });
    }

    pub fn paint(&mut self, whole: bool) {
        let Some((o, f, _)) = self.aim_hit() else { return };
        if o < 0 {
            return;
        }
        let m = self.scene.palette[self.mat].clone();
        let f = self.cage_hit(o as usize, f);
        self.push_undo();
        let ob = &mut self.scene.objects[o as usize];
        for (k, fc) in ob.mesh.faces.iter_mut().enumerate() {
            if whole || k as i32 == f {
                fc.mat = Some(m.name.clone());
                fc.color = Some(m.color.clone());
            }
        }
        // (a rod, a ball: the edge or the point it is)
        let none = m.name == crate::thick::NONE;
        let ne = ob.mesh.edges.len();
        let it = |k: usize, had: bool| (whole && had && !none) || -2 - k as i32 == f;
        for (k, e) in ob.mesh.edges.iter_mut().enumerate().filter(|(k, e)| it(*k, e.mat.is_some())) {
            let _ = k;
            (e.mat, e.color) = (Some(m.name.clone()), None);
        }
        for (_, p) in ob.mesh.points.iter_mut().enumerate().filter(|(k, _)| it(ne + k, true)) {
            (p.mat, p.color) = (Some(m.name.clone()), None);
        }
        self.dirty = true;
    }

    /// What of the object's own mesh a seen face is (Object::cage_face); in Q the cage's face under the cross itself, so one
    /// that is not there (∅, a frame's) can be taken too.
    fn cage_hit(&self, o: usize, f: i32) -> i32 {
        let own = self.scene.objects[o].cage_face(f);
        if own >= 0 && self.edit.as_ref().is_some_and(|e| e.obj == o) {
            if let Some(c) = self.aim_px().and_then(|(x, y)| self.edit_face(x, y)) {
                return c as i32;
            }
        }
        own
    }

    /// Q: the face of the edited object under a picture pixel: of its own mesh, whatever its materials make of it.
    fn edit_face(&self, px: usize, py: usize) -> Option<usize> {
        let e = self.edit.as_ref()?;
        let o = self.scene.objects.get(e.obj)?;
        if o.solid.is_some() {
            let cam = &self.frame.as_ref()?.cam;
            return edit::face_under(&o.mesh, cam.eye, cam.ray(px as f64 + 0.5, py as f64 + 0.5));
        }
        self.hit_at(px, py).filter(|h| h.0 == e.obj as i32 && h.1 >= 0).map(|h| h.1 as usize).filter(|&f| f < o.mesh.faces.len())
    }

    /// Q with nothing picked: what is under the cross becomes the selection.
    pub(crate) fn pick_under(&mut self) {
        self.cursor_item(None);
    }

    pub fn pick_material(&mut self) {
        let Some((o, f, _)) = self.aim_hit() else { return self.note("nothing under the cross") };
        if o < 0 {
            return;
        }
        let m = &self.scene.objects[o as usize].mesh;
        let c = self.cage_hit(o as usize, f);
        let name = match usize::try_from(c) {
            Ok(k) => m.faces.get(k).and_then(|fc| fc.mat.clone()),
            Err(_) => m.edges.iter().map(|e| &e.mat).chain(m.points.iter().map(|p| &p.mat)).nth((-2 - c).max(0) as usize).cloned().flatten(),
        };
        match name.and_then(|n| self.scene.palette.iter().position(|m| m.name == n)) {
            Some(k) => {
                self.mat = k;
                let m = &self.scene.palette[k];
                let t = m.shape_text();
                self.note(format!("material: {}{}{t}", m.name, if t.is_empty() { "" } else { " · " }));
            }
            None => self.note("that face has no palette material"),
        }
    }

    // ---- tools: G R S (on objects, or on points in the edit mode)

    pub fn start_tool(&mut self, kind: Kind) {
        if self.edit.is_some() {
            self.cursor_item(None);
        }
        if let Some(e) = &self.edit {
            let m = &self.scene.objects[e.obj].mesh;
            let pts = edit::points_of(m, e.mode, &e.sel);
            if pts.is_empty() {
                return self.note("put the cross on the object, or select (1 points, 2 lines, 3 faces; A: all)");
            }
            let o = e.obj;
            return self.start_tool_on(kind, Scope::Points(o, pts), true);
        }
        let subj = self.subjects();
        if subj.is_empty() {
            return self.note("nothing under the cross (click or B selects objects)");
        }
        if self.locked_note(&subj) {
            return;
        }
        self.start_tool_on(kind, Scope::Objects(subj), true);
    }

    pub fn start_tool_on(&mut self, kind: Kind, scope: Scope, undo: bool) {
        if undo {
            self.push_undo();
        }
        let orig: Vec<Mesh> = match &scope {
            Scope::Objects(v) => v.iter().map(|&i| self.scene.objects[i].mesh.clone()).collect(),
            Scope::Points(o, _) => vec![self.scene.objects[*o].mesh.clone()],
        };
        let (b, own): (Bounds, Vec<V3>) = match &scope {
            Scope::Objects(v) => {
                let bs: Vec<Bounds> = v.iter().map(|&i| self.scene.objects[i].mesh.bounds()).collect();
                let all = bs.iter().skip(1).fold(bs[0], |a, b| Bounds::union(&a, b));
                // (each its own foot: a group turns about the foot of the whole group)
                (all, v.iter().map(|&i| self.unit_bounds(i).map(|b| b.foot()).unwrap_or(bs[0].foot())).collect())
            }
            Scope::Points(o, pts) => {
                let m = &self.scene.objects[*o].mesh;
                (Bounds::of_points(pts.iter().map(|&i| &m.positions[i as usize]).collect::<Vec<_>>().into_iter()), vec![])
            }
        };
        let objects = matches!(scope, Scope::Objects(_));
        let pivot = if objects && kind != Kind::Grab { Pivot::Foot } else { Pivot::Centre };
        let m = self.aim_px().map(|(x, y)| (x as f64 + 0.5, y as f64 + 0.5)).unwrap_or((0.0, 0.0));
        let axis = match kind {
            Kind::Turn if objects => Some('y'),
            Kind::Turn => Some('v'),
            _ => None,
        };
        let hit = self.aim_hit().filter(|h| h.0 >= 0).map(|h| h.2);
        self.tool = Some(Tool {
            kind,
            scope,
            orig,
            pivot,
            hit,
            center: b.center,
            own,
            radius: b.radius.max(self.unit * 0.5),
            axis,
            normal: None,
            dirs: None,
            typed: String::new(),
            m0: m,
            m,
            keys: 0.0,
            snap: false,
            said: String::new(),
            lines: vec![],
            segs: 1,
        });
        // a turn needs the pointer away from the pivot: started on it, the pointer's first move sets the start
        self.apply_tool();
    }

    /// The pivot of the running tool (for the tool's object k when each turns about its own foot).
    pub fn tool_pivot(&self, k: usize) -> V3 {
        let t = self.tool.as_ref().unwrap();
        let b_foot = {
            let bs: Vec<Bounds> = t.orig.iter().map(|m| m.bounds()).collect();
            match &t.scope {
                Scope::Objects(_) => bs.iter().skip(1).fold(bs[0], |a, b| Bounds::union(&a, b)).foot(),
                Scope::Points(..) => t.center,
            }
        };
        match t.pivot {
            Pivot::Foot => b_foot,
            Pivot::Centre => t.center,
            Pivot::Own => t.own.get(k).copied().unwrap_or(b_foot),
            Pivot::Hit => t.hit.unwrap_or(t.center),
        }
    }

    pub fn axis_vec(&self, c: char) -> V3 {
        match c {
            'x' => [1.0, 0.0, 0.0],
            'y' => [0.0, 1.0, 0.0],
            'z' => [0.0, 0.0, 1.0],
            'n' => self.tool.as_ref().and_then(|t| t.normal).unwrap_or([0.0, 1.0, 0.0]),
            _ => mul(self.cam.f(), -1.0),
        }
    }

    /// The tool's change, from the pointer, the keys and a typed number.
    pub fn tool_xf(&self, k: usize) -> (Xf, String) {
        let t = self.tool.as_ref().unwrap();
        let Some(fr) = self.frame.as_ref() else { return (Xf::Move([0.0; 3]), String::new()) };
        let cam = &fr.cam;
        let piv = self.tool_pivot(k);
        let typed: Option<f64> = t.typed.parse().ok();
        let ps = cam.project(piv);
        let axis_name = |c: Option<char>| match c {
            Some('v') => "the view's axis".to_string(),
            Some('n') => "the normal".to_string(),
            Some(c) => c.to_string(),
            None => "free".to_string(),
        };
        match t.kind {
            Kind::Grab => {
                let z = cam.to_view(t.center)[2].max(cam.near);
                let s = z / cam.k;
                let (dx, dy) = (t.m.0 - t.m0.0, t.m.1 - t.m0.1);
                let free = sub(mul(cam.r, dx * s), mul(cam.u, dy * s));
                let d = match t.axis {
                    Some(c) => {
                        let a = self.axis_vec(c);
                        let v = match typed {
                            Some(v) => v,
                            None => {
                                let eps = z * 0.01;
                                let q = cam.project(add(t.center, mul(a, eps)));
                                let p0 = cam.project(t.center);
                                let sd = ((q.0 - p0.0) / eps, (q.1 - p0.1) / eps);
                                let l2 = sd.0 * sd.0 + sd.1 * sd.1;
                                if l2 < 1e-12 {
                                    0.0
                                } else {
                                    (dx * sd.0 + dy * sd.1) / l2
                                }
                            }
                        };
                        mul(a, v)
                    }
                    None => match typed {
                        // a number without an axis: along the world axis the pointer moved most along (x at first)
                        Some(v) => {
                            let a = (0..3).max_by(|&i, &j| free[i].abs().partial_cmp(&free[j].abs()).unwrap()).filter(|_| len(free) > 0.0).unwrap_or(0);
                            let mut d = [0.0; 3];
                            d[a] = v;
                            d
                        }
                        None => free,
                    },
                };
                let say = format!("move {:.3} m · {}", len(d), match t.axis {
                    Some(c) => format!("along {}", axis_name(Some(c))),
                    None => format!("({:.2}, {:.2}, {:.2})", d[0], d[1], d[2]),
                });
                (Xf::Move(d), say)
            }
            Kind::Turn => {
                let c = t.axis.unwrap_or('v');
                let a = self.axis_vec(c);
                let ang = match typed {
                    Some(v) => v,
                    None => {
                        let a0 = (t.m0.1 - ps.1).atan2(t.m0.0 - ps.0);
                        let a1 = (t.m.1 - ps.1).atan2(t.m.0 - ps.0);
                        let near = ((t.m0.0 - ps.0).powi(2) + (t.m0.1 - ps.1).powi(2)).sqrt() < 2.0;
                        let mut screen = if near { 0.0 } else { -(a1 - a0) / DEG };
                        screen = (screen + 540.0).rem_euclid(360.0) - 180.0;
                        // turning the pointer round anticlockwise turns the object anticlockwise as you see it
                        let toward = dot(a, mul(cam.f, -1.0)) >= 0.0;
                        let mut deg = if toward { screen } else { -screen };
                        deg = if t.snap { (deg / 15.0).round() * 15.0 } else { deg.round() };
                        deg + t.keys
                    }
                };
                let ang = (ang + 180.0).rem_euclid(360.0) - 180.0;
                let ang = if ang == -180.0 { 180.0 } else { ang };
                (Xf::Turn(piv, a, ang * DEG), format!("turn {ang:+.0}° about {} · round {}", axis_name(Some(c)), t.pivot.name()))
            }
            Kind::Size => {
                let f = match typed {
                    Some(v) => v,
                    None => {
                        let d0 = ((t.m0.0 - ps.0).powi(2) + (t.m0.1 - ps.1).powi(2)).sqrt();
                        let d1 = ((t.m.0 - ps.0).powi(2) + (t.m.1 - ps.1).powi(2)).sqrt();
                        let base = if d0 < 2.0 { 1.0 } else { d1 / d0 };
                        let f = base * 1.1f64.powf(t.keys);
                        if t.snap {
                            (f * 10.0).round() / 10.0
                        } else {
                            (f * 100.0).round() / 100.0
                        }
                    }
                };
                let f = if f.abs() < 1e-4 { 1e-4 } else { f };
                let k3 = match t.axis {
                    Some('x') => [f, 1.0, 1.0],
                    Some('y') => [1.0, f, 1.0],
                    Some('z') => [1.0, 1.0, f],
                    _ => [f, f, f],
                };
                (Xf::Size(piv, k3), format!("size ×{f} {}· from {}", t.axis.filter(|c| "xyz".contains(*c)).map(|c| format!("along {c} ")).unwrap_or_default(), t.pivot.name()))
            }
            Kind::Bevel => (Xf::Move([0.0; 3]), t.said.clone()),
        }
    }

    pub fn apply_tool(&mut self) {
        let Some(t) = self.tool.clone() else { return };
        if self.frame.is_none() {
            return;
        }
        let mut said = String::new();
        if t.kind == Kind::Bevel {
            if let Scope::Points(o, _) = &t.scope {
                let (m, s) = self.tool_bevel(&t);
                if let Some(ob) = self.scene.objects.get_mut(*o) {
                    ob.mesh = m;
                }
                if let Some(tt) = &mut self.tool {
                    tt.said = s;
                }
            }
            return;
        }
        match &t.scope {
            Scope::Objects(v) => {
                for (k, &i) in v.iter().enumerate() {
                    let (xf, s) = self.tool_xf(k);
                    said = s;
                    let mut m = t.orig[k].clone();
                    edit::transform(&mut m, xf);
                    if let Some(o) = self.scene.objects.get_mut(i) {
                        o.mesh = m;
                    }
                }
            }
            Scope::Points(o, pts) if t.dirs.is_some() && t.axis == Some('n') && t.kind == Kind::Grab => {
                // a curved region pushed out: every point along its own normal
                let (v, s) = self.tool_push();
                said = s;
                let dirs = t.dirs.as_ref().unwrap();
                let mut m = t.orig[0].clone();
                for (k, &p) in pts.iter().enumerate() {
                    m.positions[p as usize] = add(m.positions[p as usize], mul(dirs[k], v));
                }
                if let Some(ob) = self.scene.objects.get_mut(*o) {
                    ob.mesh = m;
                }
            }
            Scope::Points(o, pts) => {
                let (xf, s) = self.tool_xf(0);
                said = s;
                let mut m = t.orig[0].clone();
                for &p in pts {
                    m.positions[p as usize] = edit::apply(xf, m.positions[p as usize]);
                }
                if let Xf::Size(_, k) = xf {
                    if k[0] * k[1] * k[2] < 0.0 && pts.len() == m.positions.len() {
                        for f in &mut m.faces {
                            f.v.reverse();
                        }
                    }
                }
                if let Some(ob) = self.scene.objects.get_mut(*o) {
                    ob.mesh = m;
                }
            }
        }
        if let Some(t) = &mut self.tool {
            t.said = said;
        }
        self.dirty = true;
    }

    /// E on a curved region: how far it is pushed: a typed number (metres), else the pointer's distance from the middle of the
    /// selection on the picture against where it started (away: out, toward: in).
    fn tool_push(&self) -> (f64, String) {
        let t = self.tool.as_ref().unwrap();
        let Some(fr) = self.frame.as_ref() else { return (0.0, String::new()) };
        let cam = &fr.cam;
        let v = match t.typed.parse::<f64>() {
            Ok(v) => v,
            Err(_) => {
                let p = cam.project(t.center);
                let z = cam.to_view(t.center)[2].max(cam.near);
                let d0 = ((t.m0.0 - p.0).powi(2) + (t.m0.1 - p.1).powi(2)).sqrt();
                let d1 = ((t.m.0 - p.0).powi(2) + (t.m.1 - p.1).powi(2)).sqrt();
                (d1 - d0) * z / cam.k
            }
        };
        (v, format!("push {v:.3} m along the normals"))
    }

    /// No selection needed in the edit mode: with nothing selected (in the mode on, or in `want`), the point, line or face
    /// under the cross becomes the selection (1: the nearest point, 2: the nearest line, 3: the face under the cross), so a
    /// tool acts on it and it stays selected after. `want`: the mode a key needs (E: faces); None: the mode that is on.
    fn cursor_item(&mut self, want: Option<Mode>) {
        let Some(e) = self.edit.clone() else { return };
        let mode = want.unwrap_or(e.mode);
        if mode == e.mode && !e.sel.is_empty(mode) {
            return;
        }
        let (Some((px, py)), Some(fr)) = (self.aim_px(), self.frame.as_ref()) else { return };
        let m = &self.scene.objects[e.obj].mesh;
        let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
        let under = self.edit_face(px, py);
        let mut sel = Sel::default();
        match mode {
            Mode::Faces => match under {
                Some(f) => sel.faces.push(f),
                None => return,
            },
            Mode::Points => {
                let pool: Vec<u32> = match under {
                    Some(f) => m.faces[f].v.clone(),
                    None => (0..m.positions.len() as u32).collect(),
                };
                let best = pool.into_iter().filter_map(|i| {
                    let (sx, sy, z) = fr.cam.project(m.positions[i as usize]);
                    (z > fr.cam.near).then(|| (((sx - x).powi(2) + (sy - y).powi(2)).sqrt(), i))
                }).min_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                match best {
                    Some((_, i)) => sel.points.push(i),
                    None => return,
                }
            }
            Mode::Lines => {
                let mut best = (f64::INFINITY, None);
                for l in edit::lines(m) {
                    let a = fr.cam.project(m.positions[l.0 as usize]);
                    let b = fr.cam.project(m.positions[l.1 as usize]);
                    if a.2 <= fr.cam.near || b.2 <= fr.cam.near {
                        continue;
                    }
                    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
                    let l2 = vx * vx + vy * vy;
                    let t = if l2 < 1e-9 { 0.0 } else { (((x - a.0) * vx + (y - a.1) * vy) / l2).clamp(0.0, 1.0) };
                    let d = ((a.0 + vx * t - x).powi(2) + (a.1 + vy * t - y).powi(2)).sqrt();
                    if d < best.0 {
                        best = (d, Some(l));
                    }
                }
                match best.1 {
                    Some(l) => sel.lines.push(l),
                    None => return,
                }
            }
        }
        let ed = self.edit.as_mut().unwrap();
        ed.mode = mode;
        ed.sel = sel;
        self.dirty = true;
    }

    /// Q: the objects that come nearer to the eye than the edited object's nearest point. They are not drawn as solids (look),
    /// only as their lines (the overlays), so nothing covers the edited object, not even a neighbour beside it.
    pub fn fore_objects(&self) -> Vec<usize> {
        let Some(e) = &self.edit else { return vec![] };
        let Some(ed) = self.scene.objects.get(e.obj) else { return vec![] };
        if ed.mesh.positions.is_empty() {
            return vec![];
        }
        let (eye, f) = (self.cam.eye, self.cam.f());
        let depth = |p: V3| dot(sub(p, eye), f);
        let near = ed.mesh.positions.iter().map(|p| depth(*p)).fold(f64::INFINITY, f64::min);
        let clip = near + ed.mesh.bounds().radius * 1e-3;
        let mut out = vec![];
        for (i, o) in self.scene.objects.iter().enumerate() {
            if i == e.obj || self.solo.is_some_and(|s| s != i) {
                continue;
            }
            if o.mesh.positions.iter().any(|p| depth(*p) < clip) {
                out.push(i);
            }
        }
        out
    }

    /// Ctrl+B at work: the original mesh bevelled by the width the pointer (or the typed number) gives.
    fn tool_bevel(&self, t: &Tool) -> (Mesh, String) {
        let orig = t.orig[0].clone();
        let typed: Option<f64> = t.typed.parse().ok();
        let w = match (typed, self.frame.as_ref()) {
            (Some(v), _) => v,
            (None, Some(fr)) => {
                let z = fr.cam.to_view(t.center)[2].max(fr.cam.near);
                let (dx, dy) = (t.m.0 - t.m0.0, t.m.1 - t.m0.1);
                (dx * dx + dy * dy).sqrt() * z / fr.cam.k
            }
            (None, None) => 0.0,
        };
        let n = t.lines.len();
        let lines = if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
        if !(w > 0.0) {
            return (orig, format!("bevel {lines} · move the pointer away (or type the width) · ↑ ↓ segments: {}", t.segs));
        }
        match bevel::bevel(&orig, &t.lines, w, t.segs) {
            Ok(r) => {
                let cut = if r.width < w - 1e-12 { " (as wide as it can be)" } else { "" };
                (r.mesh, format!("bevel {lines} · {}{cut} · {} segment{}", crate::view::metres(r.width), t.segs, if t.segs == 1 { "" } else { "s" }))
            }
            Err(e) => (orig, format!("bevel: {e}")),
        }
    }

    /// Ctrl+D in the edit mode: the selected faces (3), or the faces made only of the selected points (1) or lines (2),
    /// doubled (and a point on its own copied too), the copy moving with the pointer: a click or Enter puts it down, Esc
    /// takes it back.
    fn edit_duplicate(&mut self) {
        let Some(e) = self.edit.clone() else { return };
        if e.sel.is_empty(e.mode) {
            self.cursor_item(None);
        }
        let Some(e) = self.edit.clone() else { return };
        if e.sel.is_empty(e.mode) {
            return self.note("Ctrl+D duplicates: select points (1), lines (2) or faces (3), or put the cross on one");
        }
        let orig = self.scene.objects[e.obj].mesh.clone();
        let picked: Vec<usize> = match e.mode {
            Mode::Faces => e.sel.faces.clone(),
            _ => {
                let pts = edit::points_of(&orig, e.mode, &e.sel);
                orig.faces.iter().enumerate().filter(|(_, f)| f.v.iter().all(|v| pts.contains(v))).map(|(i, _)| i).collect()
            }
        };
        let lone: Vec<u32> = if e.mode == Mode::Faces { vec![] } else { edit::points_of(&orig, e.mode, &e.sel) };
        let mut m = orig.clone();
        let mut copy: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let mut dup = |m: &mut Mesh, i: u32| -> u32 {
            *copy.entry(i).or_insert_with(|| {
                m.positions.push(m.positions[i as usize]);
                (m.positions.len() - 1) as u32
            })
        };
        let mut new_faces = vec![];
        for &fi in &picked {
            let mut f = orig.faces[fi].clone();
            f.v = f.v.iter().map(|&v| dup(&mut m, v)).collect();
            m.faces.push(f);
            new_faces.push(m.faces.len() - 1);
        }
        for &v in &lone {
            dup(&mut m, v);
        }
        // (the rods, sharp lines and balls among them too)
        let mut els = Mesh::default();
        els.keep_elements(&orig, |i| copy.get(&i).copied());
        m.edges.extend(els.edges);
        m.points.extend(els.points);
        if copy.is_empty() {
            return self.note("Ctrl+D: nothing to duplicate");
        }
        self.push_undo();
        let mut pts: Vec<u32> = copy.values().copied().collect();
        pts.sort();
        self.scene.objects[e.obj].mesh = m;
        if let Some(ed) = self.edit.as_mut() {
            ed.sel.clear();
            if ed.mode == Mode::Faces {
                ed.sel.faces = new_faces.clone();
            } else {
                ed.mode = Mode::Points;
                ed.sel.points = pts.clone();
            }
        }
        self.start_tool_on(Kind::Grab, Scope::Points(e.obj, pts.clone()), false);
        if let Some(t) = &mut self.tool {
            t.said = "copy".into();
        }
        self.apply_tool();
        let what = if new_faces.is_empty() { format!("{} point(s)", pts.len()) } else { format!("{} face(s)", new_faces.len()) };
        self.note(format!("Ctrl+D: {what} doubled: move it, click or Enter puts it down, Esc takes it back"));
    }

    /// Ctrl+B in the edit mode: the selected lines (2), the lines between the selected points (1), the outline of the
    /// selected faces (3), or the line under the cross.
    fn start_bevel(&mut self) {
        let Some(e) = self.edit.clone() else { return };
        let m = &self.scene.objects[e.obj].mesh;
        let mut lines = edit::lines_of(m, e.mode, &e.sel);
        if lines.is_empty() {
            self.cursor_item(Some(Mode::Lines));
            if let Some(ed) = self.edit.as_ref() {
                if ed.mode == Mode::Lines {
                    lines = ed.sel.lines.clone();
                }
            }
        }
        if lines.is_empty() {
            return self.note("Ctrl+B bevels lines: select lines (2), points (1) or faces (3), or put the cross on a line");
        }
        let pts: Vec<u32> = {
            let mut p: Vec<u32> = lines.iter().flat_map(|l| [l.0, l.1]).collect();
            p.sort();
            p.dedup();
            p
        };
        self.push_undo();
        self.start_tool_on(Kind::Bevel, Scope::Points(e.obj, pts), false);
        if let Some(t) = &mut self.tool {
            t.lines = lines;
        }
        self.apply_tool();
    }

    pub fn confirm_tool(&mut self) {
        if let Some(t) = self.tool.take() {
            if t.kind == Kind::Bevel {
                // (the old indices mean nothing in the bevelled mesh)
                if let Some(ed) = self.edit.as_mut() {
                    ed.sel.clear();
                }
            }
            let s = t.said.clone();
            self.note(format!("{s} · kept (U takes it back)"));
        }
    }
    pub fn cancel_tool(&mut self) {
        if self.tool.take().is_some() {
            if let Some(s) = self.undo.pop() {
                self.restore(s);
            }
            self.note("taken back");
        }
    }

    /// The keys while a tool works; true when used.
    fn tool_key(&mut self, k: Key) -> bool {
        let Some(t) = self.tool.as_mut() else { return false };
        let kind = t.kind;
        if kind == Kind::Bevel {
            match k {
                Key::Up | Key::ShiftUp => t.segs = (t.segs + 1).min(32),
                Key::Down | Key::ShiftDown => t.segs = t.segs.saturating_sub(1).max(1),
                Key::Left | Key::ShiftLeft | Key::Right | Key::ShiftRight => {
                    let n = if matches!(k, Key::ShiftLeft | Key::ShiftRight) { 0.25 } else { 1.0 };
                    t.m.0 += if matches!(k, Key::Left | Key::ShiftLeft) { -n } else { n };
                }
                Key::Char(c @ ('x' | 'y' | 'z' | 'X' | 'Y' | 'Z' | 'v' | 'V' | 'c' | 'C')) => {
                    let _ = c;
                    return true;
                }
                _ => {}
            }
            if matches!(k, Key::Up | Key::ShiftUp | Key::Down | Key::ShiftDown | Key::Left | Key::ShiftLeft | Key::Right | Key::ShiftRight) {
                self.apply_tool();
                return true;
            }
        }
        match k {
            Key::Enter => {
                self.confirm_tool();
                return true;
            }
            Key::Esc => {
                self.cancel_tool();
                return true;
            }
            Key::Char(c @ ('x' | 'y' | 'z' | 'X' | 'Y' | 'Z' | 'v' | 'V')) => {
                let c = c.to_ascii_lowercase();
                if c == 'v' && kind != Kind::Turn {
                    return true;
                }
                t.axis = if t.axis == Some(c) {
                    if kind == Kind::Turn {
                        Some('v')
                    } else {
                        None
                    }
                } else {
                    Some(c)
                };
            }
            Key::Char('c') | Key::Char('C') if matches!(t.scope, Scope::Objects(_)) => {
                t.pivot = match t.pivot {
                    Pivot::Foot => Pivot::Centre,
                    Pivot::Centre if t.own.len() > 1 => Pivot::Own,
                    Pivot::Centre | Pivot::Own if t.hit.is_some() => Pivot::Hit,
                    _ => Pivot::Foot,
                };
            }
            Key::Char(c) if c.is_ascii_digit() || c == '.' || (c == '-' && t.typed.is_empty()) => t.typed.push(c),
            Key::Char('-') => {
                // a minus after the number: the other way
                t.typed = if t.typed.starts_with('-') { t.typed[1..].to_string() } else { format!("-{}", t.typed) };
            }
            Key::Backspace => {
                t.typed.pop();
            }
            Key::Left | Key::Right | Key::ShiftLeft | Key::ShiftRight | Key::Up | Key::Down | Key::ShiftUp | Key::ShiftDown => {
                let sign = if matches!(k, Key::Left | Key::ShiftLeft | Key::Down | Key::ShiftDown) { -1.0 } else { 1.0 };
                let shift = matches!(k, Key::ShiftLeft | Key::ShiftRight | Key::ShiftUp | Key::ShiftDown);
                let vertical = matches!(k, Key::Up | Key::Down | Key::ShiftUp | Key::ShiftDown);
                match kind {
                    Kind::Turn => t.keys += sign * if vertical { 90.0 } else if shift { 1.0 } else { 15.0 },
                    Kind::Size => t.keys += sign * if shift { 0.1 } else { 1.0 },
                    Kind::Bevel => {}
                    Kind::Grab => {
                        let n = if shift { 5.0 } else { 1.0 };
                        if vertical {
                            t.m.1 -= sign * 2.0 * n;
                        } else {
                            t.m.0 += sign * n;
                        }
                    }
                }
            }
            _ => return false,
        }
        self.apply_tool();
        true
    }

    /// `/rot 90 y` and the `,` `.` keys: a turn at once, as one undo step.
    pub fn turn_now(&mut self, deg: f64, axis: char, pivot: Pivot) {
        let subj = self.subjects();
        if subj.is_empty() {
            return self.note("nothing to turn: put the cross on an object (or select some)");
        }
        self.start_tool_on(Kind::Turn, Scope::Objects(subj), true);
        if let Some(t) = &mut self.tool {
            t.axis = Some(axis);
            t.pivot = pivot;
            t.typed = format!("{deg}");
        }
        self.apply_tool();
        self.confirm_tool();
    }

    // ---- the edit mode

    pub fn enter_edit(&mut self) {
        let obj = match self.aim_obj().or(match self.target {
            Some(Tgt::Obj(i)) => Some(i),
            _ => None,
        }) {
            Some(i) => i,
            None => {
                // nothing there: a new 1 m cube of the current material in front of the camera
                let m = self.scene.palette[self.mat].clone();
                let d = (self.unit * 30.0).max(4.0);
                let at = add(self.cam.eye, mul(self.cam.f(), d));
                self.push_undo();
                let name = self.scene.fresh_name("cube");
                self.scene.objects.push(Object::new(&name, Mesh::cube([1.0; 3], at, &m.name, &m.color)));
                self.scene.objects.len() - 1
            }
        };
        if self.locked_note(&[obj]) {
            return;
        }
        let back = (self.cam, self.target);
        let inside = self.scene.objects[obj].mesh.bounds().contains(self.cam.eye);
        self.vel = [0.0; 3];
        self.sel.clear();
        self.edit = Some(EditState { obj, mode: Mode::Faces, sel: Sel::default(), back });
        if !inside {
            self.set_target(Some(Tgt::Obj(obj)));
        }
        let o = &self.scene.objects[obj];
        self.note(format!("edit {} · {} points, {} faces · 1 points 2 lines 3 faces · Q leaves", o.name, o.mesh.positions.len(), o.mesh.faces.len()));
    }

    pub fn leave_edit(&mut self) {
        if let Some(e) = self.edit.take() {
            if self.tool.is_some() {
                self.confirm_tool();
            }
            let inside = self.scene.objects.get(e.obj).is_some_and(|o| o.mesh.bounds().contains(e.back.0.eye));
            if !inside {
                self.cam = e.back.0;
                self.target = e.back.1;
            }
            self.vel = [0.0; 3];
            self.note("edit mode off");
        }
    }

    /// The point, line or face under a picture pixel in the edit mode.
    fn edit_pick(&self, px: usize, py: usize) -> Option<(Mode, usize, (u32, u32))> {
        let e = self.edit.as_ref()?;
        let fr = self.frame.as_ref()?;
        let m = &self.scene.objects[e.obj].mesh;
        let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
        match e.mode {
            Mode::Points => {
                let mut best = (3.5f64, None);
                for (i, p) in m.positions.iter().enumerate() {
                    let (sx, sy, z) = fr.cam.project(*p);
                    if z <= fr.cam.near {
                        continue;
                    }
                    let d = ((sx - x).powi(2) + (sy - y).powi(2)).sqrt();
                    if d < best.0 {
                        best = (d, Some(i));
                    }
                }
                best.1.map(|i| (Mode::Points, i, (0, 0)))
            }
            Mode::Lines => {
                let mut best = (2.5f64, None);
                for l in edit::lines(m) {
                    let a = fr.cam.project(m.positions[l.0 as usize]);
                    let b = fr.cam.project(m.positions[l.1 as usize]);
                    if a.2 <= fr.cam.near || b.2 <= fr.cam.near {
                        continue;
                    }
                    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
                    let l2 = vx * vx + vy * vy;
                    let t = if l2 < 1e-9 { 0.0 } else { (((x - a.0) * vx + (y - a.1) * vy) / l2).clamp(0.0, 1.0) };
                    let d = ((a.0 + vx * t - x).powi(2) + (a.1 + vy * t - y).powi(2)).sqrt();
                    if d < best.0 {
                        best = (d, Some(l));
                    }
                }
                best.1.map(|l| (Mode::Lines, 0, l))
            }
            Mode::Faces => {
                self.edit_face(px, py).map(|f| (Mode::Faces, f, (0, 0)))
            }
        }
    }

    fn edit_click(&mut self, px: usize, py: usize, add: bool) {
        let hit = self.edit_pick(px, py);
        let Some(e) = self.edit.as_mut() else { return };
        if !add {
            let keep = hit.map(|h| match h.0 {
                Mode::Points => e.sel.points.contains(&(h.1 as u32)),
                Mode::Lines => e.sel.lines.contains(&h.2),
                Mode::Faces => e.sel.faces.contains(&h.1),
            });
            if keep != Some(true) || e.sel.count(e.mode) > 1 {
                e.sel.clear();
            }
        }
        let Some((mode, i, l)) = hit else {
            self.dirty = true;
            return;
        };
        match mode {
            Mode::Points => {
                let x = i as u32;
                if let Some(k) = e.sel.points.iter().position(|y| *y == x) {
                    e.sel.points.remove(k);
                } else {
                    e.sel.points.push(x);
                }
            }
            Mode::Lines => {
                if let Some(k) = e.sel.lines.iter().position(|y| *y == l) {
                    e.sel.lines.remove(k);
                } else {
                    e.sel.lines.push(l);
                }
            }
            Mode::Faces => {
                if let Some(k) = e.sel.faces.iter().position(|y| *y == i) {
                    e.sel.faces.remove(k);
                } else {
                    e.sel.faces.push(i);
                }
            }
        }
        self.dirty = true;
    }

    fn edit_key(&mut self, k: Key) -> bool {
        let Some(e) = self.edit.clone() else { return false };
        let double = |a: &App, key: Key| a.last_key.is_some_and(|(lk, t)| lk == key && t.elapsed().as_millis() < 400);
        match k {
            Key::Char('1') | Key::Char('2') | Key::Char('3') => {
                let mode = match k {
                    Key::Char('1') => Mode::Points,
                    Key::Char('2') => Mode::Lines,
                    _ => Mode::Faces,
                };
                let ed = self.edit.as_mut().unwrap();
                // the selection carries over as points where it can
                let m = &self.scene.objects[e.obj].mesh;
                let pts = edit::points_of(m, ed.mode, &ed.sel);
                ed.sel.clear();
                if mode == Mode::Points {
                    ed.sel.points = pts;
                }
                ed.mode = mode;
                self.dirty = true;
            }
            Key::Char('a') => {
                let clear = double(self, k);
                let m = &self.scene.objects[e.obj].mesh;
                let all = edit::select_all(m, e.mode);
                let ed = self.edit.as_mut().unwrap();
                ed.sel = if clear { Sel::default() } else { all };
                self.dirty = true;
            }
            Key::Char('g') => self.start_tool(Kind::Grab),
            Key::Char('s') => self.start_tool(Kind::Size),
            Key::Char('r') => self.start_tool(Kind::Turn),
            Key::Ctrl('b') => self.start_bevel(),
            Key::Char(',') => self.paint_picked(),
            Key::Char('`' | 'í' | 'Í') => self.crease_picked(),
            Key::Char('M') => self.merge_picked(),
            Key::Ctrl('d') => self.edit_duplicate(),
            Key::Char('e') => {
                if e.sel.faces.is_empty() || e.mode != Mode::Faces {
                    self.cursor_item(Some(Mode::Faces));
                }
                let e = self.edit.clone().unwrap();
                if e.mode != Mode::Faces || e.sel.faces.is_empty() {
                    self.note("E pushes faces out: put the cross on a face, or select faces (3, click)");
                } else {
                    self.push_undo();
                    let dirs = edit::push_dirs(&self.scene.objects[e.obj].mesh, &e.sel.faces);
                    let (pairs, n) = edit::extrude_pairs(&mut self.scene.objects[e.obj].mesh, &e.sel.faces);
                    let pts: Vec<u32> = pairs.iter().map(|p| p.1).collect();
                    let dirs = dirs.map(|d| pairs.iter().map(|p| d.get(&p.0).copied().unwrap_or(n)).collect::<Vec<V3>>());
                    self.start_tool_on(Kind::Grab, Scope::Points(e.obj, pts), false);
                    if let Some(t) = &mut self.tool {
                        t.axis = Some('n');
                        t.normal = Some(n);
                        t.dirs = dirs;
                    }
                    self.apply_tool();
                }
            }
            Key::Char('f') => {
                let m = &self.scene.objects[e.obj].mesh;
                let pts = edit::points_of(m, e.mode, &e.sel);
                if pts.len() == 2 && e.mode == Mode::Points {
                    // two points: a line between them, of the chosen material
                    self.push_undo();
                    let m = self.scene.palette[self.mat].name.clone();
                    let l = edit::line_key(pts[0], pts[1]);
                    crate::thick::set_edges(&mut self.scene.objects[e.obj].mesh, &[l], Some(&m));
                    self.note(format!("a line of {m}"));
                } else if pts.len() < 3 || e.mode == Mode::Faces {
                    self.note("F fills: select three or more points (1) or the lines round a hole (2); two points: a line");
                } else {
                    self.push_undo();
                    let f = edit::fill(&mut self.scene.objects[e.obj].mesh, &pts);
                    let ed = self.edit.as_mut().unwrap();
                    ed.mode = Mode::Faces;
                    ed.sel = Sel { faces: f.into_iter().collect(), ..Default::default() };
                    self.note("filled");
                }
            }
            Key::Char('n') | Key::Alt('n') => {
                self.push_undo();
                let faces = if e.mode == Mode::Faces && !e.sel.faces.is_empty() { e.sel.faces.clone() } else { (0..self.scene.objects[e.obj].mesh.faces.len()).collect() };
                edit::flip(&mut self.scene.objects[e.obj].mesh, &faces);
                self.note(format!("{} faces turned round", faces.len()));
            }
            Key::Char('X') | Key::Delete => {
                if e.sel.is_empty(e.mode) {
                    self.note("nothing selected");
                } else {
                    self.push_undo();
                    let n = edit::delete(&mut self.scene.objects[e.obj].mesh, e.mode, &e.sel);
                    self.edit.as_mut().unwrap().sel.clear();
                    let left = &self.scene.objects[e.obj].mesh;
                    if left.faces.is_empty() && left.edges.is_empty() && left.points.is_empty() {
                        self.leave_edit();
                        self.scene.objects.remove(e.obj);
                        self.removed(&[e.obj]);
                        self.note("the last of it went: the object is gone");
                    } else {
                        self.note(format!("{n} deleted (faces, rods, balls)"));
                    }
                }
            }
            Key::Esc => {
                if e.sel.is_empty(e.mode) {
                    self.leave_edit();
                } else {
                    self.edit.as_mut().unwrap().sel.clear();
                    self.dirty = true;
                }
            }
            Key::Char('q') => self.leave_edit(),
            Key::Char(c @ ('W' | 'A' | 'S' | 'D' | 'R' | 'F')) => self.speed_key(c.to_ascii_lowercase()),
            _ => return false,
        }
        true
    }

    fn speed_key(&mut self, c: char) {
        if let Some(sh) = self.ship.as_mut() {
            sh.level(c);
            self.dirty = true;
            return;
        }
        let s = self.unit;
        match c {
            'w' => self.vel[2] += s,
            's' => self.vel[2] -= s,
            'd' => self.vel[0] += s,
            'a' => self.vel[0] -= s,
            'r' => self.vel[1] += s,
            'f' => self.vel[1] -= s,
            _ => {}
        }
        self.dirty = true;
    }

    /// Tab: the next target: the objects in view first, nearest the middle of the picture first.
    fn next_target(&mut self, step: i64) {
        let Some(fr) = self.frame.as_ref() else { return };
        let (w, h) = (fr.img.w as f64, fr.img.h as f64);
        let mut c: Vec<(Tgt, f64)> = vec![];
        let mut rate = |t: Tgt, p: V3| {
            let (x, y, z) = fr.cam.project(p);
            let seen = z > 0.0 && x >= 0.0 && y >= 0.0 && x < w && y < h;
            let d = if seen { ((x - w / 2.0).powi(2) + (y - h / 2.0).powi(2)).sqrt() } else { 1e9 + len(sub(p, fr.cam.eye)) };
            c.push((t, d));
        };
        // (one stop a unit: a group is one target, its first object stands for it; inside an entered group only its own)
        for (i, o) in self.scene.objects.iter().enumerate() {
            if !o.mesh.positions.is_empty() && !self.solo.is_some_and(|s| s != i) && self.in_scope(i) && self.unit_of(i)[0] == i {
                if let Some(b) = self.unit_bounds(i) {
                    rate(Tgt::Obj(i), b.center);
                }
            }
        }
        if let Some(sky) = &self.scene.sky {
            for (i, p) in sky.points.iter().enumerate() {
                if !p.name.is_empty() && p.b > 0.75 {
                    rate(Tgt::Sky(i), p.at);
                }
            }
        }
        if c.is_empty() {
            return self.note("nothing to target");
        }
        c.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
        let lead = match self.target {
            Some(Tgt::Obj(i)) if i < self.scene.objects.len() => Some(Tgt::Obj(self.unit_of(i)[0])),
            t => t,
        };
        let k = match lead.and_then(|t| c.iter().position(|x| x.0 == t)) {
            Some(k) => (k as i64 + step).rem_euclid(c.len() as i64) as usize,
            None => 0,
        };
        let t = c[k].0;
        self.set_target(Some(t));
        let n = self.tgt_name(t);
        self.note(format!("◎ {n}"));
    }

    // ---- the store pane

    pub fn store_list(&self) -> Vec<usize> {
        self.store.search(&self.store_q)
    }
    pub fn store_item(&self) -> Option<String> {
        let l = self.store_list();
        l.get(self.store_at.min(l.len().saturating_sub(1))).map(|&k| self.store.items[k].id.clone())
    }
    fn store_key(&mut self, k: Key) -> bool {
        let n = self.store_list().len();
        match k {
            Key::Up => self.store_at = self.store_at.saturating_sub(1),
            Key::Down => self.store_at = (self.store_at + 1).min(n.saturating_sub(1)),
            Key::PageUp => self.store_at = self.store_at.saturating_sub(8),
            Key::PageDown => self.store_at = (self.store_at + 8).min(n.saturating_sub(1)),
            Key::Home => self.store_at = 0,
            Key::End => self.store_at = n.saturating_sub(1),
            Key::Enter => {
                if let Some(id) = self.store_item() {
                    self.choose_brush(id);
                }
            }
            Key::Tab | Key::BackTab => self.store_focus = false,
            Key::Esc => {
                if self.store_q.is_empty() {
                    self.store_open = false;
                    self.store_focus = false;
                } else {
                    self.store_q.clear();
                    self.store_at = 0;
                }
            }
            Key::Char('7') => {
                self.store_open = false;
                self.store_focus = false;
            }
            Key::Backspace => {
                self.store_q.pop();
                self.store_at = 0;
            }
            Key::Delete => {
                let Some(id) = self.store_item() else { return true };
                let again = self.store_del.as_ref().is_some_and(|(d, t)| *d == id && t.elapsed().as_secs() < 3);
                if again {
                    self.store_del = None;
                    match self.store.remove(&id) {
                        Ok(name) => {
                            if self.brush.as_deref() == Some(&id) {
                                self.brush = None;
                            }
                            self.note(format!("{name} is out of the store"));
                        }
                        Err(e) => self.note(e),
                    }
                    self.store_at = self.store_at.min(self.store_list().len().saturating_sub(1));
                } else {
                    let name = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
                    self.store_del = Some((id, Instant::now()));
                    self.note(format!("Delete again takes {name} out of the store"));
                }
            }
            Key::Char(c) if !c.is_control() => {
                self.store_q.push(c);
                self.store_at = 0;
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }

    pub fn open_store(&mut self) {
        self.want_library();
        self.store_open = true;
        self.store_focus = true;
        self.palette_open = false;
        if let Some(w) = self.store.warn.take() {
            self.note(w);
        } else if self.store.dir.is_none() {
            self.note("no home folder: the store keeps models for this run only");
        }
        self.dirty = true;
    }

    // ---- the palette panel

    fn palette_key(&mut self, k: Key) -> bool {
        let n = self.scene.palette.len();
        match k {
            Key::Up => self.mat = (self.mat + n - 1) % n,
            Key::Down => self.mat = (self.mat + 1) % n,
            Key::Tab => self.prop = (self.prop + 1) % PROPS.len(),
            Key::BackTab => self.prop = (self.prop + PROPS.len() - 1) % PROPS.len(),
            Key::Left | Key::Right | Key::ShiftLeft | Key::ShiftRight => {
                let d = match k {
                    Key::Left => -0.05,
                    Key::Right => 0.05,
                    Key::ShiftLeft => -0.25,
                    _ => 0.25,
                };
                self.push_undo();
                let m = &mut self.scene.palette[self.mat];
                if self.prop == 5 {
                    // (the thickness: a slider from 1 mm to 100 000 km, two digits; from none it starts at 1 cm)
                    use crate::thick::{slider_to_thick, thick_to_slider};
                    let s = thick_to_slider(m.thick);
                    m.thick = if s == 0.0 && d > 0.0 { 0.01 } else if s + d * 0.4 < 0.0005 { 0.0 } else { slider_to_thick(s + d * 0.4) };
                    self.dirty = true;
                    return true;
                }
                let v = match self.prop {
                    0 => &mut m.metal,
                    1 => &mut m.rough,
                    2 => &mut m.alpha,
                    3 => &mut m.emit,
                    6 => &mut m.curve,
                    _ => &mut m.soft,
                };
                let max = if self.prop == 3 { 5.0 } else { 1.0 };
                *v = ((*v + d) * 100.0).round() / 100.0;
                *v = v.clamp(0.0, max);
            }
            Key::Enter if self.edit.as_ref().is_some_and(|e| !e.sel.is_empty(e.mode)) => self.paint_picked(),
            Key::Enter => self.paint(false),
            Key::Esc | Key::Char('p') => self.palette_open = false,
            _ => return false,
        }
        self.dirty = true;
        true
    }

    // ---- the Enter box

    pub fn submit(&mut self, text: String) {
        let t = text.trim().to_string();
        if t.is_empty() {
            return;
        }
        if self.hist.last() != Some(&t) {
            self.hist.push(t.clone());
            if self.hist.len() > 200 {
                self.hist.remove(0);
            }
            if let Some(f) = hist_file() {
                let _ = std::fs::write(f, self.hist.join("\n") + "\n");
            }
        }
        let t = match t.strip_prefix('-') {
            Some(rest) => format!("/{rest}"),
            None => t,
        };
        if t.starts_with('/') {
            self.command(&t);
        } else {
            self.find(&t);
        }
    }

    /// A plain word: the object (or sky object) whose name holds it becomes the target.
    pub fn find(&mut self, q: &str) {
        if self.in_demo() {
            return self.note("the demo only moves round (/demo off: back)");
        }
        let q = fold(q);
        let mut found: Vec<(Tgt, String)> = self.scene.objects.iter().enumerate().map(|(i, o)| (Tgt::Obj(i), fold(&o.name))).collect();
        if let Some(sky) = &self.scene.sky {
            found.extend(sky.points.iter().enumerate().filter(|(_, p)| !p.name.is_empty()).map(|(i, p)| (Tgt::Sky(i), fold(&format!("{} {}", p.name, p.kind)))));
        }
        let pick = found.iter().find(|x| x.1 == q).or_else(|| found.iter().find(|x| x.1.starts_with(&q))).or_else(|| found.iter().find(|x| x.1.contains(&q)));
        match pick {
            Some((t, _)) => {
                let t = *t;
                let n = found.iter().filter(|x| x.1.contains(&q)).count();
                self.set_target(Some(t));
                let name = self.tgt_name(t);
                self.note(format!("◎ {name}{}", if n > 1 { format!(" ({} more match; Tab goes on)", n - 1) } else { String::new() }));
            }
            None => self.note(format!("nothing called \"{q}\"")),
        }
    }

    // ---- the scene list and the model library

    pub fn open_picker(&mut self, merge: bool) {
        self.picker = Some(Picker { q: String::new(), at: 0, top: 0, merge, import: None });
        self.want_library();
        self.dirty = true;
    }

    /// The catalogue of the model library, once (the scene list and the store show it).
    fn want_library(&mut self) {
        if self.library.is_none() && !self.library_state.ends_with('…') {
            self.library_state = "the model library: loading…".into();
            self.spawn("the model library", || Job::Catalogue(library::catalogue()));
        }
    }

    /// The store's brush: a library model is fetched first (off the drawing thread).
    fn choose_brush(&mut self, id: String) {
        let name = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
        if let Some(e) = self.store.library_entry(&id).cloned() {
            if library::cached_text(&e).is_none() {
                self.spawn(format!("fetching {}", e.label), move || Job::Fetched { id, result: library::model_text(&e).map(|_| ()) });
                return;
            }
        }
        self.brush = Some(id);
        self.store_focus = false;
        self.note(format!("M puts down {name} (the store stays open; 7 goes back to it)"));
    }

    fn spawn(&mut self, what: impl Into<String>, f: impl FnOnce() -> Job + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        let p = crate::progress::new(what);
        let q = p.clone();
        std::thread::spawn(move || {
            crate::progress::attach(q);
            let _ = tx.send(f());
        });
        self.jobs.push((rx, p));
        self.dirty = true;
    }

    /// The job the bottom line shows: the newest, unless a note came after it started.
    pub fn progress(&self) -> Option<crate::progress::State> {
        let s = self.jobs.last()?.1.lock().ok()?.clone();
        if let Line::Note { until, .. } = &self.line {
            if *until > Instant::now() && *until > s.since + std::time::Duration::from_millis(4500) {
                return None;
            }
        }
        Some(s)
    }

    /// Something is on its way (the main loop then wakes up often).
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty() || self.picker.is_some() || self.playing()
    }

    /// The entries of the list: the built-in models, then the library's.
    pub fn picker_entries(&self) -> Vec<Entry> {
        if let Some(ip) = self.picker.as_ref().and_then(|p| p.import.as_ref()) {
            match &ip.browse {
                Browse::Sources => {
                    return crate::import::BROWSE.iter().enumerate().map(|(i, (_, title, about))| Entry { value: title.to_string(), label: about.to_string(), kind: "source".into(), file: Some(format!("src:{i}")), bytes: 0 }).collect();
                }
                Browse::Categories { cats, .. } => {
                    return cats.iter().enumerate().map(|(i, c)| Entry { value: c.name.clone(), label: String::new(), kind: c.count.map(|n| if n == 1 { "1 model".to_string() } else { format!("{n} models") }).unwrap_or_else(|| "category".into()), file: Some(format!("cat:{i}")), bytes: 0 }).collect();
                }
                _ => {}
            }
            // (the hits as the list's rows: the name, where it is from, its triangles and size; `file` points back at the hit)
            return ip
                .hits
                .iter()
                .enumerate()
                .map(|(i, h)| Entry {
                    value: h.name.clone(),
                    label: [if h.source == "omnimod" { h.pack.clone() } else { h.source.clone() }, h.category.clone(), h.license.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "),
                    kind: h.tris.map(|t| format!("{t} tri")).unwrap_or_else(|| "? tri".into()),
                    file: Some(format!("import:{i}")),
                    bytes: h.bytes.unwrap_or(0),
                })
                .collect();
        }
        let mut l = builtin_entries();
        if let Some(lib) = &self.library {
            l.extend(lib.iter().cloned());
        }
        l
    }

    pub fn picker_list(&self) -> Vec<Entry> {
        let all = self.picker_entries();
        let q = self.picker.as_ref().map(|p| p.q.clone()).unwrap_or_default();
        library::filter(&all, &q).into_iter().cloned().collect()
    }

    /// A scene by name that is not a built-in one: the library's (exact, then part of a name), else part of a built-in name.
    fn load_named(&mut self, name: String, merge: bool) {
        let known = self.library.clone();
        self.spawn(format!("loading {name}"), move || {
            let result = (|| {
                let list = match known {
                    Some(l) => l,
                    None => library::catalogue().map(|c| c.0).unwrap_or_default(),
                };
                let q = fold(&name);
                if let Some(e) = list.iter().find(|e| fold(&e.value) == q) {
                    return library_scene(e);
                }
                if let Some(b) = builtin_hit(&q) {
                    return load_scene(b);
                }
                match library::find(&list, &name) {
                    Some(e) => library_scene(e),
                    None if list.is_empty() => Err(format!("no scene \"{name}\": the model library is not reachable (/l)")),
                    None => Err(format!("no scene \"{name}\" (/l lists them)")),
                }
            })();
            Job::Scene { merge, result }
        });
    }

    fn load_entry(&mut self, e: Entry, merge: bool) {
        if e.file.is_none() {
            match load_scene(&e.value) {
                Ok(s) => self.take_scene(s, merge),
                Err(err) => self.note(err),
            }
            return;
        }
        self.spawn(format!("loading {}", e.label), move || Job::Scene { merge, result: library_scene(&e) });
    }

    fn take_scene(&mut self, s: Scene, merge: bool) {
        if merge {
            self.push_undo();
            self.spots_merge(&s.extra);
            for m in s.palette {
                if self.scene.material(&m.name).is_none() {
                    self.scene.palette.push(m);
                }
            }
            let n = s.objects.len();
            self.scene.objects.extend(s.objects);
            self.dirty = true;
            self.note(format!("{} objects added", n));
        } else {
            let name = s.name.clone();
            let n = s.objects.len();
            let sky = s.sky.is_some();
            self.set_scene(s);
            if !sky && n == 0 {
                self.note(format!("{name}: no objects here (a story or a game of the web app)"));
            }
        }
    }

    /// What the background jobs brought.
    pub fn poll(&mut self) {
        let calls: Vec<crate::mcp::Call> = self.mcp.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
        for (line, back) in calls {
            let a = crate::mcp::answer(self, &line, true);
            let _ = back.send(a);
        }
        let mut done = vec![];
        let mut i = 0;
        while i < self.jobs.len() {
            match self.jobs[i].0.try_recv() {
                Ok(j) => {
                    done.push(j);
                    self.jobs.remove(i);
                }
                Err(TryRecvError::Disconnected) => {
                    self.jobs.remove(i);
                }
                Err(TryRecvError::Empty) => i += 1,
            }
        }
        // the turning mark and the bytes: about 8 times a second
        if let Some(st) = self.jobs.last().and_then(|j| j.1.lock().ok().map(|s| s.clone())) {
            let tick = (st.since.elapsed().as_millis() / 125) as u64 ^ st.done.rotate_left(24) ^ (st.step.len() as u64).rotate_left(48);
            if tick != self.job_tick {
                self.job_tick = tick;
                self.dirty = true;
            }
        }
        for j in done {
            self.dirty = true;
            match j {
                Job::Catalogue(Ok((list, from))) => {
                    self.library_state = format!("{} library scenes · {from}", list.len());
                    self.store.set_library(&list);
                    self.library = Some(list);
                }
                Job::Catalogue(Err(e)) => self.library_state = e,
                Job::Fetched { id, result: Ok(()) } => {
                    self.preview = None;
                    self.choose_brush(id);
                }
                Job::Fetched { result: Err(e), .. } => self.note(e),
                Job::Scene { merge, result: Ok(s) } => self.take_scene(s, merge),
                Job::Scene { result: Err(e), .. } => self.note(e),
                Job::Area(Ok((s, said))) => {
                    let m = s.metadata.clone().unwrap_or(crate::json::Json::Null);
                    let (b, r) = (m.get("buildings").f(0.0), m.get("roads").f(0.0));
                    let (lv, gm) = (m.get("resolution").f(2.0), m.get("terrainGridMetres").f(0.0));
                    self.take_scene(s, false);
                    self.note(format!("/area: {b:.0} buildings, {r:.0} roads, terrain res {lv:.0} ({gm} m){said} · © OpenStreetMap, Copernicus DEM · /w name.3draft saves it · /drive-car"));
                }
                Job::Area(Err(e)) => self.note(format!("/area: {e}")),
                Job::ImportFound { words, found, browse } => {
                    if found.hits.is_empty() {
                        let why = found.errors.iter().map(|(s, e)| format!("{s}: {e}")).collect::<Vec<_>>().join(" · ");
                        self.note(format!("/import {words}: nothing found{}", if why.is_empty() { " (other or fewer words, --source)".into() } else { format!(" ({why})") }));
                    } else {
                        self.picker = Some(Picker { q: String::new(), at: 0, top: 0, merge: false, import: Some(ImportPick { hits: found.hits, errors: found.errors, words, browse }) });
                    }
                }
                Job::ImportCats { source, cats: Ok(cats) } if !cats.is_empty() => self.import_level(Browse::Categories { source, cats }, 0),
                Job::ImportCats { source, cats: Ok(_) } => self.note(format!("/import: {source} has no categories")),
                Job::ImportCats { source, cats: Err(e) } => self.note(format!("/import: {source}: {e}")),
                Job::Imported(Ok(l)) => self.take_import(l),
                Job::Imported(Err(e)) => self.note(format!("/import: {e}")),
            }
        }
    }

    fn picker_key(&mut self, k: Key) {
        let n = self.picker_list().len();
        let page = self.size.1.saturating_sub(8).max(1);
        let Some(p) = self.picker.as_mut() else { return };
        match k {
            Key::Esc => {
                // browsing /import: a step back (the models -> their categories -> the sources), else the list closes
                let back = match p.import.as_ref().map(|ip| ip.browse.clone()) {
                    Some(Browse::Models { source, cat, cats }) => Some((Browse::Categories { source, cats: cats.clone() }, cats.iter().position(|c| *c == cat).unwrap_or(0))),
                    Some(Browse::Categories { source, .. }) => Some((Browse::Sources, crate::import::BROWSE.iter().position(|b| b.0 == source).unwrap_or(0))),
                    _ => None,
                };
                match back {
                    Some((b, at)) => self.import_level(b, at),
                    None => self.picker = None,
                }
            }
            Key::Up => p.at = p.at.saturating_sub(1),
            Key::Down => p.at = (p.at + 1).min(n.saturating_sub(1)),
            Key::PageUp => p.at = p.at.saturating_sub(page),
            Key::PageDown => p.at = (p.at + page).min(n.saturating_sub(1)),
            Key::Home => p.at = 0,
            Key::End => p.at = n.saturating_sub(1),
            Key::Backspace => {
                p.q.pop();
                p.at = 0;
            }
            Key::Char(c) => {
                p.q.push(c);
                p.at = 0;
            }
            Key::Enter => {
                let (at, merge) = (p.at, p.merge);
                let hits = p.import.as_ref().map(|ip| ip.hits.clone());
                let browse = p.import.as_ref().map(|ip| ip.browse.clone());
                if let Some(e) = self.picker_list().into_iter().nth(at) {
                    self.picker = None;
                    let pick = |pre: &str| e.file.as_deref().and_then(|f| f.strip_prefix(pre)).and_then(|i| i.parse::<usize>().ok());
                    match &browse {
                        Some(Browse::Sources) => {
                            if let Some(i) = pick("src:") {
                                self.import_browse_source(crate::import::BROWSE[i].0.to_string());
                            }
                            return;
                        }
                        Some(Browse::Categories { source, cats }) => {
                            if let Some(c) = pick("cat:").and_then(|i| cats.get(i).cloned()) {
                                self.import_browse_category(source.clone(), c, cats.clone());
                            }
                            return;
                        }
                        _ => {}
                    }
                    if let Some(hits) = hits {
                        // an /import hit: read it off the drawing thread, then it is put down at the cross
                        let Some(h) = e.file.as_deref().and_then(|f| f.strip_prefix("import:")).and_then(|i| i.parse::<usize>().ok()).and_then(|i| hits.get(i).cloned()) else { return };
                        let fetch = crate::import::curl_fetch();
                        let what = format!("importing {}", h.name);
                        return self.spawn(what, move || Job::Imported(crate::import::load(&fetch, &crate::import::Ref::Hit(h), 1.0, None)));
                    }
                    self.load_entry(e, merge);
                }
            }
            _ => {}
        }
    }

    /// While driving the arrows, WASD and Space are the car's, Esc gets out; what flies the camera does nothing.
    fn car_key(&mut self, k: Key) -> bool {
        let pedal = match k {
            Key::Up | Key::Char('w' | 'W') => Pedal::Gas,
            Key::Down | Key::Char('s' | 'S') => Pedal::Back,
            Key::Left | Key::Char('a' | 'A') => Pedal::Left,
            Key::Right | Key::Char('d' | 'D') => Pedal::Right,
            Key::Char(' ') => Pedal::Hand,
            Key::Esc => {
                self.leave_car();
                return true;
            }
            Key::Char(c) if STEP_KEYS.contains(c) || "RF".contains(c) => return true,
            Key::ShiftLeft | Key::ShiftRight | Key::ShiftUp | Key::ShiftDown => return true,
            _ => return false,
        };
        if let Some(c) = self.car.as_mut() {
            c.press(pedal);
        }
        true
    }

    fn leave_car(&mut self) {
        if self.car.take().is_some() {
            self.note("out of the car: free flight");
        } else {
            self.note("not driving: /drive-car");
        }
    }

    pub fn command(&mut self, t: &str) {
        let mut parts = t.split_whitespace();
        let cmd = parts.next().unwrap_or("").trim_start_matches('/');
        let rest: Vec<String> = parts.map(String::from).collect();
        let arg = rest.join(" ");
        if !self.demo_command(cmd) {
            return self.note("the demo only moves round (/demo off: back)");
        }
        match cmd {
            c if self.demo_commands(c, &arg) => {}
            "" => self.note("/l scene · /w [file] · /new · /store … · /rot deg [x|y|z] · /md file · /help [word] · /legal · /q — /help commands"),
            "play" => {
                let Some(p) = self.player.as_mut() else {
                    return self.note("no story is open: /l story (the stories of the model library)");
                };
                if let Ok(v) = arg.trim().trim_end_matches(['x', '×']).parse::<f64>() {
                    p.speed = v.clamp(0.5, 8.0);
                    p.playing = true;
                } else if !arg.trim().is_empty() {
                    return self.note("/play, or /play with a speed: 0.5 … 8");
                } else {
                    p.playing = !p.playing;
                }
                if p.playing && p.t >= p.story.duration {
                    p.t = 0.0;
                }
                let s = format!("{} {}×", if p.playing { "▶ playing" } else { "❚❚ paused" }, p.speed);
                self.note(s);
            }
            "seek" => {
                if self.player.is_none() {
                    return self.note("no story is open: /l story");
                }
                match arg.trim().parse::<f64>() {
                    Ok(s) => {
                        self.story_seek(s * 1000.0);
                        self.note(format!("story at {s} s"));
                    }
                    Err(_) => self.note("the moment in seconds, e.g. /seek 12"),
                }
            }
            "chapter" | "ch" => {
                let Some(p) = self.player.as_ref() else {
                    return self.note("no story is open: /l story");
                };
                let st = p.story.clone();
                match arg.trim().parse::<usize>() {
                    Ok(n) if n >= 1 && n <= st.chapters.len() => {
                        self.story_seek(st.chapters[n - 1].start);
                        self.note(st.chapters[n - 1].title.clone());
                    }
                    _ => self.note(st.chapters.iter().enumerate().map(|(i, c)| format!("{} {}", i + 1, c.title)).collect::<Vec<_>>().join(" · ")),
                }
            }
            "cam" => {
                let Some(p) = self.player.as_mut() else {
                    return self.note("no story is open: /l story");
                };
                p.cam = !p.cam;
                p.last_cam = None;
                let on = p.cam;
                self.story_frame(false);
                self.note(if on { "the story's camera" } else { "camera free" });
            }
            "leave" if self.player.is_none() && !self.scope.is_empty() => {
                self.leave_group();
            }
            "leave" => {
                if self.player.take().is_none() {
                    return self.note("no story is open");
                }
                self.scene.story = None;
                self.note("story left: what stands now stays, as ordinary objects");
            }
            "l" | "load" | "merge" => {
                if arg.is_empty() {
                    return self.open_picker(cmd == "merge");
                }
                let a = arg.trim();
                let builtin = MODELS.iter().any(|(n, _)| *n == a.to_lowercase()) || a.contains('/') || a.ends_with(".json") || a.ends_with(".3draft") || std::path::Path::new(a).exists();
                if !builtin {
                    // the library first (an exact name there beats part of a built-in name), off the drawing thread
                    return self.load_named(a.to_string(), cmd == "merge");
                }
                match load_scene(&arg) {
                    Ok(s) if cmd == "merge" => self.take_scene(s, true),
                    Ok(s) => self.set_scene(s),
                    Err(e) => self.note(e),
                }
            }
            "new" => {
                let mut s = Scene::empty(if arg.is_empty() { "untitled" } else { &arg });
                s.palette = self.scene.palette.clone();
                self.set_scene(s);
                self.note("an empty scene: M puts a prism down, 7 opens the store, Q makes a cube to edit");
            }
            "w" | "save" => {
                let path = if !arg.is_empty() {
                    arg.clone()
                } else if let Some(f) = self.scene.file.clone() {
                    f
                } else {
                    format!("{}.3draft", self.scene.name.replace([' ', '/'], "-"))
                };
                // (a name without an ending is a .3draft)
                let bare = !path.rsplit('/').next().unwrap_or("").contains('.');
                let path = if bare { format!("{path}.3draft") } else { path };
                self.scene.vv_sketch = self.vv_json(); // (the VV sketch goes with the scene)
                if self.scene.objects.is_empty() && self.scene.vv_sketch.is_none() && self.scene.sky.is_none() {
                    return self.note("nothing to save: the scene is empty");
                }
                match self.scene.save(&path) {
                    Ok(n) => {
                        self.scene.file = Some(path.clone());
                        self.note(format!("saved {path} ({} kB)", n / 1024));
                    }
                    Err(e) => self.note(e),
                }
            }
            "ls" | "objects" => {
                let names: Vec<String> = self.scene.objects.iter().map(|o| o.name.clone()).collect();
                self.note(format!("{} objects: {}", names.len(), names.join(" · ")));
            }
            "fit" | "reset" => {
                self.fit();
                self.dirty = true;
            }
            "view" => {
                let (y, p) = match arg.as_str() {
                    "front" => (0.0, 0.0),
                    "back" => (180.0, 0.0),
                    "right" => (-90.0, 0.0),
                    "left" => (90.0, 0.0),
                    "top" => (0.0, -89.9),
                    "bottom" => (0.0, 89.9),
                    "iso" => (45.0, -35.26),
                    _ => return self.note("/view front back left right top bottom iso"),
                };
                let c = match self.target.and_then(|t| self.tgt_pos(t)) {
                    Some(p) => p,
                    None => self.scene.bounds().center,
                };
                let d = len(sub(c, self.cam.eye)).max(self.unit);
                self.cam.yaw = y * DEG;
                self.cam.pitch = p * DEG;
                self.cam.eye = sub(c, mul(self.cam.f(), d));
                self.vel = [0.0; 3];
                self.dirty = true;
            }
            "hud" => self.hud_command(&arg),
            "vv" => self.vv_command(&arg),
            "sketch" => self.sketch_command(&arg),
            "outline" | "edges" => {
                self.outline = match arg.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => !self.outline,
                };
                self.note(format!("outline {}", if self.outline { "on" } else { "off" }));
            }
            "fov" | "zoom" => {
                let v: f64 = arg.parse().unwrap_or(0.0);
                if cmd == "zoom" && v > 0.0 {
                    self.cam.fov = (60.0 / v).clamp(0.5, 150.0) * DEG;
                } else if v > 0.0 {
                    self.cam.fov = v.clamp(0.5, 150.0) * DEG;
                }
                self.note(format!("field of view {:.1}°", self.cam.fov / DEG));
            }
            "rot" | "turn" => {
                let deg: Option<f64> = rest.first().and_then(|s| s.parse().ok());
                let Some(deg) = deg else { return self.note("/rot degrees [x|y|z] [foot|centre|own] — the selection or the object under the cross") };
                let axis = rest.iter().skip(1).find_map(|w| match w.as_str() {
                    "x" | "y" | "z" => w.chars().next(),
                    _ => None,
                });
                let pivot = if rest.iter().any(|w| w.starts_with("cent") || w == "middle") {
                    Pivot::Centre
                } else if rest.iter().any(|w| w == "own" || w == "each") {
                    Pivot::Own
                } else {
                    Pivot::Foot
                };
                self.turn_now(deg, axis.unwrap_or('y'), pivot);
            }
            "mat" | "material" => {
                // /mat name [#hex]: choose it, recolour it, or make it
                let Some(name) = rest.first() else { return self.note("/mat name [#rrggbb] · /mat none") };
                if matches!(name.as_str(), "none" | crate::thick::NONE) {
                    return self.choose_none();
                }
                let hex = rest.get(1).filter(|h| h.starts_with('#') && (h.len() == 4 || h.len() == 7)).cloned();
                if let Some(k) = self.scene.palette.iter().position(|m| &m.name == name) {
                    self.mat = k;
                    if let Some(h) = hex {
                        self.push_undo();
                        self.scene.palette[k].color = h.clone();
                        for o in &mut self.scene.objects {
                            for f in &mut o.mesh.faces {
                                if f.mat.as_deref() == Some(name) {
                                    f.color = Some(h.clone());
                                }
                            }
                            let els = o.mesh.edges.iter_mut().map(|e| (&e.mat, &mut e.color)).chain(o.mesh.points.iter_mut().map(|p| (&p.mat, &mut p.color)));
                            for (_, c) in els.filter(|x| x.0.as_deref() == Some(name)) {
                                *c = None;
                            }
                        }
                        self.dirty = true;
                    }
                    self.note(format!("material {name}"));
                } else {
                    self.push_undo();
                    self.scene.palette.push(Material::new(name, hex.as_deref().unwrap_or("#c8c8c8"), 0.0, 0.7, 1.0, 0.0));
                    self.mat = self.scene.palette.len() - 1;
                    self.note(format!("new material {name}"));
                }
            }
            "store" | "s" => self.store_command(&rest),
            "keep" => {
                let (tags, words): (Vec<String>, Vec<String>) = rest.iter().cloned().partition(|w| w.starts_with('#'));
                let tags = tags.iter().map(|t| t.trim_start_matches('#').to_string()).collect();
                self.keep(if words.is_empty() { None } else { Some(words.join(" ")) }, tags);
            }
            "md" => {
                if arg.is_empty() {
                    return self.note("/md file.md: shows a markdown (or code) file in the help panel");
                }
                match std::fs::read_to_string(&arg) {
                    Ok(text) => {
                        self.help.show(&arg, &text);
                        self.help_on = true;
                        self.dirty = true;
                    }
                    Err(e) => self.note(format!("{arg}: {e}")),
                }
            }
            "legal" => {
                // the content disclaimer in the help panel: /legal en · /legal hu (default: the system's language, LANG)
                let hu = arg == "hu" || (arg != "en" && std::env::var("LANG").map(|l| l.to_lowercase().starts_with("hu")).unwrap_or(false));
                if hu {
                    self.help.show("DISCLAIMER.hu.md", &crate::help::read("DISCLAIMER.hu.md"));
                } else {
                    self.help.open("DISCLAIMER.md", None);
                }
                self.help_on = true;
                self.dirty = true;
            }
            "help" | "h" | "keys" => {
                if arg.is_empty() {
                    self.help.open(if cmd == "keys" { "flying.md" } else { "index.md" }, None);
                } else {
                    match self.help.find(&arg) {
                        Some((f, place)) => self.help.open(&f, Some(&place)),
                        None => return self.note(format!("\"{arg}\" is not in the help")),
                    }
                }
                self.help_on = true;
                self.dirty = true;
            }
            "q" | "quit" | "exit" => self.quit = true,
            "mcp" => {
                if self.mcp.is_some() {
                    self.note(format!("MCP: listening at 127.0.0.1:{} · in the AI's MCP settings: command spi3derr, args --mcp (/help mcp)", self.mcp_port))
                } else if self.mcp_port != 0 {
                    self.note(format!("MCP: port {} is taken (another spi3derr?): SPI3DERR_MCP_PORT=7374 spi3derr … for this one", self.mcp_port))
                } else {
                    self.note("MCP: not listening here")
                }
            }
            "import" | "imp" => self.import_command(&arg),
            "area" => {
                if arg.trim().is_empty() {
                    return self.note("/area 47.6475 19.002 3km · /area Pomáz 2km res 4 · /area south west north east (at most 8 km a side; res 1 … 6: the higher, the finer, 2 the default; OpenStreetMap + Copernicus DEM)");
                }
                let words = arg.trim().to_string();
                self.spawn(format!("/area {words}"), move || Job::Area(crate::area::parse(&words, &crate::area::nominatim).and_then(|r| crate::area::build(&r))));
            }
            "vehicle" => match arg.trim() {
                "starship" | "ship" => {
                    self.car = None;
                    self.vel = [0.0; 3];
                    self.ship = Some(Ship::new());
                    self.note("🚀 starship: W S speed levels · A D R F sideways, up · T turn to the target (it brakes there) · Esc let go · Space stop");
                }
                "car" => self.command("/drive-car"),
                "none" | "off" | "-" => {
                    self.ship = None;
                    self.car = None;
                    self.note("the plain camera: W A S D R F speed steps");
                }
                _ => self.note(format!("/vehicle starship · car · none (now: {})", if self.car.is_some() { "car" } else if self.ship.is_some() { "starship" } else { "none" })),
            },
            "stand" => self.stand_command(&arg),
            "walk" => self.stand(),
            "text" => {
                let words = t.trim_start().split_once(char::is_whitespace).map(|x| x.1.to_string()).unwrap_or_default();
                self.text_command(&words);
            }
            "proc" | "procedural" => self.proc_command(&arg),
            "rename" => self.rename_command(&arg),
            "bake" => self.bake_command(&arg),
            c if self.shape_command(c, &arg) => {}
            "group" => self.group_now(if arg.trim().is_empty() { None } else { Some(arg.trim()) }),
            "ungroup" => self.ungroup_now(),
            "enter" => {
                if !self.enter_group() {
                    self.note("/enter: put the cross on a group (Q does the same)");
                }
            }
            "groups" => {
                let t = self.groups_text();
                self.note(t);
            }
            "gg" => self.gg_command(&arg),
            "lock" => self.lock_command(true),
            "unlock" => self.lock_command(false),
            "drive-car" | "drive" => {
                if self.car.is_some() || arg.trim() == "off" {
                    return self.leave_car();
                }
                if self.edit.is_some() {
                    return self.note("Q leaves the edit mode first");
                }
                self.ship = None;
                let c = Car::new(&self.scene, self.cam.eye, self.cam.yaw);
                if !c.has_ground() {
                    return self.note("no ground to drive on in this scene");
                }
                self.vel = [0.0; 3];
                self.target = None;
                self.cam.eye = c.eye();
                self.cam.pitch = car::PITCH;
                self.car = Some(c);
                self.note("🚗 ↑ W gas · ↓ S brake, reverse · ← → A D steer · Space handbrake · Esc gets out (1 unit = 1 m)");
            }
            "fog" => {
                let t = arg.trim().to_lowercase();
                if t.is_empty() {
                    return self.note(if self.scene.fog > 0.0 { format!("fog at {} m · /fog 800 · /fog 2k · /fog off", self.scene.fog) } else { "fog off · /fog 800 · /fog 2k · /fog off".into() });
                }
                match parse_fog(&t) {
                    Some(d) => {
                        self.scene.fog = d;
                        self.note(if d > 0.0 { format!("fog: the world fades out by {d} m") } else { "fog off".into() });
                    }
                    None => self.note("/fog with a distance: 800, 2k, 8.5k, or off"),
                }
            }
            "bgcolor" | "bg" => {
                let t = arg.trim().to_lowercase();
                if t.is_empty() {
                    let now = self.scene.background.map(|c| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])).unwrap_or("theme".into());
                    return self.note(format!("background {now} · /bg #rrggbb · #abc · sky · dusk · night · paper · theme"));
                }
                match parse_bg(&t) {
                    Some(c) => {
                        self.scene.background = c;
                        self.note(match c {
                            Some(c) => format!("background #{:02x}{:02x}{:02x}{}", c[0], c[1], c[2], if self.scene.light { "" } else { " (black while the light is off)" }),
                            None => "background: the theme's".into(),
                        });
                    }
                    None => self.note("/bg #rrggbb, #abc, sky, dusk, night, paper or theme"),
                }
            }
            _ => self.note(format!("no command /{cmd} (/help commands)")),
        }
    }

    fn store_command(&mut self, rest: &[String]) {
        let sub = rest.first().map(|s| s.as_str()).unwrap_or("");
        let args: Vec<String> = rest.iter().skip(1).cloned().collect();
        match sub {
            "" | "open" => self.open_store(),
            "add" | "keep" => {
                let (tags, words): (Vec<String>, Vec<String>) = args.into_iter().partition(|w| w.starts_with('#'));
                let tags = tags.iter().map(|t| t.trim_start_matches('#').to_string()).collect();
                self.keep(if words.is_empty() { None } else { Some(words.join(" ")) }, tags);
            }
            "find" | "search" => {
                self.store_q = args.join(" ");
                self.store_at = 0;
                self.open_store();
            }
            "rm" | "remove" | "rename" | "tag" | "use" => {
                let Some(id) = self.store_item() else { return self.note("the store is empty") };
                let r = match sub {
                    "rm" | "remove" => self.store.remove(&id).map(|n| format!("{n} is out of the store")),
                    "rename" => self.store.rename(&id, &args.join(" ")).map(|_| format!("renamed to {}", args.join(" "))),
                    "tag" => self.store.tag(&id, &args).map(|t| format!("tags: {}", t.join(" "))),
                    _ => {
                        let n = self.store.get(&id).map(|i| i.name.clone()).unwrap_or_default();
                        self.brush = Some(id.clone());
                        Ok(format!("M puts down {n}"))
                    }
                };
                match r {
                    Ok(s) => self.note(s),
                    Err(e) => self.note(e),
                }
                self.store_at = self.store_at.min(self.store_list().len().saturating_sub(1));
            }
            "prism" | "none" => {
                self.brush = None;
                self.note("M puts down a prism of the current material");
            }
            "where" | "dir" => {
                let d = self.store.dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "nowhere: this run only".into());
                self.note(format!("the store: {d}"));
            }
            _ => self.note("/store [open|add name #tag|find words|use|rename name|tag +a -b|rm|prism|where]"),
        }
        self.dirty = true;
    }

    pub fn set_scene(&mut self, s: Scene) {
        self.player = s.story.clone().map(|story| Player { story, t: 0.0, playing: true, speed: 1.0, cam: true, last_cam: None, shown: None });
        let info = if let Some(sky) = &s.sky { format!("{}: {} sky objects (seen from its start)", s.name, sky.points.iter().filter(|p| !p.name.is_empty()).count()) } else { format!("{}: {} objects, {} faces", s.name, s.objects.len(), s.face_count()) };
        self.scene = s;
        self.vv_clear();
        if let Some(j) = self.scene.vv_sketch.clone() {
            self.vv_load(&j); // the sketch it brings
        }
        self.ship = self.scene.sky.as_ref().map(|_| Ship::new());
        if let Some(e) = self.scene.edges {
            self.outline = e;
        }
        self.edit = None;
        self.tool = None;
        self.sel.clear();
        self.scope.clear();
        self.hover = None;
        self.solo = None;
        self.undo.clear();
        self.redo.clear();
        self.mat = self.scene.palette.iter().position(|m| m.name == "wood").unwrap_or(0);
        self.frame = None;
        self.scene.derive(&[]);
        self.fit();
        self.dirty = true;
        self.note(info);
        if let Some(p) = &self.player {
            let s = &p.story;
            let info = format!("story {}: {:.0} s, {} chapters · /play [speed 0.5–8] · /seek s · ← → chapters · /cam · /leave", s.title, s.duration / 1000.0, s.chapters.len());
            // the flying steps from the finished model's size (a sky round it does not set them)
            let end = s.objects_at(s.duration);
            let r = end.iter().filter(|o| !o.mesh.positions.is_empty()).map(|o| o.mesh.bounds()).reduce(|a, b| crate::mesh::Bounds::union(&a, &b)).map(|b| b.radius).unwrap_or(1.0);
            self.unit = r.max(0.05) * 0.05;
            self.story_frame(true);
            self.note(info);
        }
        self.spots_loaded();
    }

    // ---- the story player

    /// The scene and (when it follows) the camera at the playhead.
    fn story_frame(&mut self, force: bool) {
        let Some(p) = self.player.as_mut() else { return };
        let st = p.story.clone();
        let t = p.t;
        let step = st.step_index(t);
        if force || p.shown != Some(step) || st.animated() {
            p.shown = Some(step);
            self.scene.objects = st.objects_at(t);
            self.frame = None;
        }
        let p = self.player.as_mut().unwrap();
        if p.cam {
            if p.last_cam.is_some_and(|c| c != self.cam) {
                p.cam = false; // (moved by hand: the story's camera lets go)
                self.note("camera free: /cam follows the story again");
                return;
            }
            let pose = st.camera_at(t);
            let c = Cam { eye: pose.eye, yaw: pose.yaw * DEG, pitch: -pose.pitch * DEG, fov: pose.fov.map(|f| f * DEG).unwrap_or(self.cam.fov), roll: 0.0 };
            self.cam = c;
            self.player.as_mut().unwrap().last_cam = Some(c);
        }
        self.dirty = true;
    }

    /// Moves the playhead by `dt` seconds of the clock (× the speed); true when something changed.
    fn story_tick(&mut self, dt: f64) -> bool {
        let Some(p) = self.player.as_mut() else { return false };
        if !p.playing {
            return false;
        }
        p.t += dt * 1000.0 * p.speed;
        if p.t >= p.story.duration {
            p.t = p.story.duration;
            p.playing = false;
        }
        self.story_frame(false);
        true
    }

    pub fn playing(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.playing)
    }

    pub(crate) fn story_seek(&mut self, t: f64) {
        let Some(p) = self.player.as_mut() else { return };
        p.t = t.clamp(0.0, p.story.duration);
        self.story_frame(true);
    }

    /// The chapter `d` away from the playhead's (−1: the one before, or this one's start when well into it).
    fn story_chapter(&mut self, d: i64) {
        let Some(p) = self.player.as_ref() else { return };
        let st = p.story.clone();
        if st.chapters.is_empty() {
            return;
        }
        let cur = st.chapter_at(p.t).unwrap_or(0) as i64;
        let into = p.t - st.chapters[cur as usize].start;
        let to = if d < 0 && into > 1500.0 { cur } else { (cur + d).clamp(0, st.chapters.len() as i64 - 1) } as usize;
        self.story_seek(st.chapters[to].start);
        self.note(st.chapters[to].title.clone());
    }

    // ---- input

    pub fn event(&mut self, e: Ev) {
        match e {
            Ev::Key(k) => self.key(k),
            Ev::Paste(c) => {
                if let Line::Prompt { text, .. } = &mut self.line {
                    if c != '\n' {
                        text.push(c);
                    }
                    self.dirty = true;
                }
            }
            Ev::Mouse { b, x, y, release } => self.mouse_ev(b, x.saturating_sub(1), y.saturating_sub(1), release),
        }
    }

    /// A key let go (a desktop window knows it; a terminal never says): the car's pedal lifts at once.
    pub fn key_up(&mut self, k: Key) {
        let p = match k {
            Key::Up | Key::Char('w' | 'W') => Pedal::Gas,
            Key::Down | Key::Char('s' | 'S') => Pedal::Back,
            Key::Left | Key::Char('a' | 'A') => Pedal::Left,
            Key::Right | Key::Char('d' | 'D') => Pedal::Right,
            Key::Char(' ') => Pedal::Hand,
            _ => return,
        };
        if let Some(c) = self.car.as_mut() {
            c.lift(p);
        }
    }

    pub fn key(&mut self, k: Key) {
        self.dirty = true;
        if k == Key::Ctrl('c') {
            self.quit = true;
            return;
        }
        // the Enter box
        if let Line::Prompt { text, hist } = &mut self.line {
            match k {
                Key::Enter => {
                    let t = std::mem::take(text);
                    self.line = Line::Idle;
                    self.submit(t);
                }
                Key::Esc => self.line = Line::Idle,
                Key::Backspace => {
                    text.pop();
                    *hist = None;
                }
                Key::Up | Key::Down => {
                    if !self.hist.is_empty() && (text.is_empty() || hist.is_some()) {
                        let n = self.hist.len();
                        let at = match (*hist, k) {
                            (None, Key::Up) => Some(n - 1),
                            (None, _) => None,
                            (Some(i), Key::Up) => Some(i.saturating_sub(1)),
                            (Some(i), _) if i + 1 < n => Some(i + 1),
                            _ => None,
                        };
                        *hist = at;
                        *text = at.map(|i| self.hist[i].clone()).unwrap_or_default();
                    }
                }
                Key::Char(c) => {
                    // (on a Hungarian keyboard / is Shift+6: a - at the start counts as /)
                    text.push(if c == '-' && text.is_empty() { '/' } else { c });
                    *hist = None;
                }
                _ => {}
            }
            return;
        }
        if self.in_demo() && !self.help_on && !self.demo_key(k) {
            return;
        }
        if self.car.is_some() && self.car_key(k) {
            return;
        }
        if self.picker.is_some() {
            self.picker_key(k);
            return;
        }
        if self.help_on {
            if k == Key::Enter {
                self.line = Line::Prompt { text: String::new(), hist: None };
                return;
            }
            let rows = self.size.1.saturating_sub(1);
            if let help::Answer::Close = self.help.key(k, rows) {
                self.help_on = false;
            }
            return;
        }
        if self.tool.is_some() && self.tool_key(k) {
            return;
        }
        if self.edit.is_none() && self.gg_key(k) {
            return;
        }
        if k == Key::Char('?') {
            self.help_on = true;
            return;
        }
        if self.store_open && self.store_focus && self.store_key(k) {
            return;
        }
        if self.palette_open && self.palette_key(k) {
            return;
        }
        // the arrows are W A S D in the view (as Shift's W A S D: flying, also in the edit mode, where w a s d are edit keys);
        // in the lists, the Enter box, the help and a tool's nudges (above) they stay arrows
        let k = match k {
            Key::Up | Key::ShiftUp => Key::Char('W'),
            Key::Down | Key::ShiftDown => Key::Char('S'),
            Key::Left | Key::ShiftLeft => Key::Char('A'),
            Key::Right | Key::ShiftRight => Key::Char('D'),
            _ => k,
        };
        if self.stand_key(k) {
            return;
        }
        if self.edit.is_some() {
            if self.edit_key(k) {
                self.last_key = Some((k, Instant::now()));
                return;
            }
            // what changes other objects waits until the edit mode is left
            if matches!(k, Key::Char('m' | 'k' | 'b' | 'g' | 'r' | 's' | '.' | '<' | '>' | '7' | 'X')) {
                self.note("Q leaves the edit mode first");
                return;
            }
        }
        if self.edit.is_none() && self.blade_key(k) {
            return;
        }
        if self.edit.is_none() && self.walk_key(k) {
            self.last_key = Some((k, Instant::now()));
            return;
        }
        if self.edit.is_none() && self.vv_key(k) {
            return;
        }
        // Y Y: the blade
        if k == Key::Char('y') || k == Key::Char('Y') {
            if self.last_key.is_some_and(|(lk, t)| matches!(lk, Key::Char('y' | 'Y')) && t.elapsed().as_millis() < 450) {
                self.last_key = None;
                self.toggle_blade();
            } else {
                self.last_key = Some((k, Instant::now()));
            }
            return;
        }
        let objects_selected = !self.sel.is_empty();
        match k {
            Key::Enter => self.line = Line::Prompt { text: String::new(), hist: None },
            Key::Char('?') => {
                self.help_on = true;
            }
            Key::Char(c) if STEP_KEYS.contains(c) && !(objects_selected && (c == 'r' || c == 's')) => self.speed_key(c),
            Key::Char(c @ ('R' | 'S' | 'W' | 'A' | 'D' | 'F')) => self.speed_key(c.to_ascii_lowercase()),
            Key::Char('r') => self.start_tool(Kind::Turn),
            Key::Char('s') => self.start_tool(Kind::Size),
            Key::Char('g') => self.g_key(),
            // N N: words where you look
            Key::Char('n') if self.last_key.is_some_and(|(lk, t)| lk == Key::Char('n') && t.elapsed().as_millis() < 450) => {
                self.line = Line::Prompt { text: "/text ".into(), hist: None };
                self.last_key = None;
                return;
            }
            Key::Char(' ') => {
                self.vel = [0.0; 3];
                if let Some(sh) = self.ship.as_mut() {
                    sh.stop();
                }
            }
            // . . (two quick dots): stand on the surface below (the first dot's turn is taken back)
            Key::Char('.') if !self.vv.on && self.last_key.is_some_and(|(lk, t)| lk == Key::Char('.') && t.elapsed().as_millis() < 400) => {
                if std::mem::take(&mut self.dot_turned) {
                    if let Some(s) = self.undo.pop() {
                        self.restore(s);
                    }
                }
                self.stand();
                self.last_key = None;
                return;
            }
            Key::Char(',') | Key::Char('.') | Key::Char('<') | Key::Char('>') => {
                self.dot_turned = k == Key::Char('.') && !self.subjects().is_empty();
                let d = match k {
                    Key::Char(',') => 15.0,
                    Key::Char('.') => -15.0,
                    Key::Char('<') => 90.0,
                    _ => -90.0,
                };
                self.turn_now(d, 'y', Pivot::Own);
            }
            Key::Char('t') => {
                let t = self.aim_tgt();
                if t.is_none() {
                    self.note("nothing under the cross");
                } else {
                    self.set_target(t);
                    let n = self.tgt_name(t.unwrap());
                    self.note(format!("◎ {n}"));
                }
            }
            Key::Tab => self.next_target(1),
            Key::BackTab => self.next_target(-1),
            Key::Esc => {
                if self.palette_open {
                    self.palette_open = false;
                } else if self.target.is_some() {
                    self.target = None;
                    if let Some(sh) = self.ship.as_mut() {
                        sh.steer = false;
                    }
                    self.note("free flight");
                } else if !self.sel.is_empty() {
                    self.sel.clear();
                } else if self.leave_group() {
                } else if self.store_open {
                    self.store_open = false;
                }
            }
            Key::Char('b') => match self.aim_obj().filter(|&i| self.in_scope(i)) {
                Some(i) => {
                    // (a group is selected and let go as one)
                    let unit = self.unit_of(i);
                    if self.sel.contains(&i) {
                        self.sel.retain(|s| !unit.contains(s));
                    } else {
                        self.sel.extend(unit.iter().filter(|u| !self.sel.contains(u)).copied().collect::<Vec<_>>());
                    }
                    let n = self.selected_units();
                    self.note(format!("{n} selected · G move · R turn · S size · K keep in the store · ^G group · Esc clears"));
                }
                None => self.sel.clear(),
            },
            Key::Char('m') => self.put_brush(),
            Key::Char('k') => self.keep(None, vec![]),
            Key::Char('7') => {
                if self.store_open && !self.store_focus {
                    self.store_focus = true;
                } else if self.store_open {
                    self.store_open = false;
                    self.store_focus = false;
                } else {
                    self.open_store();
                }
            }
            Key::Char('p') => {
                self.palette_open = !self.palette_open;
            }
            Key::Char('i') => self.pick_material(),
            Key::Char('X') | Key::Delete => self.delete(),
            Key::Ctrl('d') => self.duplicate(),
            Key::Ctrl('s') => self.command("/w"),
            Key::Char('u') | Key::Backspace => self.undo(),
            Key::Char('U') | Key::Ctrl('y') => self.redo(),
            Key::Char('o') => self.toggle_ghost(false),
            Key::Char('O') => self.toggle_ghost(true),
            Key::Char('/') => {
                self.solo = match (self.solo, self.aim_obj()) {
                    (Some(_), _) => None,
                    (None, Some(i)) => Some(i),
                    (None, None) => None,
                };
            }
            Key::Char('z') => self.zen = !self.zen,
            Key::Char('0') => self.orbit_key(),
            // ; ; (twice quickly): the stand here, or away from it
            Key::Char(';') if self.last_key.is_some_and(|(lk, t)| lk == Key::Char(';') && t.elapsed().as_millis() < 450) => {
                self.stand_command("");
                self.last_key = None;
                return;
            }
            Key::Char('l') => {
                self.scene.light = !self.scene.light;
                self.note(if self.scene.light { "light on" } else { "light off: only what glows shows" });
            }
            Key::Char('L') => {
                self.outline = !self.outline;
                self.note(format!("outline {}", if self.outline { "on" } else { "off" }));
            }
            Key::Char('c') => {
                self.scene.glow = !self.scene.glow;
                self.note(if self.scene.glow { "glow on: emitting faces light what is near them" } else { "glow off" });
            }
            // Q on a group goes into it (its parts are then handled one by one; Esc comes back out); on an object: the edit mode
            Key::Char('q') => {
                if !self.enter_group() {
                    self.enter_edit()
                }
            }
            Key::Ctrl('g') => self.group_now(None),
            Key::Left if self.player.is_some() => self.story_chapter(-1),
            Key::Right if self.player.is_some() => self.story_chapter(1),
            Key::Home if self.player.is_some() => self.story_seek(0.0),
            Key::End if self.player.is_some() => {
                let d = self.player.as_ref().map(|p| p.story.duration).unwrap_or(0.0);
                self.story_seek(d);
            }
            Key::Left => self.turn(-5.0 * DEG, 0.0),
            Key::Right => self.turn(5.0 * DEG, 0.0),
            Key::Up => self.turn(0.0, 5.0 * DEG),
            Key::Down => self.turn(0.0, -5.0 * DEG),
            Key::ShiftLeft => self.turn(-1.0 * DEG, 0.0),
            Key::ShiftRight => self.turn(1.0 * DEG, 0.0),
            Key::ShiftUp => self.turn(0.0, 1.0 * DEG),
            Key::ShiftDown => self.turn(0.0, -1.0 * DEG),
            Key::PageUp => self.dolly(0.15),
            Key::PageDown => self.dolly(-0.15),
            Key::Home => self.fit(),
            _ => {}
        }
        self.last_key = Some((k, Instant::now()));
    }

    pub fn mouse_ev(&mut self, b: u32, x: usize, y: usize, release: bool) {
        let motion = b & 32 != 0;
        let wheel = b & 64 != 0;
        let button = b & 3;
        let shift = b & 4 != 0;
        let ctrl = b & 16 != 0;
        if self.help_on {
            if wheel {
                let rows = self.size.1;
                self.help.scroll(if button == 0 { -3 } else { 3 }, rows);
            } else if !motion && !release && button == 0 && y == 0 {
                self.help.click(x);
            }
            self.dirty = true;
            return;
        }
        if self.gg_tag_mouse(b, x, y, release) || self.hud_mouse(b, x, y, release) {
            self.dirty = true;
            return;
        }
        let x0 = self.frame.as_ref().map(|f| f.x0).unwrap_or(0);
        let in_store = self.store_open && x < x0;
        if in_store {
            self.store_mouse(b, x, y, release);
            return;
        }
        let was = self.mouse;
        self.mouse = Some((x, y));
        if self.in_demo() && self.demo_mouse(b, x, y, release) {
            return;
        }
        if self.vv_mouse(b, release) {
            self.dirty = true;
            return;
        }
        if self.tool.is_none() && self.edit.is_none() && self.gg_mouse(b, release) {
            return;
        }
        if self.store_open && !motion && !release {
            self.store_focus = false;
        }
        if wheel {
            if self.tool.is_some() {
                let k = if button == 0 { Key::Right } else { Key::Left };
                self.tool_key(if matches!(self.tool.as_ref().map(|t| t.kind), Some(Kind::Size | Kind::Bevel)) { if button == 0 { Key::Up } else { Key::Down } } else { k });
                return;
            }
            if !self.stand_zoom(button == 0) {
                self.dolly(if button == 0 { 0.12 } else { -0.12 });
            }
            return;
        }
        let px = self.aim_px();
        // a tool follows the pointer; a click keeps it, the right button takes it back
        if let Some(t) = &mut self.tool {
            if let Some((ax, ay)) = px {
                let (ax, ay) = (ax as f64 + 0.5, ay as f64 + 0.5);
                if t.kind == Kind::Turn && t.m0 == t.m && motion {
                    // (the first move of a turn started on its pivot sets where it starts from)
                }
                t.m = (ax, ay);
                t.snap = shift;
            }
            if !motion && !release && button == 0 {
                self.confirm_tool();
            } else if !motion && !release && button == 2 {
                self.cancel_tool();
            } else {
                self.apply_tool();
            }
            return;
        }
        if motion {
            if let (Some(_), Some((fx, fy)), true) = (self.drag, self.fine, self.gpu) {
                if button == 0 {
                    // a window: the drag turns by the pixel, not by the cell
                    let (ox, oy) = self.drag_fine.unwrap_or((fx, fy));
                    let (dx, dy) = (fx - ox, fy - oy);
                    if dx != 0.0 || dy != 0.0 {
                        let k = self.cam.fov / (60.0 * DEG);
                        self.turn(dx * 3.0 * DEG * k, -dy * 6.0 * DEG * k);
                        self.drag_fine = Some((fx, fy));
                        self.drag = Some((x, y, true));
                    }
                    return;
                }
            }
            if let Some((dx0, dy0, _)) = self.drag {
                if button == 0 {
                    let (dx, dy) = (x as f64 - dx0 as f64, y as f64 - dy0 as f64);
                    if dx != 0.0 || dy != 0.0 {
                        let k = self.cam.fov / (60.0 * DEG);
                        self.turn(dx * 3.0 * DEG * k, -dy * 6.0 * DEG * k);
                        self.drag = Some((x, y, true));
                    }
                    return;
                }
            }
            // the object under the pointer lights up (with Ctrl+Alt held and the palette open: painted)
            let h = self.aim_obj();
            if h != self.hover {
                self.hover = h;
                self.dirty = true;
            }
            // the cursor follows the pointer: a new frame whenever it moved (it was drawn again only when it crossed onto
            // another object, so over one big object, the globe, it stood and jumped); the picture itself is the last one
            // (frame_key), only the overlays are drawn again
            if was != self.mouse || self.gpu {
                self.dirty = true;
            }
            if self.edit.is_some() {
                self.dirty = true;
            }
            return;
        }
        if button == 0 && !release {
            if ctrl {
                self.paint(shift);
                return;
            }
            self.drag = Some((x, y, false));
            self.drag_fine = self.fine;
            return;
        }
        if button == 2 && !release {
            // the right button: target what is under it
            if let Some(t) = self.aim_tgt() {
                self.set_target(Some(t));
                let n = self.tgt_name(t);
                self.note(format!("◎ {n}"));
            }
            return;
        }
        if release {
            if let Some((_, _, moved)) = self.drag.take() {
                if moved {
                    return;
                }
                let double = self.last_click.is_some_and(|(cx, cy, t)| cx == x && cy == y && t.elapsed().as_millis() < 400);
                self.last_click = Some((x, y, Instant::now()));
                let Some((px, py)) = px else { return };
                if self.edit.is_some() {
                    self.edit_click(px, py, shift);
                    return;
                }
                if double {
                    match self.aim_tgt() {
                        Some(t) => {
                            self.set_target(Some(t));
                            let n = self.tgt_name(t);
                            self.note(format!("◎ {n}"));
                        }
                        None => {
                            self.fit();
                        }
                    }
                    return;
                }
                // (a click takes the whole group; inside an entered group only what is in it)
                match self.aim_obj().filter(|&i| self.in_scope(i)) {
                    Some(i) if shift => {
                        let unit = self.unit_of(i);
                        if self.sel.contains(&i) {
                            self.sel.retain(|s| !unit.contains(s));
                        } else {
                            self.sel.extend(unit.iter().filter(|u| !self.sel.contains(u)).copied().collect::<Vec<_>>());
                        }
                    }
                    Some(i) => {
                        self.sel = self.unit_of(i);
                        let n = self.unit_name(i);
                        if self.sel.len() > 1 {
                            self.note(format!("group {n} · G move · R turn · S size · , . turn 15° · K keep · Shift+X delete · Q goes into it"));
                        } else {
                            self.note(format!("{n} · G move · R turn · S size · , . turn 15° · K keep · Shift+X delete"));
                        }
                    }
                    None => {
                        if let Some(t @ Tgt::Sky(_)) = self.aim_tgt() {
                            self.set_target(Some(t));
                            let n = self.tgt_name(t);
                            self.note(format!("◎ {n}"));
                        } else {
                            self.sel.clear();
                        }
                    }
                }
                self.dirty = true;
            }
        }
    }

    fn store_mouse(&mut self, b: u32, _x: usize, y: usize, release: bool) {
        let motion = b & 32 != 0;
        let wheel = b & 64 != 0;
        if wheel {
            let n = self.store_list().len();
            self.store_at = if b & 1 == 0 { self.store_at.saturating_sub(1) } else { (self.store_at + 1).min(n.saturating_sub(1)) };
            self.dirty = true;
            return;
        }
        if motion || release || b & 3 != 0 {
            return;
        }
        self.store_focus = true;
        // rows: 0 header, 1 find, 2… the list
        if y >= 2 {
            let k = self.store_top + y - 2;
            if k < self.store_list().len() {
                let double = self.store_at == k && self.last_click.is_some_and(|(_, cy, t)| cy == y && t.elapsed().as_millis() < 400);
                self.store_at = k;
                if double {
                    self.store_key(Key::Enter);
                }
            }
        }
        self.last_click = Some((0, y, Instant::now()));
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legal_shows_the_disclaimer() {
        let mut a = app("bridge");
        a.command("/legal hu");
        assert!(a.help_on);
        assert!(a.help.sections[a.help.at].2.contains("Felelősségi nyilatkozat"));
        a.command("/legal en");
        assert_eq!(a.help.sections[a.help.at].0, "DISCLAIMER.md");
        assert!(a.help.sections[a.help.at].2.contains("You are responsible for what you create"));
    }
    fn app(scene: &str) -> App {
        library_fixture();
        let mut a = App::new(load_scene(scene).unwrap(), Store::open(None));
        a.draw(100, 32);
        a
    }
    fn keys(a: &mut App, s: &str) {
        for c in s.chars() {
            a.key(match c {
                '\n' => Key::Enter,
                '\x1b' => Key::Esc,
                c => Key::Char(c),
            });
            a.draw(100, 32);
        }
    }
    /// the test copy of the model library (testdata/library: the models that used to be built in, and two more)
    fn library_fixture() -> std::path::PathBuf {
        let d = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/library"));
        std::env::set_var("SPI3DERR_LIBRARY", &d);
        // (and /import's sources: testdata/import; nothing goes to the network)
        std::env::set_var("SPI3DERR_ASSETS_LOCAL", concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/import"));
        d
    }
    fn wait_jobs(a: &mut App) {
        for _ in 0..500 {
            a.poll();
            if a.jobs.is_empty() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("a job did not finish");
    }

    #[test]
    fn the_cursor_follows_the_pointer_over_one_object_and_the_picture_is_kept() {
        let mut a = app("globe");
        a.draw(120, 44);
        let x0 = a.pic_rect.0;
        let mut redrawn = 0;
        for i in 0..10 {
            a.dirty = false;
            a.mouse_ev(35, x0 + 50 + i, 20, false);
            if a.dirty {
                redrawn += 1;
                a.draw(120, 44);
            }
        }
        assert_eq!(redrawn, 10, "every move over the globe draws the cursor again");
        assert!(a.frame_base.is_some(), "the terminal keeps the picture while only the pointer moves");
    }

    #[test]
    fn the_pointer_feels_the_see_through_sea_unless_o_lets_it_through() {
        let mut a = app("globe");
        let sea = a.scene.objects.iter().position(|o| o.name == "Ocean").unwrap();
        a.draw(120, 44);
        let fr = a.frame.as_ref().unwrap();
        // a pixel where the sea is the nearest surface
        let k = (0..fr.img.obj.len()).find(|&k| fr.img.obj[k] == sea as i32).expect("the sea is felt somewhere");
        let (x, y) = (k % fr.img.w, k / fr.img.w);
        assert_eq!(a.hit_at(x, y & !1).map(|h| h.0), Some(sea as i32));
        // the outline is off by default, as in spider-paint's picture
        assert!(!a.outline);
        // made a ghost (O): the pointer goes through it to what is behind (or nothing)
        a.scene.objects[sea].ghost = true;
        a.draw(120, 44);
        let fr = a.frame.as_ref().unwrap();
        assert!(!fr.img.obj.contains(&(sea as i32)));
    }

    /// `cargo test --release frame_bench -- --ignored --nocapture`: the whole frame (picture, overlays, panels) and the
    /// terminal diff, 240 frames turning 0.5° each, at 120 × 40 cells (as spi3derr--gpt6's --bench)
    #[test]
    #[ignore]
    fn frame_bench() {
        let (cols, rows): (usize, usize) = std::env::var("BENCH_SIZE").ok().and_then(|v| v.split_once('x').map(|(c, r)| (c.parse().unwrap(), r.parse().unwrap()))).unwrap_or((120, 40));
        for name in ["globe", "bridge", "command-bridge", "mechanics"] {
            let mut a = app(name);
            a.zen = true;
            let mut bytes = 0;
            let mut prev: Option<crate::term::Grid> = None;
            let (mut draw, mut diff) = (0.0, 0.0);
            let n = 240;
            for _ in 0..n {
                a.cam.yaw += 0.5 * DEG;
                let t = Instant::now();
                let g = a.draw(cols, rows + 1);
                draw += t.elapsed().as_secs_f64();
                let t = Instant::now();
                let s = crate::term::diff(prev.as_ref(), &g);
                diff += t.elapsed().as_secs_f64();
                bytes += s.len();
                prev = Some(g);
            }
            eprintln!("{name:16} {cols}×{rows} draw {:.2} ms/frame ({:.0} fps) · diff {:.3} ms · {} bytes/frame", draw * 1000.0 / n as f64, n as f64 / draw, diff * 1000.0 / n as f64, bytes / n);
        }
    }

    #[test]
    #[ignore]
    fn hover_bench() {
        let mut a = app("globe");
        a.draw(150, 57);
        a.dolly(0.12);
        a.dolly(0.12);
        a.draw(150, 57);
        let mut prev = Some(a.draw(150, 57));
        let mut bytes = 0;
        for x in 20..130 {
            a.mouse_ev(32 + 3, x + 1, 29, false);
            let g = a.draw(150, 57);
            bytes += crate::term::diff(prev.as_ref(), &g).len();
            prev = Some(g);
        }
        eprintln!("pointer across the globe: {} kB written, {} B a move", bytes / 1024, bytes / 110);
        for x in [20usize, 50, 75, 100, 130] {
            for y in [10usize, 28, 45] {
                a.mouse_ev(32 + 3, x + 1, y + 1, false);
                let t = Instant::now();
                for _ in 0..5 {
                    a.dirty = true;
                    a.draw(150, 57);
                }
                eprintln!("x {x:3} y {y:2}: {:.2} ms  hover {:?}", t.elapsed().as_secs_f64() * 200.0, a.hover);
            }
        }
    }

    #[test]
    fn load_with_no_name_lists_the_built_in_and_the_library_scenes() {
        library_fixture();
        let mut a = app("bridge");
        a.command("/l");
        assert!(a.picker.is_some());
        wait_jobs(&mut a);
        let all = a.picker_entries();
        assert_eq!(all.len(), MODELS.len() + 13);
        assert!(a.library_state.contains("13 library scenes"));
        let g = a.draw(100, 32);
        let text = crate::view::lines_of(&g).join("\n");
        assert!(text.contains("load a scene") && text.contains("LARK test lander") && text.contains("globe"));
        // typing finds, Enter opens it (off the drawing thread)
        keys(&mut a, "dock");
        assert_eq!(a.picker_list().len(), 1);
        keys(&mut a, "\n");
        assert!(a.picker.is_none());
        wait_jobs(&mut a);
        assert!(!a.scene.objects.is_empty());
        assert!(a.scene.file.is_none(), "a library scene is not saved over the cache");
        // Esc closes the list
        a.command("/l");
        keys(&mut a, "\x1b");
        assert!(a.picker.is_none());
    }

    #[test]
    fn import_finds_free_models_puts_one_down_and_m_puts_down_more() {
        let mut a = app("globe");
        let before = a.scene.objects.len();
        a.command("/import chair");
        wait_jobs(&mut a);
        let names: Vec<String> = a.picker_list().iter().map(|e| e.value.clone()).collect();
        assert!(names.contains(&"chair_A".to_string()) && names.contains(&"chair".to_string()), "{names:?}");
        let screen = crate::view::lines_of(&a.draw(110, 32)).join("\n");
        assert!(screen.contains("import: chair") && screen.contains("tri") && screen.contains("CC0-1.0"), "the list: {screen}");
        assert!(screen.contains("3dassets"), "the sources not reached are named");
        // typing narrows the list; Enter reads the model and puts it down at the cross
        keys(&mut a, "_a");
        assert_eq!(a.picker_list().len(), 1);
        a.key(Key::Enter);
        wait_jobs(&mut a);
        assert!(a.picker.is_none());
        assert_eq!(a.scene.objects.len(), before + 1);
        let o = a.scene.objects.last().unwrap();
        assert!(o.name.starts_with("chair_A"));
        assert_eq!(a.sel, vec![before], "it is the selection (G moves it)");
        let asset = o.extra.iter().find(|(k, _)| k == "asset").map(|(_, v)| v.clone()).unwrap();
        assert_eq!(asset.get("license").str(), Some("CC0-1.0"));
        assert_eq!(a.brush.as_deref(), Some("import:last"));
        // M: another one
        a.key(Key::Char('m'));
        assert_eq!(a.scene.objects.len(), before + 2);
        assert_ne!(a.scene.objects[before].name, a.scene.objects[before + 1].name);
        // saved with its source
        let saved = crate::json::stringify(&a.scene.to_json(), false);
        assert_eq!(saved.matches("\"asset\"").count(), 2);
        assert!(saved.contains("kaykit/furniture-bits-1.0/chair_A"));
        // a model file by its address, a molecule, a search with --max that finds nothing
        a.command(&format!("/import {}/models/kenney/food-kit/radish.obj", crate::import::OMNIMOD_BASE));
        wait_jobs(&mut a);
        assert!(a.scene.objects.last().unwrap().name.starts_with("radish"));
        let n = a.scene.objects.len();
        a.command("/import pdb:ETOH");
        wait_jobs(&mut a);
        assert_eq!(a.scene.objects.len(), n + 5, "three elements and two kinds of bonds");
        assert!(a.scene.material("pdb.bond-inferred").is_some());
        a.command("/import spaceship --max 10 --source omnimod");
        wait_jobs(&mut a);
        assert!(a.picker.is_none());
        let Line::Note { text, .. } = &a.line else { panic!("a note") };
        assert!(text.contains("nothing found"), "{text}");
    }

    #[test]
    fn import_without_words_browses_sources_then_categories_then_models() {
        let mut a = app("globe");
        let before = a.scene.objects.len();
        a.command("/import");
        let src: Vec<String> = a.picker_list().iter().map(|e| e.value.clone()).collect();
        assert_eq!(src, vec!["OmniMod", "Kenney", "KayKit", "3DAssets.dev", "Grab3D", "Poly Haven"], "the sources first");
        assert!(crate::view::lines_of(&a.draw(110, 30)).join("\n").contains("import: the sources"));
        a.key(Key::Enter); // OmniMod
        wait_jobs(&mut a);
        let cats: Vec<(String, String)> = a.picker_list().iter().map(|e| (e.value.clone(), e.kind.clone())).collect();
        assert!(cats.contains(&("furniture".into(), "2 models".into())), "its categories with their sizes: {cats:?}");
        assert!(crate::view::lines_of(&a.draw(110, 30)).join("\n").contains("import: omnimod · its categories"));
        keys(&mut a, "furn");
        a.key(Key::Enter);
        wait_jobs(&mut a);
        let models: Vec<String> = a.picker_list().iter().map(|e| e.value.clone()).collect();
        assert_eq!(models, vec!["chair_A", "chair"], "the category's models, the lighter first");
        // Esc: a step back each time, the cursor on where it was
        a.key(Key::Esc);
        assert!(matches!(a.picker.as_ref().and_then(|p| p.import.as_ref()).map(|i| &i.browse), Some(Browse::Categories { .. })));
        assert_eq!(a.picker_list()[a.picker.as_ref().unwrap().at].value, "furniture");
        a.key(Key::Esc);
        assert!(matches!(a.picker.as_ref().and_then(|p| p.import.as_ref()).map(|i| &i.browse), Some(Browse::Sources)));
        a.key(Key::Esc);
        assert!(a.picker.is_none());
        // --source straight to the categories; a model taken from a category is put down as from a search
        a.command("/import --source grab3d");
        wait_jobs(&mut a);
        assert_eq!(a.picker_list().iter().map(|e| e.value.clone()).collect::<Vec<_>>(), vec!["Props"]);
        a.key(Key::Enter);
        wait_jobs(&mut a);
        a.key(Key::Enter);
        wait_jobs(&mut a);
        assert_eq!(a.scene.objects.len(), before + 1);
        assert!(a.scene.objects.last().unwrap().name.starts_with("Sign"));
        // a source that does not answer says so
        a.command("/import --source 3dassets");
        wait_jobs(&mut a);
        assert!(a.picker.is_none());
        let Line::Note { text, .. } = &a.line else { panic!("a note") };
        assert!(text.contains("3dassets"), "{text}");
    }

    #[test]
    fn a_map_scene_reads_in_km_h_and_metres() {
        let mut a = app("globe");
        a.target = None;
        a.vel = [0.0; 3];
        a.key(Key::Char('w'));
        let plain = crate::view::lines_of(&a.draw(140, 30)).join("\n");
        assert!(plain.contains("u/s") && !plain.contains("km/h"), "{plain}");
        // the same scene saying it is in metres (an /area or OpenStreetMap scene)
        let mut j = a.scene.to_json();
        if let crate::json::Json::Obj(kv) = &mut j {
            kv.push(("unit".into(), crate::json::Json::str_of("m")));
        }
        let s = Scene::from_json(&j, "map.3draft").unwrap();
        assert!(s.metric());
        assert!(crate::json::stringify(&s.to_json(), false).contains("\"unit\":\"m\""), "the unit is saved back");
        a.scene = s;
        let map = crate::view::lines_of(&a.draw(140, 30)).join("\n");
        assert!(map.contains("km/h") && !map.contains("u/s"), "{map}");
        assert_eq!(crate::view::kmh(15.0), "54 km/h");
        assert_eq!(crate::view::metres(2350.0), "2.35 km");
        assert_eq!(crate::view::metres(380.4), "380 m");
        let mut m = Scene::empty("x");
        m.metadata = Some(crate::json::parse(r#"{"units":"metres"}"#).unwrap());
        assert!(m.metric(), "metadata.units metres (as /area writes it) is a map scene too");
    }

    #[test]
    fn the_flight_speeds_are_spider_paints() {
        let mut a = app("globe");
        a.target = None;
        a.vel = [0.0; 3];
        let u = a.unit;
        // a level more is 1.7 times faster (pace), the same on every axis: A D as fast as W S
        a.key(Key::Char('d'));
        a.key(Key::Char('d'));
        a.key(Key::Char('w'));
        a.key(Key::Char('w'));
        let v = a.flight();
        assert!((v[0] - v[2]).abs() < 1e-12 && (v[0] / u - 2.7).abs() < 1e-9, "{v:?}");
        let e0 = a.cam.eye;
        a.tick(0.5);
        let (r, _, f) = a.cam.basis();
        let d = sub(a.cam.eye, e0);
        assert!((dot(d, r) - dot(d, f)).abs() < 1e-9 && (dot(d, r) - 2.7 * u * 0.5).abs() < 1e-9);
        // with a target: A D swing round it at SWING rad/s a level, as fast near as far
        for far in [5.0, 50.0] {
            let mut a = app("globe");
            a.vel = [0.0; 3];
            a.target = Some(Tgt::Obj(0));
            let t = a.tgt_pos(Tgt::Obj(0)).unwrap();
            a.cam.eye = add(t, [0.0, 0.0, far]);
            a.cam.look_at(t);
            a.key(Key::Char('d'));
            let y0 = a.cam.yaw;
            a.tick(0.1);
            let turned = (a.cam.yaw - y0).abs();
            assert!((turned - SWING * 0.1).abs() < 0.002, "{far}: {turned}");
            assert!((len(sub(a.cam.eye, t)) - far).abs() < 1e-6 * far, "the distance stays");
        }
    }

    #[test]
    fn an_imported_group_keeps_its_members_together_under_a_fresh_name() {
        let mut a = app("globe");
        let l = crate::import::load(&crate::import::curl_fetch(), &crate::import::Ref::Id { source: "omnimod".into(), id: "kenney/nature-kit/tree_default".into() }, 1.0, None).unwrap();
        let many = l.parts.len() > 1;
        a.take_import(l);
        a.put_brush();
        let groups: Vec<String> = a.scene.objects.iter().filter_map(|o| o.extra.iter().find(|(k, _)| k == "group").and_then(|(_, v)| v.str().map(String::from))).collect();
        if many {
            let mut g = groups.clone();
            g.dedup();
            assert_eq!(g.len(), 2, "two trees, two groups: {groups:?}");
        }
    }

    #[test]
    fn the_store_shows_the_library_and_a_library_model_becomes_the_brush() {
        let mut a = app("globe");
        a.open_store();
        wait_jobs(&mut a);
        let lib: Vec<String> = a.store.items.iter().filter(|i| i.id.starts_with("lib:")).map(|i| i.name.clone()).collect();
        assert_eq!(lib.len(), 11, "the scenes of the library, not its story");
        assert!(lib.contains(&"lark-test".to_string()));
        // after the stock and before nothing: the library comes last
        let order = a.store.search("");
        assert!(a.store.items[*order.last().unwrap()].id.starts_with("lib:"));
        assert!(a.store.items[order[0]].id.starts_with("stock:"));
        // found by typing, Enter makes it the brush (here without the network: the local copy)
        a.store_q = "lark".into();
        a.store_at = 0;
        assert_eq!(a.store_item().as_deref(), Some("lib:lark-test"));
        a.key(Key::Enter);
        wait_jobs(&mut a);
        assert_eq!(a.brush.as_deref(), Some("lib:lark-test"));
        let (objs, _) = a.store.peek("lib:lark-test").unwrap();
        let mut b = objs[0].mesh.bounds();
        for o in &objs {
            let ob = o.mesh.bounds();
            b.min = [b.min[0].min(ob.min[0]), b.min[1].min(ob.min[1]), b.min[2].min(ob.min[2])];
        }
        assert!(b.min[1].abs() < 1e-9, "its foot at the origin");
        assert!(a.store.remove("lib:lark-test").is_err(), "the library is not ours to remove");
        let g = a.draw(100, 32);
        assert!(crate::view::lines_of(&g).join("\n").contains("library"));
    }

    #[test]
    fn a_story_plays_seeks_jumps_chapters_and_leaves() {
        let mut a = app("story:example");
        let p = a.player.as_ref().expect("a story is open");
        assert!(p.playing && p.cam && p.speed == 1.0);
        assert!(a.scene.objects.is_empty(), "nothing is built at 0 s");
        // the clock: 1.5 s later the block stands, and the story's camera is the view
        a.tick(1.5);
        assert_eq!(a.scene.objects.len(), 1);
        let want = a.player.as_ref().unwrap().story.camera_at(1500.0).eye;
        assert!((a.cam.eye[0] - want[0]).abs() < 1e-9 && want[0] < 4.0, "on its way round: {:?}", a.cam.eye);
        // /play 4: four times as fast; the move at 4 s comes after 0.7 s of the clock
        a.command("/play 4");
        a.tick(0.7);
        assert!(a.scene.objects[0].mesh.bounds().center[0] > 1.5);
        a.command("/play");
        assert!(!a.playing());
        a.command("/seek 8");
        assert!(a.scene.objects.is_empty(), "removed at 7 s");
        a.key(Key::Home);
        assert_eq!(a.player.as_ref().unwrap().t, 0.0);
        let g = a.draw(100, 30);
        let text = crate::view::lines_of(&g).join("\n");
        assert!(text.contains("0.0 / 9.0 s") && text.contains("This nine-second example"), "the status and the caption");
        // moving the camera by hand lets the story's camera go
        a.command("/play");
        a.turn(0.3, 0.0);
        a.tick(0.1);
        assert!(!a.player.as_ref().unwrap().cam);
        a.command("/cam");
        assert!(a.player.as_ref().unwrap().cam);
        // played to the end it stops; /leave keeps what stands as ordinary objects
        a.command("/seek 5");
        a.command("/leave");
        assert!(a.player.is_none() && a.scene.story.is_none());
        assert_eq!(a.scene.objects.len(), 1);
        a.command("/play 2");
        assert!(matches!(&a.line, Line::Note { text, .. } if text.contains("no story")));
    }

    #[test]
    fn load_by_name_finds_a_library_scene_and_merge_adds_it() {
        library_fixture();
        let mut a = app("globe");
        a.command("/l lark");
        wait_jobs(&mut a);
        assert_eq!(a.scene.name, "LARK test");
        let n = a.scene.objects.len();
        a.command("/merge dock");
        wait_jobs(&mut a);
        assert_eq!(a.scene.objects.len(), 2 * n);
        a.command("/l nothing-like-it");
        wait_jobs(&mut a);
        assert!(matches!(&a.line, Line::Note { text, .. } if text.contains("no scene")));
        assert_eq!(load_scene("lark-t").unwrap().name, "LARK test");
    }

    /// the cell of the picture where an object shows (its box's middle seen on the screen)
    /// a row of the grid as text
    fn lines_plain(a: &mut App, y: usize) -> String {
        let g = a.draw(100, 32);
        (0..g.w).map(|x| g.cells[y * g.w + x].ch).collect()
    }
    fn cell_of(a: &App, i: usize) -> (usize, usize) {
        let fr = a.frame.as_ref().unwrap();
        for y in 0..fr.img.h {
            for x in 0..fr.img.w {
                if fr.img.obj[y * fr.img.w + x] == i as i32 && y % 2 == 0 {
                    return (x + fr.x0, y / 2);
                }
            }
        }
        panic!("object {i} is not in the picture");
    }
    fn click(a: &mut App, (x, y): (usize, usize), shift: bool) {
        let b = if shift { 4 } else { 0 };
        a.mouse_ev(b, x, y, false);
        a.mouse_ev(b, x, y, true);
        a.draw(100, 32);
    }

    #[test]
    fn select_turn_and_take_back() {
        let mut a = app("bridge");
        let deck = a.scene.objects.iter().position(|o| o.name == "deck").unwrap();
        let before = a.scene.objects[deck].mesh.clone();
        let foot = before.bounds().foot();
        let c = cell_of(&a, deck);
        click(&mut a, c, false);
        assert_eq!(a.sel, vec![deck]);
        // R, 90 typed, Enter: a quarter turn round y about the foot
        keys(&mut a, "r90\n");
        assert!(a.tool.is_none());
        let m = &a.scene.objects[deck].mesh;
        for (p, q) in before.positions.iter().zip(&m.positions) {
            let want = rotate_about(*p, foot, [0.0, 1.0, 0.0], 90.0 * DEG);
            assert!(len(sub(want, *q)) < 1e-9);
        }
        // its size along x and z swapped
        let (b0, b1) = (before.bounds().size(), m.bounds().size());
        assert!((b0[0] - b1[2]).abs() < 1e-9 && (b0[2] - b1[0]).abs() < 1e-9);
        // U: back exactly
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[deck].mesh, before);
        // the arrow keys: 15° a press, Esc takes it back
        a.key(Key::Char('r'));
        a.key(Key::Right);
        a.key(Key::Right);
        assert!(a.tool.as_ref().unwrap().said.contains("+30°"), "{}", a.tool.as_ref().unwrap().said);
        a.key(Key::Esc);
        assert_eq!(a.scene.objects[deck].mesh, before);
        // , turns 15° at once, each round its own foot; Shift+U is redo
        keys(&mut a, ",");
        assert_ne!(a.scene.objects[deck].mesh, before);
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[deck].mesh, before);
        keys(&mut a, "U");
        assert_ne!(a.scene.objects[deck].mesh, before);
    }

    #[test]
    fn turn_axis_and_pivot_keys() {
        let mut a = app("bridge");
        let deck = a.scene.objects.iter().position(|o| o.name == "deck").unwrap();
        let before = a.scene.objects[deck].mesh.clone();
        let c = cell_of(&a, deck);
        click(&mut a, c, false);
        // X, then C: round x about the centre; the centre stays where it was
        keys(&mut a, "rxc180\n");
        let (c0, c1) = (before.bounds().center, a.scene.objects[deck].mesh.bounds().center);
        assert!(len(sub(c0, c1)) < 1e-9);
        assert_ne!(a.scene.objects[deck].mesh, before);
        // /rot -90 z own: by command
        a.command("/rot -90 z own");
        assert!(matches!(a.line, Line::Note { ref text, .. } if text.contains("-90°") && text.contains("about z")));
    }

    #[test]
    fn grab_along_an_axis_and_size() {
        let mut a = app("bridge");
        let deck = a.scene.objects.iter().position(|o| o.name == "deck").unwrap();
        let b0 = a.scene.objects[deck].mesh.bounds();
        let c = cell_of(&a, deck);
        click(&mut a, c, false);
        keys(&mut a, "ggy2\n");
        let b1 = a.scene.objects[deck].mesh.bounds();
        assert!((b1.min[1] - b0.min[1] - 2.0).abs() < 1e-9 && (b1.min[0] - b0.min[0]).abs() < 1e-9);
        keys(&mut a, "s2\n");
        let b2 = a.scene.objects[deck].mesh.bounds();
        assert!((b2.size()[0] - 2.0 * b1.size()[0]).abs() < 1e-9);
        assert!((b2.min[1] - b1.min[1]).abs() < 1e-9, "sized from its foot");
    }

    #[test]
    fn edit_mode_push_out_and_delete() {
        let mut a = app("bridge");
        a.command("/new");
        a.draw(100, 32);
        keys(&mut a, "q");
        let o = a.edit.as_ref().unwrap().obj;
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 6);
        // the face in the middle of the picture
        let (cx, cy) = cell_of(&a, o);
        let _ = (cx, cy);
        let fr = a.frame.as_ref().unwrap();
        let (w, h) = (fr.img.w, fr.img.h);
        click(&mut a, (w / 2, h / 4), false);
        assert_eq!(a.edit.as_ref().unwrap().sel.faces.len(), 1);
        keys(&mut a, "e1\n");
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 10);
        let b = a.scene.objects[o].mesh.bounds().size();
        let mut s = [b[0], b[1], b[2]];
        s.sort_by(|x, y| x.partial_cmp(y).unwrap());
        assert!((s[2] - 2.0).abs() < 1e-9, "{s:?}");
        // all points, then delete: the object goes with its last face
        keys(&mut a, "1a");
        a.key(Key::Char('X'));
        assert!(a.edit.is_none());
        assert!(a.scene.objects.is_empty());
        keys(&mut a, "u");
        assert_eq!(a.scene.objects.len(), 1);
    }

    #[test]
    fn ctrl_b_bevels_the_lines_of_the_selected_face_typed_and_with_segments() {
        let mut a = app("bridge");
        a.command("/new");
        a.draw(100, 32);
        keys(&mut a, "q");
        let o = a.edit.as_ref().unwrap().obj;
        let fr = a.frame.as_ref().unwrap();
        let (w, h) = (fr.img.w, fr.img.h);
        click(&mut a, (w / 2, h / 4), false);
        assert_eq!(a.edit.as_ref().unwrap().sel.faces.len(), 1);
        a.key(Key::Ctrl('b'));
        assert_eq!(a.tool.as_ref().map(|t| t.kind), Some(Kind::Bevel));
        assert_eq!(a.tool.as_ref().unwrap().lines.len(), 4);
        // ↑ ↑: three segments; 0.1 typed; Enter keeps it
        a.key(Key::Up);
        a.key(Key::Up);
        keys(&mut a, "0.1\n");
        assert!(a.tool.is_none());
        let m = &a.scene.objects[o].mesh;
        // 6 faces + 4 strips of 3 rows (the corners go into the side faces), still closed
        assert!(m.faces.len() >= 6 + 12, "{}", m.faces.len());
        let mut dir = std::collections::HashSet::new();
        for f in &m.faces {
            for k in 0..f.v.len() {
                assert!(dir.insert((f.v[k], f.v[(k + 1) % f.v.len()])));
            }
        }
        assert!(dir.iter().all(|&(x, y)| dir.contains(&(y, x))), "closed");
        assert!(a.edit.as_ref().unwrap().sel.is_empty(Mode::Faces));
        // U takes it back
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 6);
        // Esc in the middle takes it back too
        click(&mut a, (w / 2, h / 4), false);
        a.key(Key::Ctrl('b'));
        keys(&mut a, "0.2");
        assert!(a.scene.objects[o].mesh.faces.len() > 6);
        a.key(Key::Esc);
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 6);
    }

    #[test]
    fn the_blade_y_y_lies_on_the_surface_and_cuts_the_smaller_part_away() {
        let mut a = app("bridge");
        a.command("/new");
        a.draw(100, 32);
        keys(&mut a, "q");
        let o = a.edit.as_ref().unwrap().obj;
        keys(&mut a, "q");
        let v0 = crate::blade::measure(&a.scene.objects[o].mesh);
        // the cross above the middle: the cut runs across the cube's upper part
        let fr = a.frame.as_ref().unwrap();
        let (w, h) = (fr.img.w, fr.img.h);
        let (cx, cy) = (w / 2, h / 2 - h / 10);
        a.mouse = Some((a.pic_rect.0 + cx, cy / 2));
        a.draw(100, 32);
        keys(&mut a, "yy");
        assert!(a.blade.is_some());
        let p = a.blade_pose().expect("the blade lies on the cube");
        assert_eq!(p.obj, o);
        keys(&mut a, ".");
        let m = &a.scene.objects[o].mesh;
        assert!(crate::blade::closed(m), "the cut solid stays closed");
        let v1 = crate::blade::measure(m);
        assert!(v1 < v0 - 1e-6 && v1 > v0 * 0.5 - 1e-6, "{v0} -> {v1}");
        keys(&mut a, "u");
        assert!((crate::blade::measure(&a.scene.objects[o].mesh) - v0).abs() < 1e-9);
        // Esc: away
        a.key(Key::Esc);
        assert!(a.blade.is_none());
    }

    #[test]
    fn ctrl_d_in_the_edit_mode_doubles_the_selected_face_and_esc_takes_it_back() {
        let mut a = app("bridge");
        a.command("/new");
        a.draw(100, 32);
        keys(&mut a, "q");
        let o = a.edit.as_ref().unwrap().obj;
        let fr = a.frame.as_ref().unwrap();
        let (w, h) = (fr.img.w, fr.img.h);
        click(&mut a, (w / 2, h / 4), false);
        a.key(Key::Ctrl('d'));
        assert_eq!(a.tool.as_ref().map(|t| t.kind), Some(Kind::Grab));
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 7);
        assert_eq!(a.scene.objects[o].mesh.positions.len(), 12);
        let nf = a.edit.as_ref().unwrap().sel.faces.clone();
        assert_eq!(nf, vec![6]);
        a.key(Key::Esc);
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 6);
        // Enter keeps it
        click(&mut a, (w / 2, h / 4), false);
        a.key(Key::Ctrl('d'));
        a.key(Key::Enter);
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 7);
    }

    #[test]
    fn stand_walks_on_the_ground_up_a_step_and_esc_ends_it() {
        let mut a = app("bridge");
        a.command("/new");
        a.scene.objects.push(Object::new("ground", Mesh::cube([200.0, 1.0, 200.0], [0.0, -0.5, 0.0], "m", "#556655")));
        a.scene.objects.push(Object::new("step", Mesh::cube([4.0, 0.3, 4.0], [0.0, 0.15, -4.0], "m", "#887766")));
        a.cam.eye = [0.0, 10.0, 0.0];
        a.cam.yaw = 0.0;
        a.cam.pitch = -0.6;
        a.draw(100, 32);
        a.command("/stand");
        assert!(a.walk.is_none() && a.stand.is_some(), "/stand only looks round");
        assert_eq!(a.cam.eye, [0.0, 10.0, 0.0], "from where it is");
        a.command("/stand off");
        a.command("/walk");
        assert!(a.walk.is_some());
        assert!((a.cam.eye[1] - 1.62).abs() < 1e-6, "{:?}", a.cam.eye);
        assert!(a.cam.pitch.abs() < 1e-9, "looking level");
        // W: a steady walk forward (-z), onto the 0.3 m step
        keys(&mut a, "w");
        for _ in 0..30 {
            a.tick(0.1);
        }
        let e = a.cam.eye;
        assert!((e[2] + 4.2).abs() < 0.05, "3 s at 1.4 m/s: {e:?}");
        assert!((e[1] - 1.92).abs() < 1e-6, "on the step: {e:?}");
        // Space stops, Esc ends it
        keys(&mut a, " ");
        a.tick(1.0);
        assert!((a.cam.eye[2] - e[2]).abs() < 1e-9);
        a.key(Key::Esc);
        assert!(a.walk.is_none());
        // . . does the same as /stand
        a.cam.eye = [0.0, 30.0, 10.0];
        keys(&mut a, "..");
        assert!(a.walk.is_some() && (a.cam.eye[1] - 1.62).abs() < 1e-6);
    }

    #[test]
    fn a_locked_model_cannot_be_deleted_moved_or_edited_until_unlocked() {
        let mut a = app("bridge");
        a.command("/new");
        a.scene.objects.push(Object::new("base", Mesh::cube([2.0; 3], [0.0, 0.0, 0.0], "m", "#556655")));
        a.cam.eye = [0.0, 1.0, 6.0];
        a.cam.look_at([0.0, 0.0, 0.0]);
        a.draw(100, 32);
        a.command("/lock");
        assert!(a.scene.objects[0].locked());
        a.key(Key::Char('X'));
        assert_eq!(a.scene.objects.len(), 1);
        keys(&mut a, "q");
        assert!(a.edit.is_none());
        a.key(Key::Char('g'));
        assert!(a.tool.is_none());
        // saved with the scene
        assert!(a.scene.objects[0].extra.iter().any(|(k, _)| k == "locked"));
        a.command("/unlock");
        a.key(Key::Char('X'));
        assert!(a.scene.objects.is_empty());
    }

    /// The pointer pressed, dragged and let go at picture pixels (through the terminal's cells).
    fn gg_drag(a: &mut App, from: (f64, f64), to: (f64, f64), alt: bool) {
        let x0 = a.pic_rect.0;
        let cell = |p: (f64, f64)| (x0 + p.0 as usize + 1, (p.1 / 2.0) as usize + 1);
        let m = if alt { 8 } else { 0 };
        let (fx, fy) = cell(from);
        a.event(Ev::Mouse { b: m, x: fx, y: fy, release: false });
        let (tx, ty) = cell(to);
        if (tx, ty) != (fx, fy) {
            a.event(Ev::Mouse { b: 32 + m, x: (fx + tx) / 2, y: (fy + ty) / 2, release: false });
            a.draw(100, 32);
            a.event(Ev::Mouse { b: 32 + m, x: tx, y: ty, release: false });
            a.draw(100, 32);
        }
        a.event(Ev::Mouse { b: 3 + m, x: tx, y: ty, release: true });
        a.draw(100, 32);
    }

    #[test]
    fn the_gg_gizmo_moves_on_the_surface_turns_sizes_and_copies() {
        use crate::gizmo::Handle;
        let mut a = app("bridge");
        a.command("/new");
        a.scene.objects.push(Object::new("ground", Mesh::cube([40.0, 1.0, 40.0], [0.0, -0.5, 0.0], "m", "#556655")));
        a.scene.objects.push(Object::new("box", Mesh::cube([1.0, 1.0, 1.0], [0.0, 0.5, 0.0], "m", "#aa7744")));
        a.cam.eye = [0.0, 4.0, 8.0];
        a.cam.look_at([0.0, 0.5, 0.0]);
        a.draw(100, 32);
        keys(&mut a, "g");
        let g = a.gg.clone().expect("the gizmo is on");
        assert_eq!(g.obj, 1);
        assert!(len(sub(g.f, [0.0, 0.0, 0.0])) < 1e-6, "{:?}", g.f);
        assert!(len(sub(g.n, [0.0, 1.0, 0.0])) < 1e-6);
        assert!(a.tool.is_none(), "no free move with it");
        // an arrow: along it, the foot staying on the ground
        let h = a.gg_handle_px(Handle::Arrow(0)).unwrap();
        let tip = a.gg_handle_px(Handle::Dot).unwrap();
        let dir = (h.0 - tip.0, h.1 - tip.1);
        gg_drag(&mut a, h, (h.0 + dir.0 * 1.5, h.1 + dir.1 * 1.5), false);
        let b = a.scene.objects[1].mesh.bounds();
        assert!(b.min[1].abs() < 1e-6, "on the ground: {:?}", b.min);
        assert!(len(sub(b.foot(), [0.0, 0.0, 0.0])) > 0.3, "moved: {:?}", b.foot());
        let moved = a.scene.objects[1].mesh.clone();
        // ▲: a click makes it 10 % bigger about its foot
        let up = a.gg_handle_px(Handle::Grow).unwrap();
        gg_drag(&mut a, up, up, false);
        let s = a.scene.objects[1].mesh.bounds().size();
        assert!((s[1] - 1.1).abs() < 1e-6, "{s:?}");
        // U takes the step back
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[1].mesh, moved);
        // ▼ dragged down: it keeps shrinking all the way (it never turns into a grow or a lean on the way)
        a.mouse = None;
        a.draw(100, 32);
        keys(&mut a, "g");
        let dn = a.gg_handle_px(Handle::Shrink).unwrap();
        let x0 = a.pic_rect.0;
        let cell = |p: (f64, f64)| (x0 + p.0 as usize + 1, (p.1 / 2.0) as usize + 1);
        let (cx, cy) = cell(dn);
        a.event(Ev::Mouse { b: 0, x: cx, y: cy, release: false });
        let go = a.gg.as_ref().unwrap().obj;
        let before = a.scene.objects[go].mesh.clone();
        let mut last = before.bounds().size()[1];
        for k in 1..=4 {
            a.event(Ev::Mouse { b: 32, x: cx, y: cy + 2 * k, release: false });
            a.draw(100, 32);
            assert_eq!(a.gg.as_ref().unwrap().drag.as_ref().unwrap().handle, Handle::Shrink);
            let h = a.scene.objects[go].mesh.bounds().size()[1];
            assert!(h < last, "step {k}: {h} after {last}");
            last = h;
        }
        a.event(Ev::Mouse { b: 3, x: cx, y: cy + 8, release: true });
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[go].mesh, before);
        // Alt + the dot: a copy is dragged away, the original stays
        a.mouse = None; // (the cross in the middle again: on the box)
        a.draw(100, 32);
        keys(&mut a, "g");
        assert!(a.gg.is_some());
        let n0 = a.scene.objects.len();
        let d = a.gg_handle_px(Handle::Dot).unwrap();
        gg_drag(&mut a, d, (d.0 + 12.0, d.1 + 6.0), true);
        assert_eq!(a.scene.objects.len(), n0 + 1);
        assert_eq!(a.scene.objects[1].mesh, moved);
        assert!(a.scene.objects[n0].mesh.bounds().min[1].abs() < 1e-6);
        // Ctrl+D: a copy beside it
        a.key(Key::Ctrl('d'));
        assert_eq!(a.scene.objects.len(), n0 + 2);
        assert_eq!(a.gg.as_ref().unwrap().obj, n0 + 1);
        // Esc: off
        a.key(Key::Esc);
        assert!(a.gg.is_none());
    }

    /// two boxes and a ball-ish box on a ground: `table` = top + leg (a group), `lamp` loose
    fn grouped() -> App {
        let mut a = app("bridge");
        a.command("/new");
        a.scene.objects.push(Object::new("ground", Mesh::cube([40.0, 1.0, 40.0], [0.0, -0.5, 0.0], "m", "#556655")));
        a.scene.objects.push(Object::new("top", Mesh::cube([2.0, 0.2, 1.0], [0.0, 1.0, 0.0], "m", "#aa7744")));
        a.scene.objects.push(Object::new("leg", Mesh::cube([0.2, 0.9, 0.2], [0.0, 0.45, 0.0], "m", "#aa7744")));
        a.scene.objects.push(Object::new("lamp", Mesh::cube([0.3, 0.6, 0.3], [3.0, 0.3, 0.0], "m", "#ffee88")));
        a.scene.objects[0].set_locked(true);
        a.scene.objects[1].set_group(Some("table".into()));
        a.scene.objects[2].set_group(Some("table".into()));
        a.cam.eye = [0.0, 4.0, 9.0];
        a.cam.look_at([0.0, 0.8, 0.0]);
        a.draw(100, 32);
        a
    }

    #[test]
    fn a_group_is_handled_as_one_object() {
        let mut a = grouped();
        // a click on a member selects the whole group; the status line counts it as one
        let c = cell_of(&a, 1);
        click(&mut a, c, false);
        assert_eq!(a.sel, vec![1, 2]);
        assert_eq!(a.selected_units(), 1);
        assert_eq!(a.unit_name(2), "table");
        // G along x, typed: both members move by the same
        let before: Vec<Mesh> = a.scene.objects.iter().map(|o| o.mesh.clone()).collect();
        keys(&mut a, "ggx2\n");
        for i in [1, 2] {
            let d = sub(a.scene.objects[i].mesh.bounds().center, before[i].bounds().center);
            assert!(len(sub(d, [2.0, 0.0, 0.0])) < 1e-9, "{i}: {d:?}");
        }
        assert_eq!(a.scene.objects[3].mesh, before[3]);
        keys(&mut a, "u");
        // , turns the group about the foot of the whole group, not each part about its own
        keys(&mut a, "<");
        let leg = a.scene.objects[2].mesh.bounds().center;
        let top = a.scene.objects[1].mesh.bounds();
        assert!(len(sub([leg[0], 0.0, leg[2]], [0.0; 3])) < 1e-9 && (top.size()[2] - 2.0).abs() < 1e-9, "{leg:?} {:?}", top.size());
        keys(&mut a, "u");
        // Ctrl+D: a copy of the whole group under a fresh group name, beside the original in the tree
        a.key(Key::Ctrl('d'));
        a.key(Key::Enter);
        assert_eq!(a.scene.objects.len(), 6);
        assert_eq!((a.scene.objects[4].group(), a.scene.objects[5].group()), ("table-1", "table-1"));
        assert_eq!(a.sel, vec![4, 5]);
        // Shift+X deletes the whole copy
        a.key(Key::Char('X'));
        assert_eq!(a.scene.objects.len(), 4);
        // Tab stops once at the group
        a.sel.clear();
        let mut stops = vec![];
        for _ in 0..3 {
            a.key(Key::Tab);
            stops.push(a.tgt_name(a.target.unwrap()));
        }
        stops.sort();
        assert_eq!(stops, ["ground", "lamp", "table"]);
        a.key(Key::Esc);
        // /lock locks all of it
        a.target = Some(Tgt::Obj(2));
        a.command("/lock");
        assert!(a.scene.objects[1].locked() && a.scene.objects[2].locked() && !a.scene.objects[3].locked());
        a.command("/unlock");
        assert!(!a.scene.objects[1].locked());
    }

    #[test]
    fn groups_nest_are_entered_left_and_taken_apart() {
        let mut a = grouped();
        // table + lamp → room (the table goes in whole)
        a.sel = vec![1, 3];
        a.command("/group room");
        assert_eq!(a.scene.objects.iter().map(|o| o.group().to_string()).collect::<Vec<_>>(), ["", "room/table", "room/table", "room"]);
        assert_eq!(a.unit_of(3), vec![1, 2, 3]);
        assert!(a.groups_text().contains("room(table(2 objects), 1 object)"), "{}", a.groups_text());
        a.sel.clear();
        // Q on it goes into it: there the table is one unit and the lamp another
        a.draw(100, 32);
        keys(&mut a, "q");
        assert_eq!(a.scope, ["room"]);
        assert!(a.edit.is_none());
        assert_eq!(a.unit_of(1), vec![1, 2]);
        assert_eq!(a.unit_of(3), vec![3]);
        // a thing put down inside lands in the entered group
        keys(&mut a, "q");
        assert_eq!(a.scope, ["room", "table"]);
        assert_eq!(a.unit_of(1), vec![1]);
        // Esc comes out a level at a time
        a.key(Key::Esc);
        assert_eq!(a.scope, ["room"]);
        // /ungroup takes the table apart by one level: its parts are the room's own now
        a.sel = vec![1];
        a.command("/ungroup");
        assert_eq!(a.scene.objects[1].group(), "room");
        assert_eq!(a.scene.objects[2].group(), "room");
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[1].group(), "room/table");
        a.sel.clear();
        a.key(Key::Esc);
        assert!(a.scope.is_empty());
        // deleting the entered group leaves no dangling scope
        a.scope = vec!["room".into()];
        a.sel = vec![1, 2, 3];
        a.scope.clear();
        a.key(Key::Char('X'));
        assert_eq!(a.scene.objects.len(), 1);
    }

    #[test]
    fn the_gg_gizmo_takes_the_whole_group() {
        use crate::gizmo::Handle;
        let mut a = grouped();
        keys(&mut a, "g");
        let g = a.gg.clone().expect("the gizmo is on");
        assert_eq!(g.objs, vec![1, 2]);
        assert!(len(sub(g.f, [0.0, 0.0, 0.0])) < 1e-6, "the foot of the whole table: {:?}", g.f);
        let before: Vec<V3> = [1, 2].iter().map(|&i| a.scene.objects[i].mesh.bounds().center).collect();
        let h = a.gg_handle_px(Handle::Arrow(0)).unwrap();
        let dot = a.gg_handle_px(Handle::Dot).unwrap();
        gg_drag(&mut a, h, (h.0 + (h.0 - dot.0), h.1 + (h.1 - dot.1)), false);
        let d1 = sub(a.scene.objects[1].mesh.bounds().center, before[0]);
        let d2 = sub(a.scene.objects[2].mesh.bounds().center, before[1]);
        assert!(len(d1) > 0.3 && len(sub(d1, d2)) < 1e-9, "{d1:?} {d2:?}");
        // Ctrl+D: the copy is a whole group, the gizmo on it
        a.key(Key::Ctrl('d'));
        assert_eq!(a.scene.objects.len(), 6);
        assert_eq!(a.gg.as_ref().unwrap().objs, vec![4, 5]);
        assert_eq!(a.scene.objects[4].group(), "table-1");
    }

    #[test]
    fn the_free_gizmo_moves_sizes_and_turns_along_the_models_axes() {
        use crate::gizmo::Handle;
        let mut a = grouped();
        // (U takes the gizmo off with the step: G G puts it on again, with the tool it had)
        let regg = |a: &mut App| {
            a.mouse = None;
            a.draw(100, 32);
            std::thread::sleep(std::time::Duration::from_millis(500));
            keys(a, "g");
            assert!(a.gg.is_some());
        };
        // \ chooses the free gizmo (ű on a Hungarian keyboard), G G puts it on the whole group
        a.key(Key::Char('\\'));
        assert!(a.gg_free);
        keys(&mut a, "g");
        let g = a.gg.clone().expect("the gizmo is on");
        assert!(g.free && g.local && !g.shape);
        assert_eq!(g.objs, vec![1, 2]);
        let c0 = a.bounds_of(&[1, 2]).unwrap().center;
        assert!(len(sub(g.c, c0)) < 1e-9);
        // an arrow moves it along its line only, nothing follows a surface
        let ax = g.ax[0];
        let h = a.gg_handle_px(Handle::FAxis(0)).unwrap();
        let dot_px = a.gg_handle_px(Handle::FDot).unwrap();
        gg_drag(&mut a, h, (h.0 + (h.0 - dot_px.0) * 0.6, h.1 + (h.1 - dot_px.1) * 0.6), false);
        let by = sub(a.bounds_of(&[1, 2]).unwrap().center, c0);
        let t = dot(by, ax);
        assert!(t > 0.2 && len(sub(by, mul(ax, t))) < 1e-9, "along its own axis: {by:?} {ax:?}");
        assert!(len(sub(a.gg.as_ref().unwrap().c, add(c0, by))) < 1e-9, "the gizmo went with it");
        keys(&mut a, "u");
        regg(&mut a);
        // s and the down arrow stay the flight's (back), they do not bring the size on
        a.vel = [0.0; 3];
        a.key(Key::Char('s'));
        assert!(!a.gg.as_ref().unwrap().shape && a.tool.is_none() && a.vel[2] < 0.0, "{:?}", a.vel);
        a.key(Key::Down);
        assert!(!a.gg.as_ref().unwrap().shape && a.vel[2] < 0.0);
        a.key(Key::Char(' '));
        // ' (á): turn + size. An arrow's bar sizes along that line only
        a.key(Key::Char('á'));
        assert!(a.gg.as_ref().unwrap().shape);
        a.key(Key::Char('g'));
        assert!(!a.gg.as_ref().unwrap().shape, "g: move again");
        std::thread::sleep(std::time::Duration::from_millis(500)); // (not a second G of G G)
        a.key(Key::Char('\''));
        assert!(a.gg.as_ref().unwrap().shape);
        a.draw(100, 32);
        let span = |a: &App, d: V3| {
            let v: Vec<f64> = [1, 2].iter().flat_map(|&i| a.scene.objects[i].mesh.positions.iter()).map(|p| dot(*p, d)).collect();
            v.iter().cloned().fold(f64::NEG_INFINITY, f64::max) - v.iter().cloned().fold(f64::INFINITY, f64::min)
        };
        let g = a.gg.clone().unwrap();
        let (w0, h0) = (span(&a, g.ax[0]), span(&a, g.ax[1]));
        let h = a.gg_handle_px(Handle::FAxis(0)).unwrap();
        let dot_px = a.gg_handle_px(Handle::FDot).unwrap();
        gg_drag(&mut a, h, (h.0 + (h.0 - dot_px.0), h.1 + (h.1 - dot_px.1)), false);
        let (w1, h1) = (span(&a, g.ax[0]), span(&a, g.ax[1]));
        assert!(w1 / w0 > 1.5 && w1 / w0 < 2.5 && (h1 - h0).abs() < 1e-9, "{w0} → {w1}, {h0} → {h1}");
        keys(&mut a, "u");
        regg(&mut a);
        // a ring turns it round its axis, the middle stays
        a.gg_tool(true);
        a.draw(100, 32);
        let before = a.scene.objects[1].mesh.clone();
        let r = a.gg_handle_px(Handle::FRing(1)).unwrap();
        let dot_px = a.gg_handle_px(Handle::FDot).unwrap();
        let (vx, vy) = (r.0 - dot_px.0, r.1 - dot_px.1);
        gg_drag(&mut a, r, (dot_px.0 - vy, dot_px.1 + vx * 0.5), false);
        assert_ne!(a.scene.objects[1].mesh, before);
        assert!(len(sub(a.bounds_of(&[1, 2]).unwrap().center, c0)) < 0.3);
        keys(&mut a, "u");
        regg(&mut a);
        // the keys for the pointer: [local] ↔ [global], [X] keeps the dot to x, [+] a copy beside it
        let x0 = a.pic_rect.0;
        let press = |a: &mut App, id: &str| {
            let t = a.gg_tags(a.pic_rect.2).into_iter().find(|t| t.4 == id).unwrap();
            a.mouse_ev(0, x0 + t.1 + 1, t.2, false);
            a.mouse_ev(0, x0 + t.1 + 1, t.2, true);
            a.draw(100, 32);
        };
        press(&mut a, "frame");
        assert!(!a.gg.as_ref().unwrap().local);
        press(&mut a, "x");
        assert_eq!(a.gg.as_ref().unwrap().lock, Some(0));
        press(&mut a, "tool");
        assert!(a.gg.as_ref().unwrap().shape);
        press(&mut a, "tool");
        assert!(!a.gg.as_ref().unwrap().shape);
        let d = a.gg_handle_px(Handle::FDot).unwrap();
        gg_drag(&mut a, d, (d.0 + 14.0, d.1 + 5.0), false);
        let by = sub(a.bounds_of(&[1, 2]).unwrap().center, c0);
        assert!(by[0].abs() > 0.1 && by[1].abs() < 1e-9 && by[2].abs() < 1e-9, "the world's x only: {by:?}");
        press(&mut a, "copy");
        assert_eq!(a.scene.objects.len(), 6);
        assert_eq!(a.gg.as_ref().unwrap().objs, vec![4, 5]);
        // the help is one line at the top in the middle; zen hides it, the gizmo stays
        let row = |a: &mut App| lines_plain(a, 2);
        assert!(row(&mut a).contains("free gizmo, move"), "{:?}", row(&mut a));
        a.zen = true;
        assert!(!row(&mut a).contains("free gizmo"));
        assert!(a.gg.is_some());
        a.zen = false;
        // \: the standing gizmo again, on the same model
        a.key(Key::Char('ű'));
        assert!(!a.gg_free && a.gg.as_ref().is_some_and(|g| !g.free && g.objs == vec![4, 5]));
        assert!(row(&mut a).contains("ring turns"));
    }

    /// pictures of the group marks and the two gizmos, for the eye (cargo test --release shots -- --ignored)
    #[test]
    #[ignore]
    fn shots() {
        let save = |a: &mut App, name: &str| {
            a.draw(240, 80);
            let fr = a.frame.as_ref().unwrap();
            let p = crate::mcp::png(fr.img.w, fr.img.h, &fr.img.rgb);
            std::fs::write(format!("/tmp/rr-{name}.png"), p).unwrap();
        };
        let mut a = grouped();
        a.sel = vec![1, 2, 3];
        a.target = Some(Tgt::Obj(1));
        save(&mut a, "sel");
        a.sel.clear();
        a.target = None;
        a.draw(240, 80);
        keys(&mut a, "g");
        save(&mut a, "stand");
        a.key(Key::Char('ű'));
        save(&mut a, "free-move");
        a.key(Key::Char('á'));
        save(&mut a, "free-shape");
    }

    /// A 1 m cube of wood in the middle of the picture, on nothing.
    fn one_cube() -> App {
        let mut a = app("bridge");
        a.command("/new");
        a.scene.objects.push(Object::new("box", Mesh::cube([1.0; 3], [0.0; 3], "wood", "#8a5a36")));
        a.cam.eye = [0.0, 0.0, 4.0];
        a.cam.look_at([0.0; 3]);
        a.command("/mat wood");
        a.draw(100, 32);
        a
    }

    #[test]
    fn g_is_the_gizmo_and_g_g_the_free_move() {
        let mut a = one_cube();
        keys(&mut a, "g");
        assert!(a.gg.is_some() && a.tool.is_none());
        keys(&mut a, "g");
        assert!(a.gg.is_none() && matches!(a.tool.as_ref().map(|t| t.kind), Some(Kind::Grab)));
        a.key(Key::Esc);
        // a slow second G takes the gizmo off
        keys(&mut a, "g");
        a.g_at = Some(Instant::now() - std::time::Duration::from_secs(1));
        keys(&mut a, "g");
        assert!(a.gg.is_none() && a.tool.is_none());
        // what is selected gets one gizmo together, and moves together
        a.scene.objects.push(Object::new("other", Mesh::cube([1.0; 3], [2.0, 0.0, 0.0], "wood", "#8a5a36")));
        a.sel = vec![0, 1];
        keys(&mut a, "g");
        assert_eq!(a.gg.as_ref().unwrap().objs, vec![0, 1]);
        keys(&mut a, "gx2\n");
        assert!((a.scene.objects[1].mesh.bounds().center[0] - 4.0).abs() < 1e-9 && (a.scene.objects[0].mesh.bounds().center[0] - 2.0).abs() < 1e-9);
    }

    #[test]
    fn materials_make_walls_frames_and_smooth_surfaces_and_q_edits_the_mesh_under_them() {
        let mut a = one_cube();
        a.command("/thick 10cm");
        a.draw(100, 32);
        assert!((crate::blade::measure(a.scene.objects[0].shown()) - 0.488).abs() < 1e-9);
        assert_eq!(a.scene.objects[0].mesh.faces.len(), 6, "its own mesh stays");
        // a face that is not there: the room is seen from outside, and in Q it can be taken and painted back
        a.command("/mat none");
        a.paint(false);
        a.draw(100, 32);
        let front = a.scene.objects[0].mesh.faces.iter().position(|f| f.mat.as_deref() == Some("∅")).expect("the front face is hidden");
        assert!(a.aim_hit().unwrap().2[2] < 0.0, "the cross sees the back wall through it");
        keys(&mut a, "q");
        a.draw(100, 32);
        a.pick_under();
        assert_eq!(a.edit.as_ref().unwrap().sel.faces, vec![front]);
        a.command("/mat wood");
        keys(&mut a, ",");
        assert_eq!(a.scene.objects[0].mesh.faces[front].mat.as_deref(), Some("wood"));
        keys(&mut a, "u");
        keys(&mut a, "U");
        a.command("/frame");
        a.draw(100, 32);
        assert_eq!(a.scene.objects[0].shown().faces.len(), 96, "12 square beams, mitred");
        a.command("/frame off");
        a.command("/thick off");
        a.command("/curve 1");
        a.draw(100, 32);
        assert!(a.scene.objects[0].shown().faces.len() == 384 && a.scene.objects[0].solid.is_some());
        // sharp round the front face
        keys(&mut a, "`");
        assert_eq!(a.scene.objects[0].mesh.edges.iter().filter(|e| e.crease).count(), 4);
        keys(&mut a, "í");
        assert!(a.scene.objects[0].mesh.edges.is_empty());
        // baked: plain faces that stay as they were seen
        let seen = crate::blade::measure(a.scene.objects[0].shown());
        a.command("/bake");
        a.draw(100, 32);
        assert!(a.scene.objects[0].solid.is_none());
        assert!((crate::blade::measure(&a.scene.objects[0].mesh) - seen).abs() < 1e-9);
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[0].mesh.faces.len(), 6);
        a.command("/curve wide");
        a.command("/thick wide");
        assert_eq!(a.scene.material("wood").unwrap().thick, 0.0);
    }

    #[test]
    fn rods_and_balls_in_q_and_points_merged() {
        let mut a = one_cube();
        a.command("/mat steel");
        a.command("/thick 5cm");
        keys(&mut a, "q");
        a.draw(100, 32);
        let ed = a.edit.as_mut().unwrap();
        (ed.mode, ed.sel.lines) = (Mode::Lines, vec![(0, 1)]);
        keys(&mut a, ",");
        let ed = a.edit.as_mut().unwrap();
        (ed.mode, ed.sel.lines, ed.sel.points) = (Mode::Points, vec![], vec![6]);
        keys(&mut a, ",");
        a.draw(100, 32);
        let o = &a.scene.objects[0];
        assert_eq!((o.mesh.edges.len(), o.mesh.points.len()), (1, 1));
        assert!((o.shown().bounds().max[1] - 0.55).abs() < 1e-9);
        keys(&mut a, ",");
        assert!(a.scene.objects[0].mesh.points.is_empty(), "again: off");
        // two points and F: a line of the material
        a.edit.as_mut().unwrap().sel.points = vec![0, 6];
        keys(&mut a, "f");
        assert_eq!(a.scene.objects[0].mesh.edges.len(), 2);
        // Shift+M: four corners into one, a pyramid
        a.edit.as_mut().unwrap().sel.points = vec![4, 5, 6, 7];
        keys(&mut a, "M");
        let m = &a.scene.objects[0].mesh;
        assert_eq!((m.positions.len(), m.faces.len()), (5, 5));
        assert!(crate::blade::closed(m));
        assert_eq!(m.edges.len(), 2);
    }

    #[test]
    fn words_where_you_look_and_new_names() {
        let mut a = one_cube();
        a.mouse = None;
        keys(&mut a, "nnHello\\nÁgi\n");
        let o = a.scene.objects.last().unwrap().clone();
        assert_eq!(a.scene.objects.len(), 2);
        assert!(o.name.starts_with("text"));
        let b = o.mesh.bounds();
        assert!(b.center[0].abs() < 0.05 && (b.min[2] - 0.5).abs() < 1e-6, "in the middle, on the front face: {b:?}");
        assert!(b.size()[1] > b.size()[2] * 3.0, "two lines, standing");
        // other words, the same middle
        a.target = Some(Tgt::Obj(1));
        a.edit = Some(EditState { obj: 1, mode: Mode::Faces, sel: Sel::default(), back: (a.cam, None) });
        a.command("/text HE");
        let c = a.scene.objects[1].mesh.bounds().center;
        assert!(c[0].abs() < 0.05 && c[1].abs() < 0.05, "{c:?}");
        a.edit = None;
        a.command("/rename sign");
        assert_eq!(a.scene.objects[1].name, "sign");
        a.command("/rename box");
        assert_eq!(a.scene.objects[1].name, "box-2");
        keys(&mut a, "u");
        assert_eq!(a.scene.objects[1].name, "sign");
        // a group is renamed as one
        let mut g = grouped();
        assert!(g.rename("table", "desk").is_ok());
        assert_eq!(g.group_members("desk"), vec![1, 2]);
    }

    #[test]
    fn edit_mode_hides_what_is_in_front_and_needs_no_selection() {
        let mut a = app("bridge");
        a.command("/new");
        a.draw(100, 32);
        keys(&mut a, "q");
        let o = a.edit.as_ref().unwrap().obj;
        // a wall half way between the eye and the edited cube, and one far behind it
        let c = a.scene.objects[o].mesh.bounds().center;
        let (eye, f) = (a.cam.eye, a.cam.f());
        let mid = mul(add(eye, c), 0.5);
        let far = add(c, mul(f, 5.0));
        a.scene.objects.push(Object::new("front", Mesh::cube([4.0, 4.0, 0.1], mid, "wood", "#888")));
        a.scene.objects.push(Object::new("behind", Mesh::cube([4.0, 4.0, 0.1], far, "wood", "#888")));
        a.draw(100, 32);
        let front = a.scene.objects.len() - 2;
        assert_eq!(a.fore_objects(), vec![front]);
        let look = a.look();
        assert!(look.hidden[front] && !look.hidden[front + 1] && !look.hidden[o]);
        // E with nothing selected: the face under the cross (the wall in front does not cover it)
        assert!(a.edit.as_ref().unwrap().sel.faces.is_empty());
        keys(&mut a, "e0.5\n");
        assert_eq!(a.scene.objects[o].mesh.faces.len(), 10);
        assert_eq!(a.edit.as_ref().unwrap().sel.faces.len(), 1);
        // G with nothing selected in the points mode: the nearest point
        keys(&mut a, "1");
        a.edit.as_mut().unwrap().sel.clear();
        keys(&mut a, "g");
        assert!(a.tool.is_some());
        assert_eq!(a.edit.as_ref().unwrap().sel.points.len(), 1);
        a.key(Key::Esc);
        // out of Q everything is drawn again
        a.key(Key::Esc);
        keys(&mut a, "q");
        assert!(a.edit.is_none() && a.fore_objects().is_empty());
    }

    #[test]
    fn keep_in_the_store_and_put_down() {
        let dir = std::env::temp_dir().join(format!("spi3derr-app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        library_fixture();
        let mut a = App::new(load_scene("bridge").unwrap(), Store::open(Some(dir.clone())));
        a.draw(100, 32);
        let deck = a.scene.objects.iter().position(|o| o.name == "deck").unwrap();
        let c = cell_of(&a, deck);
        click(&mut a, c, false);
        keys(&mut a, "k");
        let id = a.store.items.iter().find(|i| i.name == "deck").unwrap().id.clone();
        assert!(dir.join(format!("{id}.3draft")).exists());
        // 7, find "deck", Enter: the brush; M puts a copy standing on what is under the cross
        keys(&mut a, "7deck\n");
        assert_eq!(a.brush.as_deref(), Some(id.as_str()));
        assert!(!a.store_focus);
        let n = a.scene.objects.len();
        let ground = a.scene.objects.iter().position(|o| o.name.contains("bank") || o.name.contains("ground")).unwrap_or(0);
        let at = cell_of(&a, ground);
        a.mouse_ev(35, at.0, at.1, false);
        a.draw(100, 32);
        keys(&mut a, "m");
        assert_eq!(a.scene.objects.len(), n + 1);
        assert!(a.scene.objects[n].name.starts_with("deck"));
        // a new run sees it
        let s = Store::open(Some(dir.clone()));
        assert!(s.items.iter().any(|i| i.id == id && i.used >= 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hud_sticks_fly_and_its_keys_press() {
        let mut a = app("globe");
        a.command("/hud");
        assert!(a.hud.on);
        a.draw(120, 40);
        let l = a.hud_layout();
        let at = |cx: f64, cy: f64| (cx.floor() as usize, cy.floor() as usize);
        // the left stick pushed up: forward, let go: stops
        let s = l.sticks[0];
        let (x, y) = at(s.cx, s.cy - s.r / 2.0 * 0.9);
        a.mouse_ev(0, x, y, false);
        assert!(a.vel[2] > 0.0 && a.vel[0].abs() < 1e-9, "{:?}", a.vel);
        a.mouse_ev(0, x, y, true);
        assert_eq!(a.vel, [0.0, 0.0, 0.0]);
        // the right stick up: up
        let s = l.sticks[1];
        let (x, y) = at(s.cx, s.cy - s.r / 2.0 * 0.9);
        a.mouse_ev(0, x, y, false);
        assert!(a.vel[1] > 0.0);
        a.mouse_ev(0, x, y, true);
        // a round key: Q edits (the globe under the cross)
        let q = l.keys.iter().find(|k| k.label == "Q").unwrap().ring;
        let (x, y) = at(q.cx, q.cy);
        a.mouse_ev(0, x, y, false);
        a.mouse_ev(0, x, y, true);
        assert!(a.edit.is_some(), "Q from the HUD edits");
        assert!(a.hud_modes().iter().any(|(m, _)| m == "Q"));
        let g = a.draw(120, 40);
        let row: String = (0..g.w).map(|x| g.get(x, 1).ch).collect();
        assert!(row.contains(" Q ") && row.contains("[enter]") && row.contains("[zen]"), "{row}");
        // [enter] opens the Enter box
        let e = &l.top[1];
        a.mouse_ev(0, e.x + 2, e.y, false);
        a.mouse_ev(0, e.x + 2, e.y, true);
        assert!(matches!(a.line, Line::Prompt { .. }));
        a.key(Key::Esc);
        a.command("/hud off");
        assert!(!a.hud.on);
    }

    #[test]
    fn find_tab_and_commands() {
        let mut a = app("globe");
        keys(&mut a, "\nocean\n");
        assert!(matches!(a.target, Some(Tgt::Obj(i)) if a.scene.objects[i].name.to_lowercase().contains("ocean")));
        a.key(Key::Tab);
        assert!(a.target.is_some());
        a.key(Key::Esc);
        assert!(a.target.is_none());
        a.command("/l stars");
        assert!(a.scene.sky.is_some());
        a.draw(100, 32);
        a.find("sirius");
        assert!(matches!(a.target, Some(Tgt::Sky(_))));
        a.command("/help store");
        assert!(a.help_on && a.help.sections[a.help.at].0 == "store.md");
        // the history: Up brings back the last line
        a.help_on = false;
        a.key(Key::Enter);
        a.key(Key::Up);
        assert!(matches!(&a.line, Line::Prompt { text, .. } if text == "/help store" || !text.is_empty()));
    }

    #[test]
    fn save_and_load_a_file() {
        let mut a = app("bridge");
        let p = std::env::temp_dir().join(format!("spi3derr-save-{}.3draft", std::process::id()));
        a.command(&format!("/w {}", p.display()));
        let s = Scene::load(p.to_str().unwrap()).unwrap();
        assert_eq!(s.objects.len(), a.scene.objects.len());
        a.command(&format!("/l {}", p.display()));
        assert_eq!(a.scene.objects.len(), s.objects.len());
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn the_status_line_is_on_top_and_the_bottom_line_only_when_used() {
        let mut a = app("bridge");
        let g = a.draw(100, 30);
        let row = |g: &crate::term::Grid, y: usize| (0..g.w).map(|x| g.cells[y * g.w + x].ch).collect::<String>();
        assert!(row(&g, 0).contains("u/s"), "{}", row(&g, 0));
        assert!(!row(&g, 29).contains("Enter: find"), "{}", row(&g, 29));
        // Enter: the box at the bottom; a - first is a / (Hungarian keyboards)
        a.key(Key::Enter);
        a.key(Key::Char('-'));
        for c in "fog 2k".chars() {
            a.key(Key::Char(c));
        }
        let g = a.draw(100, 30);
        assert!(row(&g, 29).contains("/fog 2k"), "{}", row(&g, 29));
        a.key(Key::Enter);
        assert_eq!(a.scene.fog, 2000.0);
        a.submit("-fog off".into());
        assert_eq!(a.scene.fog, 0.0);
    }

    /// The bottom line while /area works: PATH=testdata/area/fake-curl:$PATH FAKE_CURL_SLOW=0.4 cargo test progress_of -- --ignored
    #[test]
    #[ignore]
    fn progress_of_a_slow_area_on_the_bottom_line() {
        let mut a = app("bridge");
        a.submit("/area 47.99 19.01 600m".into());
        let row = |g: &crate::term::Grid, y: usize| (0..g.w).map(|x| g.cells[y * g.w + x].ch).collect::<String>();
        let mut seen = vec![];
        for _ in 0..200 {
            a.poll();
            let g = a.draw(120, 20);
            let r = row(&g, 19).trim().to_string();
            if seen.last() != Some(&r) {
                println!("{r}");
                seen.push(r);
            }
            if a.jobs.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(seen.iter().any(|r| r.contains("/area 47.99 19.01 600m · OpenStreetMap")), "{seen:?}");
        assert!(seen.iter().any(|r| r.contains("Copernicus DEM")), "{seen:?}");
        assert!(seen.last().unwrap().contains("buildings"), "{seen:?}");
    }

    #[test]
    fn fog_and_background_commands_parse_like_spider_paint() {
        assert_eq!(parse_fog("2k"), Some(2000.0));
        assert_eq!(parse_fog("8.5k"), Some(8500.0));
        assert_eq!(parse_fog("800"), Some(800.0));
        assert_eq!(parse_fog("off"), Some(0.0));
        assert_eq!(parse_fog("far"), None);
        assert_eq!(parse_bg("#abc"), Some(Some([0xaa, 0xbb, 0xcc])));
        assert_eq!(parse_bg("night"), Some(Some([0x0b, 0x14, 0x30])));
        assert_eq!(parse_bg("theme"), Some(None));
        assert_eq!(parse_bg("#12345"), None);
        let mut a = app("bridge");
        a.command("/bg #ff0000");
        a.command("/fog 2k");
        assert_eq!((a.scene.background, a.scene.fog), (Some([255, 0, 0]), 2000.0));
        // the empty sky shows the background; with the light off it is black
        a.cam.pitch = 80.0 * DEG;
        a.draw(100, 32);
        assert_eq!(a.frame.as_ref().unwrap().img.rgb[0], [255, 0, 0]);
        a.scene.light = false;
        a.draw(100, 32);
        assert_eq!(a.frame.as_ref().unwrap().img.rgb[0], [0, 0, 0]);
        // and both are saved in the scene's view
        let back = Scene::from_json(&crate::json::parse(&crate::json::stringify(&a.scene.to_json(), false)).unwrap(), "x").unwrap();
        assert_eq!((back.background, back.fog), (Some([255, 0, 0]), 2000.0));
    }

    #[test]
    fn the_arrows_are_wasd_in_the_view() {
        let mut a = app("bridge");
        let mut b = app("bridge");
        a.key(Key::Up);
        a.key(Key::Left);
        b.key(Key::Char('W'));
        b.key(Key::Char('A'));
        assert_eq!(a.vel, b.vel);
        assert!(a.vel != [0.0; 3]);
    }

    #[test]
    fn drive_car_takes_the_arrows_and_esc_gets_out() {
        let mut a = app("bridge");
        a.command("/drive-car");
        assert!(a.car.is_some(), "{:?}", a.line);
        let (y0, e0) = (a.cam.yaw, a.cam.eye);
        for _ in 0..90 {
            a.key(Key::Up);
            a.tick(1.0 / 30.0);
        }
        let moved = len(sub(a.cam.eye, e0));
        assert!(moved > 3.0, "{moved}");
        assert!(a.car.as_ref().unwrap().kmh() > 20.0);
        assert_eq!(a.cam.yaw, y0);
        for _ in 0..20 {
            a.key(Key::Right);
            a.tick(1.0 / 30.0);
        }
        assert!(a.cam.yaw > y0);
        a.draw(100, 32);
        a.key(Key::Esc);
        assert!(a.car.is_none());
    }
}

/// '800', '2k', '8.5k', '3 km', 'off' / '0' → metres (0: no fog), as spider-paint's /fog.
pub fn parse_fog(t: &str) -> Option<f64> {
    let t = t.trim().to_lowercase();
    if matches!(t.as_str(), "off" | "none" | "0") {
        return Some(0.0);
    }
    let (num, k) = if let Some(n) = t.strip_suffix("km") { (n, 1000.0) } else if let Some(n) = t.strip_suffix('k') { (n, 1000.0) } else { (t.strip_suffix('m').unwrap_or(&t), 1.0) };
    let v: f64 = num.trim().parse().ok()?;
    (v.is_finite() && v >= 0.0).then(|| (v * k).round())
}

/// '#aabbcc', 'aabbcc', '#abc', or spider-paint's names; Some(None): the theme's own.
pub fn parse_bg(t: &str) -> Option<Option<[u8; 3]>> {
    let t = t.trim().to_lowercase();
    let hex = match t.as_str() {
        "theme" | "off" | "none" => return Some(None),
        "sky" => "bfe3fb".to_string(),
        "dusk" => "e8a27a".to_string(),
        "night" => "0b1430".to_string(),
        "paper" => "f3f1ea".to_string(),
        _ => {
            let h = t.trim_start_matches('#');
            match h.len() {
                6 => h.to_string(),
                3 => h.chars().flat_map(|c| [c, c]).collect(),
                _ => return None,
            }
        }
    };
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some(Some([b(0)?, b(2)?, b(4)?]))
}
