# spi3derr · Help

**spi3derr**: Spider-Paint in a terminal, written in Rust with nothing but the standard library: the 3Draft scene files of
[spider-paint](https://github.com/Pengeszikra/spider-paint) v26.11.26003, drawn in software, two pixels a character
cell. Fly through a scene, put things down, move, turn and size them, edit their points, lines and faces, keep models
in the store, and read this help (or any markdown file) in colour.

`?` opens this help anywhere, `Esc` brings the picture back, `Enter` opens the box for a name or a `/command`.

## Sections

- [Flying and looking](flying.md)
- [Building](building.md)
- [Turning things (outside Q)](rotate.md)
- [Edit mode (Q)](edit.md)
- [The store (7)](store.md)
- [Commands (Enter, then /)](commands.md)
- [MCP: an AI builds in spi3derr](mcp.md)
- [Markdown](markdown.md)
- [Legal](DISCLAIMER.md)

## In one table

| Key | What it does |
|---|---|
| W A S D R F | fly: one speed step a press (round the target when there is one) |
| Space | stop |
| T, Tab | target the object under the cross; the next one |
| click, B | select an object; add / take one |
| G R S | move, turn, size the selection |
| , . | turn the selection 15° (with Shift 90°) |
| M | put down the brush: a store model, or a prism |
| K, 7 | keep in the store; open the store |
| Q | edit mode |
| U, Shift+U | undo, redo |
| ? | this help |
