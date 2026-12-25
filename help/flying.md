# Flying and looking

### W A S D R F

Fly forward, left, back, right, up, down; every press is one speed level, and as in Spider Paint each level is faster than the last: 1, 2.7, 5.6, 9.9 … × the step (one twentieth of the scene) a second, the same sideways as forward. A **map scene** (the file says `unit: "m"`, or its metadata `units: metres`: every `/area`) reads its speed in **km/h** and the target's distance in **m / km**

### Space

Speed zero

### Arrow keys

The same as W A S D (in the edit mode too); a drag with the mouse turns the view

### PgUp / PgDn, the wheel

Move towards / away from what is under the cross

### Home

The whole scene again (a double click on empty space too)

### T

Target the object under the cross; the camera keeps looking at it. The right button does the same

### Tab / Shift+Tab

Next / previous target: first the objects in view, the one nearest the middle first, then the rest

### Esc

Let go of the target

### Enter

The box: type part of a name and Enter targets it (case and accents do not matter); a text starting with **/** is a command

### /

Show only the object under the cross (again: everything)

### O

The object under the cross (or the selection) is see-through: the pointer goes through it, so you can work inside it. Shift+O brings every object back

### Z

Zen: only the picture (it closes the material panel); Z or Esc brings the rest back, with the HUD a click on the sleeping spider too

### 0

**Orbit mode**: round the middle of what is in front of the camera, as round a target; 0 again or Esc ends it

### ;

**Freeze**: everything stands still (stories, flying); again: it goes on

### ; ;

**The stand** (`/stand`): the eye stays where it is, only looking round: A D ← → turn, W S ↑ ↓ and the wheel zoom; Esc or ; ; away from it

### . .

Walk on the surface below (`/walk`)

### L

The light on / off, as in spider-paint: off, only what glows shows (emitting materials, and with glow the light they throw)

### C

Glow on / off: emitting faces light what is near them (up to 16 lights, nearby lamps merged); a scene file's `view` sets both at the start

### E, Shift+L

The dark edge lines on / off

With a **target**, W A S D R F move the camera **round** and towards the target instead: A / D and R / F swing round
it at 10° a second a level (1, 2.7, 5.6 … as Spider Paint: as fast near as far; the line under the picture shows the angular speed, ω), W / S come closer or go away by 9 % of the distance a second a level.

## The picture

The picture is drawn in software: a depth buffer, a key light from the upper left of the eye, see-through materials
blended over (`/outline` adds a dark line at the silhouette and at folds; off, as in spider-paint). It is drawn twice as fine and averaged down (while the camera moves, once a pixel: about 60 frames a second), then shown with
the `▀` character: its colour is the upper pixel, the cell's colour the lower one.

The **cross** is the pointer (the mouse); before the mouse moves, it is the middle of the picture. As in spider-paint it
lies **on the surface** under it, a ring and a cross turned to the face. A see-through surface (the sea of the globe, a
pane of glass) is felt too: only an object made see-through with **O** lets the pointer through. Over nothing it is a small `+`.

## A sky

`stars` and `deepsky` are star maps: thousands of objects light years apart, drawn as points, each as bright as it looks
from where you are (in the desktop window, `spi3derr --desk`, as Spider Paint draws them: galaxies, black holes, planets, glows).

**A star map starts as a starship**, as in Spider Paint (`/vehicle starship · car · none` switches; 1 unit = 1 light year):

### W / S

A speed level forward / back: each level faster than the last (1, 2.7, 5.6, 9.9, 16 … × 0.25 ly/s), and the whole speed scales with the distance to the nearest surface, so the same keys cross a planet's sky, the Solar System and the gap between galaxies

### A D, R F

Levels sideways, up and down

### T, Tab, a click, the box

A target: the ship turns towards it and keeps its speed; a braking program slows it as it closes in and stops it at the target's surface (a galaxy only when you come faster than 100 000 ly/s, once, so you can fly into it); flown past, the target is let go

### Esc

Let go of the target, keep the speed

### Space

Stop

### a drag

Turn the ship (the turn towards the target stops)

### the arrows

The same as W A S D: ↑ W, ↓ S, ← A, → D (in the edit mode too, where they fly as Shift+W A S D does); in the lists, the Enter box, the help and a tool (move, turn, size) they stay arrows

The status line reads as Spider Paint's: 🚀 the speed the levels ask for, the levels (forward·side·up), v the real speed
(the braking included), ω how fast the view turns, and the target with its distance, in ly, AU or km.
