---
name: scientific-modeling
description: Represent scientific structures and data with explicit units, semantics and uncertainty.
---
# Scientific Modeling

## Workflow
1. Identify the dataset or model, its provenance, coordinate frame, units and accuracy. Do not fabricate values for missing data.
2. Decide whether each element represents a physical surface, a symbolic marker, a field sample or an illustrative abstraction. Document any radius or scale exaggeration.
3. Preserve numerical relationships when transforming to a local frame. For molecules use supplied atom positions and bond data; distinguish measured bonds from inferred ones.
4. Map scientific categories or scalar ranges to face materials and a readable legend. Label units and explain color meaning. Use supported dynamic shaders only when they represent actual data or a stated model.
5. Instance repeated structures when useful, retaining identity and data associations. Do not trade away essential information for appearance.
6. Validate counts, distances, scale, legend and known invariants against the source. Mark hypothetical or unvalidated content explicitly.

## Shared constraints
Use only this server's tools (state, add_box, add_mesh, transform, recolor, remove, camera, air, render, search_assets, import_asset, save, and the slash commands through command); do not invent commands or arguments. Y is up, the ground is y = 0, one unit is one metre unless the brief says otherwise; on a planet or other curved ground, up is away from its centre. Name every object after what it is and model a repeated part once, then copy it (import_asset copies, or the same add_mesh again moved with transform). Preserve existing objects and the person's own work (read state first). Appearance comes from faces: a palette material (mat) or a plain color per face; no image textures, no UV maps. Look at the result from several directions (camera + render, state) and report the checks that could not be made.
