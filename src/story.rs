// Stories: Spider Paint's Spider Build files (format "spider-build-tutorial", version 2; src/spider-build in spider-paint).
// A story is a recorded build and, in the animated ones, a short film: independent tracks on one clock (milliseconds).
//
//   construction: steps at a time, each putting an object (a mesh of `assets.meshes`) or removing one
//   animation:    channels of 3 × 4 affine matrices sampled at `timesMs` (blended between two samples), objects bound to a
//                 channel (rigid) or to several with weights (a skin); an optional emission per channel (pulsing lamps)
//   camera:       keyframes of { eye, yaw, pitch, roll, fov } with a cut, linear or smoothstep transition
//   narration:    captions with a start and an end; chapters with a title, a start and an end
//
// The functions here are spider-build-v2.mjs's constructionAt / animationAt / sceneAt / cameraAt / narrationAt.
use crate::json::Json;
use crate::math::*;
use crate::mesh::Mesh;
use crate::scene::{Material, Object, Scene, Sky};
use std::collections::HashMap;

pub const FORMAT: &str = "spider-build-tutorial";

#[derive(Clone, Debug)]
pub struct Pose {
    pub eye: V3,
    /// degrees, as in the file (spider's lookFrom: pitch > 0 looks down)
    pub yaw: f64,
    pub pitch: f64,
    pub fov: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Key {
    pub t: f64,
    pub transition: u8, // 0 cut, 1 linear, 2 smoothstep
    pub pose: Pose,
}

#[derive(Clone, Debug)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub channel: String,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Chapter {
    pub title: String,
    pub start: f64,
    #[allow(dead_code)]
    pub end: f64,
}

#[derive(Clone, Debug)]
enum Change {
    Put { name: String, mesh: usize },
    Remove(String),
}

#[derive(Clone, Debug)]
enum Bind {
    Rigid(usize),
    Skin(Vec<Vec<(usize, f64)>>),
}

#[derive(Clone, Debug)]
struct Channel {
    m: Vec<[f64; 12]>,
    emission: Option<Vec<f64>>,
}

#[derive(Clone, Debug)]
pub struct Story {
    pub title: String,
    pub duration: f64,
    pub palette: Vec<Material>,
    pub sky: Option<Sky>,
    pub light: bool,
    pub glow: bool,
    pub chapters: Vec<Chapter>,
    pub cues: Vec<Cue>,
    meshes: Vec<Mesh>,
    base: Vec<(String, usize)>,
    steps: Vec<(f64, Vec<Change>)>,
    times: Vec<f64>,
    channels: Vec<Channel>,
    binds: HashMap<String, Bind>,
    initial: Pose,
    keys: Vec<Key>,
}

fn pose_of(j: &Json) -> Pose {
    Pose { eye: j.get("eye").vec3().unwrap_or([0.0, 2.0, 8.0]), yaw: j.get("yaw").f(0.0), pitch: j.get("pitch").f(0.0), fov: j.get("fov").num() }
}

pub fn is_story(j: &Json) -> bool {
    j.get("format").str() == Some(FORMAT)
}

