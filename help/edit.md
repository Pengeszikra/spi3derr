# Edit mode (Q)

Put the cross on an object and press **Q** (on a group Q goes into the group first, see [Building](building.md); there Q
on a part edits it). That object is the active one, the others are dimmed, and the camera
targets it (with the eye inside the object it stays where it is). Every other object that comes nearer to the eye than
the active object's nearest point is drawn only as thin lines, not as a solid, so nothing covers the active object, not
even a neighbour beside it. **Q** again leaves; the camera goes back. With
nothing under the cross and no target, **Q** makes a new 1 m cube of the current material and edits it.

**No selection needed.** G, S, R and E with nothing selected take what is under the cross: in points mode (1) the
nearest point, in lines mode (2) the nearest line, in faces mode (3) the face under the cross (E always takes a face). It
becomes the selection, so it stays selected after.

### 1 / 2 / 3

Select points / lines / faces. The points show in points mode, the lines in lines mode, the selected ones orange. Click selects, Shift+click adds or takes; a click on empty space clears

### A, A A

Select everything; two quick presses clear the selection

### G

Move the selection with the pointer; X Y Z lock an axis; type metres; click or Enter keeps it, Esc takes it back

### S

Size about the middle of the selection; X Y Z along one axis; type a factor

### R

Turn about the middle of the selection, round the view's axis (X Y Z: a world axis); type degrees

### E

Push the selected faces out: a wall joins them to where they were (only round the outline of faces that touch), and they move at once (type the distance). A flat region moves along its normal (X Y Z lock it); a curved one, such as a band round a barrel, moves every point along its own normal at an even thickness: pull the pointer away from the selection to push it out, toward it to push it in

### Ctrl+B

Bevel: the selected lines (2), the lines between the selected points (1), the outline of the selected faces (3) or the
line under the cross become a rounded strip, as Blender's Ctrl+B. Move the pointer away from where it started to widen it
(or type the width in metres, ← → widen by the pixel); ↑ ↓ or the wheel: the segments (1 is a flat chamfer). The width
stops where the cuts would cross. Concave corners, flat lines and points where convex and concave lines meet stay closed.
Enter or a click keeps it, Esc takes it back

### F

Fill: the selected points (1) or the points of the selected lines (2) become a new face, facing away from the object

### N

Turn the selected faces round (with none selected: every face of the object)

### Shift+X, Delete

Delete the selection: a point with the faces that use it, a line with the faces on it, a face alone

### ↑ ↓ ← → (or Shift+W A S D R F)

Fly: the arrows are W A S D here too, no Shift needed (the plain letters are edit keys); during a move, turn, size or
bevel they nudge it instead

### Esc

Clear the selection; with nothing selected: leave

### U

Undo

Changing between 1, 2 and 3 keeps the selection as points where it can (faces and lines become their points).
