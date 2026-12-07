---
name: geometry-validation
description: Audit mesh geometry, material assignments, spatial placement and scene correctness.
---
# Geometry Validation

## Workflow
1. Define acceptance checks before modeling: dimensions, topology, object counts, material assignment, target performance and required viewing angles.
2. Measure bounding extents, component placement, gaps, intersections and intended joints. Use scale-relative tolerances. Treat intended overlap or open surfaces as exceptions only when specified.
3. Check invalid indices, non-finite coordinates, duplicate or degenerate faces, inconsistent winding, loose elements and non-manifold edges. Inspect quads for foldover.
4. Check named groups, instance references, local pivots and face materials. Verify absence of missing material references and unsupported dependencies.
5. Inspect multiple independent views and wireframe; fix the specific failing region instead of rebuilding the whole scene. Recheck previously passing conditions.
6. For dense scenes record face/instance counts, load size, frame time and device. Distinguish measured results from estimates; explicitly list skipped checks.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