impl Story {
    pub fn from_json(d: &Json) -> Result<Story, String> {
        if !is_story(d) {
            return Err("not a story (format spider-build-tutorial)".into());
        }
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut meshes = vec![];
        for (k, m) in d.get("assets").get("meshes").obj() {
            ids.insert(k.clone(), meshes.len());
            meshes.push(Mesh::from_json(m).ok_or_else(|| format!("mesh {k}: not a mesh"))?);
        }
        let mesh_of = |r: Option<&str>| r.and_then(|r| ids.get(r).copied());
        let sc = d.get("scene");
        let mut palette = crate::scene::builtin_materials();
        for m in sc.get("palette").arr().iter().filter_map(Material::from_json) {
            if let Some(e) = palette.iter_mut().find(|e| e.name == m.name) {
                *e = m;
            } else {
                palette.push(m);
            }
        }
        let base = sc.get("objects").arr().iter().filter_map(|o| Some((o.get("name").str()?.to_string(), mesh_of(o.get("meshRef").str())?))).collect();
        let env = sc.get("environment");
        let sky = if env.is_null() || env.get("objects").arr().is_empty() && env.get("cloud").is_null() { None } else { Some(crate::scene::load_sky(env, &palette)) };
        let view = if env.is_null() { d.get("view") } else { env.get("view") };
        let tracks = d.get("tracks");
        let mut steps = vec![];
        for s in tracks.get("construction").get("steps").arr() {
            let ch = s
                .get("changes")
                .arr()
                .iter()
                .filter_map(|c| match c.get("type").str() {
                    Some("put") => Some(Change::Put { name: c.get("object").get("name").str()?.into(), mesh: mesh_of(c.get("object").get("meshRef").str())? }),
                    Some("remove") => Some(Change::Remove(c.get("name").str()?.into())),
                    _ => None,
                })
                .collect();
            steps.push((s.get("timeMs").f(0.0), ch));
        }
        let a = tracks.get("animation");
        let times: Vec<f64> = a.get("timesMs").arr().iter().map(|t| t.f(0.0)).collect();
        let mut chan_ids: HashMap<String, usize> = HashMap::new();
        let mut channels = vec![];
        for c in a.get("channels").arr() {
            chan_ids.insert(c.get("id").str().unwrap_or("").into(), channels.len());
            let m = c
                .get("matrices")
                .arr()
                .iter()
                .map(|m| {
                    let v = m.arr();
                    let mut o = [0.0; 12];
                    for (i, x) in o.iter_mut().enumerate() {
                        *x = v.get(i).map(|n| n.f(0.0)).unwrap_or(0.0);
                    }
                    o
                })
                .collect::<Vec<_>>();
            if m.len() != times.len() {
                return Err(format!("animation channel {}: {} matrices for {} times", c.get("id").str().unwrap_or("?"), m.len(), times.len()));
            }
            let emission = if c.get("emission").is_null() { None } else { Some(c.get("emission").arr().iter().map(|e| e.f(1.0)).collect()) };
            channels.push(Channel { m, emission });
        }
        let mut binds = HashMap::new();
        for b in a.get("bindings").arr() {
            let Some(name) = b.get("object").str() else { continue };
            let bind = if let Some(c) = b.get("channel").str() {
                match chan_ids.get(c) {
                    Some(&i) => Bind::Rigid(i),
                    None => continue,
                }
            } else {
                Bind::Skin(b.get("weights").arr().iter().map(|w| w.arr().iter().filter_map(|p| Some((*chan_ids.get(p.arr().first()?.str()?)?, p.arr().get(1)?.f(0.0)))).collect()).collect())
            };
            binds.insert(name.to_string(), bind);
        }
        let cam = tracks.get("camera");
        let keys = cam
            .get("keyframes")
            .arr()
            .iter()
            .map(|k| Key {
                t: k.get("timeMs").f(0.0),
                transition: match k.get("transition").str() {
                    Some("linear") => 1,
                    Some("smoothstep") => 2,
                    _ => 0,
                },
                pose: pose_of(k.get("pose")),
            })
            .collect();
        let cues = tracks.get("narration").get("cues").arr().iter().map(|c| Cue { start: c.get("startMs").f(0.0), end: c.get("endMs").f(0.0), channel: c.get("channel").str().unwrap_or("").into(), text: c.get("text").str().unwrap_or("").into() }).collect();
        let chapters = d.get("chapters").arr().iter().map(|c| Chapter { title: c.get("title").str().unwrap_or("").into(), start: c.get("startMs").f(0.0), end: c.get("endMs").f(0.0) }).collect();
        let md = d.get("metadata");
        Ok(Story {
            title: md.get("title").str().or_else(|| md.get("shortTitle").str()).unwrap_or("story").into(),
            duration: d.get("timeline").get("durationMs").f(0.0),
            palette,
            sky,
            light: view.get("light").bool().unwrap_or(true),
            glow: view.get("glow").bool().unwrap_or(false),
            chapters,
            cues,
            meshes,
            base,
            steps,
            times,
            channels,
            binds,
            initial: pose_of(cam.get("initialPose")),
            keys,
        })
    }

