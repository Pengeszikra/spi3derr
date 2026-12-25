# The HUD and the material panel

The window (`spi3derr --desk`) starts with the **HUD**, the terminal without it (`/hud`, `/hud off`). It lies over the view, only
its rims and labels show, in an ink that reads on the background.

- **Bottom left and right**: two sticks, W A S D and R F + turning; the further they are pushed, the faster.
- **Between them** one line of keys: **Esc Tab | Q V T M G | 0 Spc | U**. **…** shows the rarer ones (blade, c+D, sh+X, 7), **▾** folds the keys and the sticks away. While the gizmo is on **alt** makes the next drag of an arrow move a copy; while the blade is out **.** cuts.
- **Top right**: **Zz** (zen: only the picture; the sleeping spider in the corner, Z or Esc brings the rest back) and **↵ Enter** (the box for names and commands).
- **Top left**: the modes that are on, as letters on colours: Q edit, 1 2 3 points, lines, faces, 0 orbit, T target, P paint, I pipette, G gizmo, M a copy, ; frozen, stand, demo …
- **Right**: the materials used most, **…** (the panel), **◉** (the pipette), **›** folds them away.
- **The last row** says quietly what goes on: the last note, the speed, the target, the object under the cross; the scene's objects and faces.

## P mode

A press on a material makes it the current one and turns **P mode** on: a click paints the face under the cross, a second one soon
after the whole model; a drag still turns the view. In Q what is picked takes the material at once. The same material again, or
**Esc**, ends it. The **pipette**: the next click takes the material of that face, and P mode goes on with it.

## The material panel

**P**, the HUD's **…** or **,** (on the material under the cross) opens it, the whole height on the right. On top the pipette, the
material's name, **+** (a copy as a new material) and **✕**; then every material; then the current one's values, to drag or press:

- **metal rough alpha emit soft**: its surface; **hue sat light**: its colour
- **wall frame organic curve**: what it makes of a mesh (see [Building](building.md)); the small square is the switch
- **shader**: ‹ › step through rust, marble, wood, granite, patina, worn, cloud, foliage; then **seed**, **scale** (metres), **amount** and for rust and worn **edge**, the width of the band along the edges

With the keys: ↑ ↓ the material, Tab the row, ← → its value (Shift: more), Enter paints, Esc closes. One drag is one undo step.
