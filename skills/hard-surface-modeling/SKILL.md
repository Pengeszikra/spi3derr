---
name: hard-surface-modeling
description: Model manufactured objects, mechanical assemblies, furniture and vehicles.
---
# Hard Surface Modeling

## Workflow
1. Define overall envelope, part dimensions, assembly interfaces and functional clearances.
2. Build primary parts from profiles and section changes. Make thickness explicit for panels and shells. Use purposeful chamfers, tapers and edge breaks.
3. Place holes, recesses and attachments according to their real function. Use supported cutting or mesh-editing tools; check resulting topology.
4. Join only parts intended to be continuous. Separate moving components and set their local pivots at hinges or axes. Do not hide erroneous gaps with camera placement.
5. Assign material per component or face region: metal, painted panel, glass, rubber and similar surfaces. Keep markings geometric or face-based.
6. Check dimensions, collision/clearance, contact surfaces and rear/underside views. Test moving parts if the engine supports them.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
