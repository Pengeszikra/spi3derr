// The modeling skills (skills/<name>/SKILL.md, the same as spi3der's and Spider Paint's, with this server's tools in their
// shared constraints), built in: the MCP server offers them as the modeling_skill tool, the resources skill://<name> and the
// prompts <name>.

pub const SKILLS: &[(&str, &str)] = &[
    ("architectural-modeling", include_str!("../skills/architectural-modeling/SKILL.md")),
    ("character-modeling", include_str!("../skills/character-modeling/SKILL.md")),
    ("face-materials", include_str!("../skills/face-materials/SKILL.md")),
    ("geometry-validation", include_str!("../skills/geometry-validation/SKILL.md")),
    ("hard-surface-modeling", include_str!("../skills/hard-surface-modeling/SKILL.md")),
    ("low-poly-modeling", include_str!("../skills/low-poly-modeling/SKILL.md")),
    ("mesh-topology", include_str!("../skills/mesh-topology/SKILL.md")),
    ("organic-modeling", include_str!("../skills/organic-modeling/SKILL.md")),
    ("procedural-modeling", include_str!("../skills/procedural-modeling/SKILL.md")),
    ("reference-modeling", include_str!("../skills/reference-modeling/SKILL.md")),
    ("scale-and-proportions", include_str!("../skills/scale-and-proportions/SKILL.md")),
    ("scene-composition", include_str!("../skills/scene-composition/SKILL.md")),
    ("scientific-modeling", include_str!("../skills/scientific-modeling/SKILL.md")),
];

/// the description line of a skill's front matter
pub fn description(text: &str) -> &str {
    text.lines().find_map(|l| l.strip_prefix("description:")).map(str::trim).unwrap_or("")
}

/// the skill's text without its front matter, headed with its name
pub fn text(name: &str) -> Option<String> {
    let (n, t) = SKILLS.iter().find(|(n, _)| *n == name)?;
    let body = t.strip_prefix("---").and_then(|r| r.split_once("\n---\n")).map(|(_, b)| b).unwrap_or(t);
    Some(format!("# skill: {n}\n\n{}", body.trim()))
}

/// the list, one line each
pub fn list() -> String {
    let mut s = String::from("The modeling skills (modeling_skill { name } gives one):");
    for (n, t) in SKILLS {
        s.push_str(&format!("\n- {n}: {}", description(t)));
    }
    s
}

pub const NOTE: &str = " Model well: before building anything more than a box, call modeling_skill with the fitting skill (low-poly-modeling, hard-surface-modeling, architectural-modeling, organic-modeling, character-modeling, reference-modeling, scene-composition, scientific-modeling, procedural-modeling, face-materials, mesh-topology, scale-and-proportions) and follow its workflow; finish with geometry-validation. In short: decide the real size and a face budget first, block the main masses at true dimensions, shape them (tapered profiles, extrusions, not stacked spheres and boxes), build the whole object (back, sides, underside), colour by face materials, group a part that has pieces, model a repeated thing once and place every further one with instance, and look from several views before saying it is done.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thirteen_skills_with_descriptions() {
        assert_eq!(SKILLS.len(), 13);
        assert!(SKILLS.iter().all(|(_, t)| !description(t).is_empty()));
        let t = text("low-poly-modeling").unwrap();
        assert!(t.starts_with("# skill: low-poly-modeling") && t.contains("## Workflow") && !t.contains("\nname:"));
        assert!(list().contains("geometry-validation"));
    }
}
