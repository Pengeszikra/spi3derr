---
name: scene-composition
description: Compose complete explorable scenes with spatial consistency, meaningful lighting and scale.
---
# Scene Composition

## Workflow
1. Define purpose, spatial layout, intended paths and scale. Place primary objects before secondary props.
2. Build the actual space, not just the portion visible to a preferred camera. Provide coherent backs, sides and surroundings as appropriate to the brief.
3. Establish shared ground or support surfaces. Place characters and furniture at believable relative sizes; avoid accidental floating or interpenetration.
4. Use named groups, reusable instances and a restrained face-material palette. Make visual hierarchy through shape, placement, contrast and available lighting.
5. Inspect eye-level, overhead, reverse and close views. Test movement through the scene if available, including entrances and transitions.
6. Preserve the complete editable scene; a beauty image is secondary evidence, not proof of correct geometry.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
