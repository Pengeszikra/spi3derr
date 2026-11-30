# Edit mode (Q)

Put the cross on an object and press **Q**. That object is the active one, the others are dimmed, and the camera
targets it (with the eye inside the object it stays where it is). **Q** again leaves; the camera goes back. With
nothing under the cross and no target, **Q** makes a new 1 m cube of the current material and edits it.

| Key | Action |
|---|---|
| 1 / 2 / 3 | Select points / lines / faces. The points show in points mode, the lines in lines mode, the selected ones orange. Click selects, Shift+click adds or takes; a click on empty space clears |
| A, A A | Select everything; two quick presses clear the selection |
| G | Move the selection with the pointer; X Y Z lock an axis; type metres; click or Enter keeps it, Esc takes it back |
| S | Size about the middle of the selection; X Y Z along one axis; type a factor |
| R | Turn about the middle of the selection, round the view's axis (X Y Z: a world axis); type degrees |
| E | Push the selected faces out: a wall joins them to where they were, and they move along their normal at once (type the distance) |
| F | Fill: the selected points (1) or the points of the selected lines (2) become a new face, facing away from the object |
| N | Turn the selected faces round (with none selected: every face of the object) |
| Shift+X, Delete | Delete the selection: a point with the faces that use it, a line with the faces on it, a face alone |
| Shift+W A S D R F | Fly (the plain letters are edit keys) |
| Esc | Clear the selection; with nothing selected: leave |
| U | Undo |

Changing between 1, 2 and 3 keeps the selection as points where it can (faces and lines become their points).
