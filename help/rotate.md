# Turning things (outside Q)

In spider-paint the edit mode (Q) turned points, and only a box selection could be turned outside it. Here turning is a
tool of its own for whole objects, with the same feel as G and S.

## R: the turn tool

Select one or more objects (a click, Shift+click, B), then **R**. A ring shows the turn: its colour is the axis, the
bright arc is how far it has turned, the spokes where it started and where it is now.

| Key | Action |
|---|---|
| the pointer | Move it round the pivot: the objects turn the way the pointer goes round (anticlockwise as you see it, anticlockwise for them) |
| Shift + the pointer | Snaps to 15° |
| ← → | 15° a press (Shift: 1°) |
| ↑ ↓ | 90° a press |
| a number | Exact degrees: `R 45 Enter`, `R -90 Enter`, `R z 30 Enter` |
| X Y Z | Turn round a world axis (the start is Y, the vertical); the same key again: round the view's axis |
| V | Round the view's axis |
| C | The pivot: the **foot** of them all (the middle of the bottom of the box round them), their **centre**, **each its own foot** (every object turns where it stands), or **the point under the cross** when R was pressed |
| Enter, a click | Keep it (one undo step) |
| Esc, the right button | Take it back |

The angle, the axis and the pivot are written in the line under the picture while you turn.

## At once

- **,** and **.** turn the selection (or the object under the cross) 15° round the vertical axis, each object round its
  own foot; **<** and **>** turn 90°. Every press is one undo step.
- `/rot 90` turns by 90° round Y; `/rot -45 x centre` round X about the centre; `/rot 30 z own` each round its own foot.

## How it works

A 3Draft object is a mesh in world coordinates: it has no rotation of its own to keep. A turn is Rodrigues' rotation of
every point about the pivot, from the points as they were when the tool started, so a turn back to 0° gives exactly
what was there, and many small moves of the pointer do not add up errors.
