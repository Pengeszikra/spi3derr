# Building

### M

Put the **brush** down at the cross: standing on the face under it (its up turned to the face), or in front of the camera over empty space. The brush is the model chosen in the store (Enter there), else a prism (a cube of the current material)

### click

Select the object under the pointer (a **group**: all of it, as one); Shift+click adds or takes it; a click on empty space clears. What is selected has ONE thin purple box of ticks round all of it

### B

Add / take the object under the cross (its whole group) to the selection

### Ctrl+G

**Group**: what is selected becomes one group (`/group name` names it). From then on it is handled exactly as one object:
a click, B, Tab, G R S, `, .`, the gizmo, Ctrl+D, Shift+X, K, `/lock` and the AI (MCP) all take the whole group. Groups
nest: a group among the selected goes into the new one whole. **Q** on a group goes into it: there its parts (and the
groups in it) are handled one by one, a yellow frame of ticks shows the group you are in, and what is put down lands in
it; **Esc** (`/leave`) comes back out, a level at a time. `/ungroup` takes the group under the cross apart by one level,
`/groups` lists the tree. In the file a member's `group` is the path, outermost first (`room/table`)

### G

**Move** the selection (or the object under the cross): it follows the pointer; **X Y Z** lock an axis; type metres; the arrows nudge it; a click or Enter keeps it, Esc takes it back

### R

**Turn** the selection (see [Turning things](rotate.md))

### S

**Size** the selection from its foot: move the pointer away or closer, X Y Z along one axis, type a factor, ← → steps of 10 %

### , .

Turn the selection (or the object under the cross) 15° round the vertical axis, each round its own foot; with Shift (< >) 90°

### G G

The gg gizmo (two quick G) on the model under the cross; again: off. It sits on the model's foot, where it stands on the
surface below it (its up the surface's up there). The **ring** round the foot: drag along it to turn the model round the
up (15° steps). The four **arrows**: drag to move along that line, the foot following the surface under it (up and down
a slope, onto a step). The **dot** in the middle: drag to slide the model over the surface under the pointer (the up
follows it). A dashed line runs up to a small circle, whose four arrows lean the model round its foot (a click: 5°);
past them, along the model's up, **▼ ▲** size it (a click: 10 %; a drag away from where the model stands grows it, towards
it shrinks it, and a drag stays what it began as, however far it goes). A group is one model: the gizmo takes all of it. A handle does not have to be hit exactly: the nearest one
within reach is taken; a press further off turns the view as always. **Alt + dragging an arrow or the dot** drags a copy
(the original stays); **Ctrl+D** puts a copy beside it on the surface and the gizmo goes onto the copy. Every drag is one
undo step; Esc or Enter takes the gizmo off. One line of help stays at the top in the middle while a gizmo is on (not
in zen, not on a narrow picture); the gizmo itself shows in zen too

### \\ (ű)

The **free gizmo**: `\` (ű on a Hungarian keyboard) switches between the standing gizmo and the free one, with a gizmo on
or off (G G puts on the one chosen last; `/gg free`, `/gg stand`). The free one does not stick to a surface: it sits in
the model's middle with **six arrows** along the model's own axes (x red, y green, z blue). **Move** (**g**): an arrow
moves the model along its line, the dot in the plane of the picture. **Turn + size** (**'**, á on a Hungarian keyboard):
the rings turn it round an axis (15° steps), an arrow's bar sizes it along that line, the dot sizes it evenly. Under the
help line are its keys for the pointer: **[local]** / **[global]** (the model's own axes or the world's: with the
world's a bar sizes along X, Y or Z), **[move]** / **[turn+size]**, **[+]** (a copy beside it, as Ctrl+D), **[X] [Y]
[Z]** (the dot keeps to that axis; **x** and **y** on the keyboard too). Alt + a move drags a copy. W A S D, the arrow
keys, R and F stay the flight's

### Y Y

The blade (two quick Y): a katana lies on the surface the cross points at, across the view. **,** turns it 15° round
the surface's up, **<** **>** 90°; **.** sends it down: the object under it is cut along the plane of its flat, through
its foot. A closed solid is cut into closed halves (the cut face gets the current material), an open surface is only cut
through. The smaller side goes, the bigger stays; U takes it back. Esc or Y Y again: the blade away

### Ctrl+D

Duplicate: a copy that is moved at once (Esc takes the copy back)

### Shift+X, Delete

Delete the selection, or the object under the cross

### K

Keep the selection (or the object under the cross) in the [store](store.md)

### P

The material palette (a panel on the right)

### I

Pick the material under the cross

### Ctrl+click

Paint the face under the pointer with the current material; Ctrl+Shift+click paints the whole object

### U, Backspace

Undo (64 steps)

### Shift+U, Ctrl+Y

Redo

### Ctrl+S

Save the scene (`/w`)

With a selection, **R** and **S** are the turn and size tools; without one they fly (up, back), as in spider-paint.
Shift+R and Shift+S always fly.

## The palette

**P** opens it: ↑ ↓ choose a material (the one M, Q's new cube and Ctrl+click use), Tab chooses one of its values
(metal, rough, alpha, emit, soft) and ← → change it (Shift: five steps). Enter paints the face under the cross. Glass
and other materials with alpha below 1 are drawn see-through, emit makes a face glow. `/mat name #rrggbb` makes a new
material or recolours one.
