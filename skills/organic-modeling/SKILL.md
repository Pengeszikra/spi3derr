---
name: organic-modeling
description: Build stylized plants, terrain and organic forms with economical polygon geometry.
---
# Organic Modeling

## Workflow
1. Identify growth direction, branching structure, mass distribution and silhouette.
2. Use tapered cross-sections, connected loops and irregular profiles rather than stacking identical primitives. Vary scale and orientation while keeping a coherent structure.
3. For foliage, consider simple crowns, sparse geometry or supported procedural materials. Use mesh-baked variants for large static populations if profiling favors them.
4. For curved terrain, project sketches to the intended surface and fill in its local frame. Elevation follows local normals or radial directions where appropriate.
5. Assign material regions for bark, leaves, rock, soil and water. Vary a deterministic seed if the implementation supports it.
6. Inspect branch connections, ground contact, silhouette and repeated instances. Check the cost of transparency and procedural effects on the target device.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
