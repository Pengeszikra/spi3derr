# spi3derr · Help

**spi3derr**: Spider-Paint in a terminal, written in Rust with nothing but the standard library: the 3Draft scene files of
[spider-paint](https://github.com/Pengeszikra/spider-paint) v26.11.26003, drawn in software, two pixels a character
cell. Fly through a scene, put things down, move, turn and size them, edit their points, lines and faces, keep models
in the store, and read this help (or any markdown file) in colour.

`?` opens this help anywhere, `Esc` brings the picture back, `Enter` opens the box for a name or a `/command`.

## Sections

- [Flying and looking](flying.md)
- [The HUD and the material panel](hud.md)
- [Building](building.md)
- [Demo: spots, tours](demo.md)
- [Turning things (outside Q)](rotate.md)
- [Edit mode (Q)](edit.md)
- [The store (7)](store.md)
- [Commands (Enter, then /)](commands.md)
- [MCP: an AI builds in spi3derr](mcp.md)
- [Markdown](markdown.md)
- [Legal](DISCLAIMER.md)

## The main keys

### W A S D R F

Fly: one speed step a press (round the target when there is one)

### Space

Stop

### T, Tab

Target the object under the cross; the next one

### click, B

Select an object; add / take one

### G

The gizmo on the model under the cross (the selection); again: off

### G G, R, S

Move, turn, size the selection

### N N

Text: words where you look

### < >

Turn the selection 15°

### M

Put down the brush: a store model, or a prism; Shift+M takes the model under the cross as the brush

### Shift+K, 7

Keep in the store; open the store

### K

The ruler

### P, `,`

The material panel; the same on the material under the cross

### 0

Orbit round what is in front

### ;, ; ;

Freeze; the stand (only looking round)

### Q

Edit mode (on a group: into the group)

### Ctrl+G

Group what is selected: one object from then on

### \\ (ű)

The other gizmo: the free one ↔ the standing one

### U, Shift+U

Undo, redo

### ?

This help