    /// The animation moves objects (every moment is a new pose).
    pub fn animated(&self) -> bool {
        !self.times.is_empty() && !self.binds.is_empty()
    }

    /// How many construction steps have happened by `t` (equal times: the file's order).
    pub fn step_index(&self, t: f64) -> usize {
        self.steps.partition_point(|s| s.0 <= t)
    }

    /// The objects standing at `t`, moved by the animation.
    pub fn objects_at(&self, t: f64) -> Vec<Object> {
        let mut order: Vec<String> = vec![];
        let mut map: HashMap<String, usize> = HashMap::new();
        for (n, m) in &self.base {
            if !map.contains_key(n) {
                order.push(n.clone());
            }
            map.insert(n.clone(), *m);
        }
        for (_, ch) in &self.steps[..self.step_index(t)] {
            for c in ch {
                match c {
                    Change::Put { name, mesh } => {
                        if !map.contains_key(name) {
                            order.push(name.clone());
                        }
                        map.insert(name.clone(), *mesh);
                    }
                    Change::Remove(n) => {
                        map.remove(n);
                    }
                }
            }
        }
        let (bones, emission) = self.bones_at(t);
        order
            .into_iter()
            .filter_map(|n| {
                let m = *map.get(&n)?;
                let mut mesh = self.meshes[m].clone();
                let mut k = 1.0;
                match self.binds.get(&n) {
                    Some(Bind::Rigid(c)) => {
                        let b = &bones[*c];
                        for p in &mut mesh.positions {
                            *p = apply(b, *p);
                        }
                        k = emission[*c];
                    }
                    Some(Bind::Skin(w)) if w.len() == mesh.positions.len() => {
                        for (p, ws) in mesh.positions.iter_mut().zip(w) {
                            let mut q = [0.0; 3];
                            for &(c, wt) in ws {
                                q = add(q, mul(apply(&bones[c], *p), wt));
                            }
                            *p = q;
                        }
                    }
                    _ => {}
                }
                let mut o = Object::new(&n, mesh);
                o.emit_k = k;
                Some(o)
            })
            .collect()
    }

    /// Every channel's matrix (and emission) at `t`, blended between the two samples round it.
    fn bones_at(&self, t: f64) -> (Vec<[f64; 12]>, Vec<f64>) {
        if self.times.is_empty() {
            return (vec![], vec![]);
        }
        let lo = self.times.partition_point(|x| *x <= t);
        let i = lo.saturating_sub(1);
        let j = (i + 1).min(self.times.len() - 1);
        let k = if i == j { 0.0 } else { ((t - self.times[i]) / (self.times[j] - self.times[i])).clamp(0.0, 1.0) };
        let bones = self.channels.iter().map(|c| std::array::from_fn(|n| c.m[i][n] + (c.m[j][n] - c.m[i][n]) * k)).collect();
        let emission = self.channels.iter().map(|c| c.emission.as_ref().map(|e| e[i] + (e[j] - e[i]) * k).unwrap_or(1.0)).collect();
        (bones, emission)
    }

