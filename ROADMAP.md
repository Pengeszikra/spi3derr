# Roadmap

The full roadmap for the next `.3draft` format and the motion features lives in Spider-Paint: **[ROADMAP.md](https://github.com/Pengeszikra/Spider-Paint/blob/master/ROADMAP.md)**.

## spi3derr's part

spi3derr is the independent Rust implementation (terminal now, desktop window with `--desk`). It follows the spec (`FORMAT.md` in 3Draft) and must give the same results as 3Draft on the conformance fixtures in 3draft-models (`spec/fixtures/`). It stays dependency-free.

- **Phase 1:** a line-by-line JSON Lines reader for v2 records; the compact mesh; v1 reading kept.
- **Phase 2:** `ref` records, unit conversion, nested frames, camera-relative rendering.
- **Phase 3:** curves, easings, joints and splines; splines drawn as lines in the terminal.
- **Phase 4:** deterministic playback of shot lists, identical films to 3Draft.
- **Phase 5:** seeded, fixed-step particles (fewer particles allowed, same behaviour).
