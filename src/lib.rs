// spi3derr as a library: the scene, the renderer, the workshop (App: keys, commands, the MCP) and the terminal's grid, for
// the programs built on it, and the desktop window with GPU rendering (desk, a Cargo feature). The program is main.rs.
pub mod app;
pub mod area;
pub mod args;
pub mod bevel;
pub mod blade;
pub mod car;
#[cfg(feature = "desk")]
pub mod desk;
pub mod demo;
pub mod edit;
#[allow(dead_code)]
pub mod extras;
pub mod galaxy;
pub mod gizmo;
pub mod grouping;
pub mod groups;
pub mod help;
pub mod hud;
pub mod vv;
pub mod vv_mode;
pub mod import;
pub mod inflate;
#[allow(dead_code)]
pub mod kernel;
pub mod library;
#[allow(dead_code)]
pub mod json;
pub mod mat_panel;
pub mod math;
pub mod mcp;
#[allow(dead_code)]
pub mod md;
pub mod mdprint;
#[allow(dead_code)]
pub mod mesh;
pub mod pack;
pub mod proc;
pub mod progress;
#[allow(dead_code)]
pub mod render;
pub mod scene;
pub mod skills;
pub mod ship;
pub mod spline;
pub mod store;
pub mod story;
pub mod term;
pub mod text;
pub mod thick;
pub mod view;
pub mod walk;
pub mod words;