    /// The recorded camera at `t`.
    pub fn camera_at(&self, t: f64) -> Pose {
        let mut prev = (0.0, &self.initial);
        for k in &self.keys {
            if k.t <= t {
                prev = (k.t, &k.pose);
                continue;
            }
            if k.transition == 0 || t <= prev.0 {
                return prev.1.clone();
            }
            let mut s = ((t - prev.0) / (k.t - prev.0)).clamp(0.0, 1.0);
            if k.transition == 2 {
                s = s * s * (3.0 - 2.0 * s);
            }
            let (a, b) = (prev.1, &k.pose);
            let dyaw = ((b.yaw - a.yaw + 180.0) % 360.0 + 360.0) % 360.0 - 180.0;
            let fov = match (a.fov, b.fov) {
                (Some(x), Some(y)) => Some(x + (y - x) * s),
                (x, y) => x.or(y),
            };
            return Pose { eye: std::array::from_fn(|i| a.eye[i] + (b.eye[i] - a.eye[i]) * s), yaw: a.yaw + dyaw * s, pitch: a.pitch + (b.pitch - a.pitch) * s, fov };
        }
        prev.1.clone()
    }

    pub fn cues_at(&self, t: f64) -> Vec<&Cue> {
        self.cues.iter().filter(|c| c.start <= t && t < c.end).collect()
    }

    pub fn chapter_at(&self, t: f64) -> Option<usize> {
        self.chapters.iter().rposition(|c| c.start <= t)
    }

    /// The scene at `t` (with the environment's sky, the palette and the light of the story).
    pub fn scene_at(&self, t: f64) -> Scene {
        let mut s = Scene::empty(&self.title);
        s.palette = self.palette.clone();
        s.objects = self.objects_at(t);
        s.sky = self.sky.clone();
        s.light = self.light;
        s.glow = self.glow;
        s
    }
}

fn apply(m: &[f64; 12], p: V3) -> V3 {
    [m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3], m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7], m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11]]
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXAMPLE: &str = include_str!("../testdata/library/story-example.3draft");

    #[test]
    fn construction_camera_and_narration_on_one_clock() {
        let s = Story::from_json(&crate::json::parse(EXAMPLE).unwrap()).unwrap();
        assert_eq!(s.duration, 9000.0);
        assert!(s.objects_at(500.0).is_empty());
        let a = s.objects_at(1500.0);
        assert_eq!(a.len(), 1);
        let x0 = a[0].mesh.bounds().center[0];
        let x1 = s.objects_at(4500.0)[0].mesh.bounds().center[0];
        assert!((x1 - x0 - 2.0).abs() < 1e-9, "moved two metres: {x0} -> {x1}");
        assert!(s.objects_at(7500.0).is_empty());
        // the camera: held, then smoothstep half way at 2 s, then a cut at 6 s
        let c = s.camera_at(2000.0);
        assert!(c.eye[0].abs() < 1e-9 && (c.yaw).abs() < 1e-9);
        assert_eq!(s.camera_at(6500.0).eye, [4.0, 6.0, -6.0]);
        assert_eq!(s.cues_at(4100.0).len(), 2);
        assert_eq!(s.chapter_at(100.0), Some(0));
    }

    #[test]
    fn animation_channels_move_bound_objects_and_pulse_emission() {
        let text = r##"{"format":"spider-build-tutorial","version":2,"metadata":{"title":"spin"},"timeline":{"durationMs":1000},
          "assets":{"meshes":{"m":{"positions":[[1,0,0],[1,1,0],[1,0,1]],"faces":[{"v":[0,1,2],"color":"#ffffff"}]}}},
          "scene":{"palette":[],"objects":[{"name":"a","meshRef":"m"}]},
          "tracks":{"construction":{"steps":[]},"camera":{"initialPose":{"eye":[0,0,5],"yaw":0,"pitch":0},"keyframes":[]},"narration":{"cues":[]},
            "animation":{"timesMs":[0,1000],"channels":[{"id":"c","matrices":[[1,0,0,0,0,1,0,0,0,0,1,0],[1,0,0,10,0,1,0,0,0,0,1,0]],"emission":[0,2]}],
              "bindings":[{"object":"a","channel":"c"}]}}}"##;
        let s = Story::from_json(&crate::json::parse(text).unwrap()).unwrap();
        let o = &s.objects_at(500.0)[0];
        assert!((o.mesh.positions[0][0] - 6.0).abs() < 1e-9);
        assert!((o.emit_k - 1.0).abs() < 1e-9);
    }
}
