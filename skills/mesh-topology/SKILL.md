---
name: mesh-topology
description: Build and repair clean editable polygon meshes, edge flow and quad surfaces.
---
# Mesh Topology

## Workflow
1. Identify closed solids versus intentionally open sheets; record boundaries and intended thickness.
2. Start from the smallest useful profile or cage. Extrude, bridge or revolve sections; add loops at bends, junctions and meaningful profile changes.
3. Prefer quads and coherent edge strips. Use triangles only where they solve a genuine topology problem or the renderer requires them. Avoid zero-area faces, folded quads, duplicate vertices and unintended disconnected islands.
4. Orient faces consistently. Weld only coincident vertices that should share a boundary; keep intentional seams and separate moving parts.
5. Keep material boundaries aligned to face regions. Do not subdivide a whole object merely to add one colored detail.
6. Inspect wireframe, silhouette and cross-sections; check edge incidence and winding. A closed manifold surface normally has two incident faces per edge.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
