// Groups: a tree of named groups over the scene's objects (Spider Paint's src/groups.js in Rust, the same rules).
//
// The tree is stored on the objects alone: `group` is the PATH of the groups an object is in, outermost first, joined with
// '/' ("room/table": the object is in the group table, which is in the group room). A group exists while an object names
// it; a scene file written before groups could nest (one name, no '/') reads as it always did.
//
// A UNIT is what one command takes: at the top of the scene a whole outermost group, or an object that is in no group.
// Inside an entered group (`scope`, its path) the units are that group's own objects and the groups directly in it.

pub const SEP: char = '/';

/// The path of a `group` value: ["room", "table"] of "room/table"; empty of none.
pub fn path(g: &str) -> Vec<String> {
    g.split(SEP).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// The `group` value of a path (None of the empty one).
pub fn join(p: &[String]) -> Option<String> {
    if p.is_empty() { None } else { Some(p.join("/")) }
}

fn starts_with(p: &[String], head: &[String]) -> bool {
    head.len() <= p.len() && head.iter().zip(p).all(|(a, b)| a == b)
}

/// Is this `group` value inside the group `scope` (itself or deeper)? Every object is inside the empty path.
pub fn in_group(g: &str, scope: &[String]) -> bool {
    starts_with(&path(g), scope)
}

/// The unit of a `group` value seen from inside `scope`: the path (joined) of the group that is one unit there, or None
/// when the object is a unit by itself. Inside scope that is the group directly in scope; outside it, the outermost group
/// that does not hold scope.
pub fn unit_key(g: &str, scope: &[String]) -> Option<String> {
    let p = path(g);
    let mut c = 0;
    while c < p.len() && c < scope.len() && p[c] == scope[c] {
        c += 1;
    }
    if p.len() > c { Some(p[..=c].join("/")) } else { None }
}

/// A name a group may have: not empty, at most 64 long, without the separator.
pub fn valid_name(n: &str) -> bool {
    !n.trim().is_empty() && n.chars().count() <= 64 && !n.contains(SEP)
}

/// The path of the group named `name` among these `group` values (the first one found).
pub fn path_of<'a>(values: impl Iterator<Item = &'a str>, name: &str) -> Option<Vec<String>> {
    for g in values {
        let p = path(g);
        if let Some(i) = p.iter().position(|s| s == name) {
            return Some(p[..=i].to_vec());
        }
    }
    None
}

/// A name no group (and none of `taken`) has yet: base-1, base-2, …
pub fn fresh(taken: &dyn Fn(&str) -> bool, base: &str) -> String {
    let mut n = 1;
    loop {
        let name = format!("{base}-{n}");
        if !taken(&name) {
            return name;
        }
        n += 1;
    }
}

/// Grouping: the `group` value of a unit of `scope` once the new group `name` (made in scope) takes it in.
pub fn into(g: &str, scope: &[String], name: &str) -> Option<String> {
    let p = path(g);
    let mut out = scope.to_vec();
    out.push(name.into());
    if starts_with(&p, scope) {
        out.extend_from_slice(&p[scope.len()..]);
    }
    join(&out)
}

/// Ungrouping: the `group` value without the group `at` (its members move up one level; inner groups stay groups).
pub fn without(g: &str, at: &[String]) -> Option<String> {
    let p = path(g);
    if at.is_empty() || !starts_with(&p, at) {
        return join(&p);
    }
    let mut out = p[..at.len() - 1].to_vec();
    out.extend_from_slice(&p[at.len()..]);
    join(&out)
}

/// Renaming: every group named `from` becomes `to`.
pub fn renamed(g: &str, from: &str, to: &str) -> Option<String> {
    join(&path(g).into_iter().map(|s| if s == from { to.to_string() } else { s }).collect::<Vec<_>>())
}

/// Copying the group `at`: the `group` value of a copy of one of its members. The copied group and every group in it get
/// a new name from `rename`; the groups it lies in are kept, so the copy is a sibling of the original.
pub fn copied(g: &str, at: &[String], rename: &mut dyn FnMut(&str) -> String) -> Option<String> {
    let p = path(g);
    if at.is_empty() || !starts_with(&p, at) {
        return join(&p);
    }
    let mut out = p[..at.len() - 1].to_vec();
    out.extend(p[at.len() - 1..].iter().map(|s| rename(s)));
    join(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    #[test]
    fn units_scopes_grouping_and_copies_as_in_spider_paint() {
        assert_eq!(path("room/table"), s(&["room", "table"]));
        assert_eq!(unit_key("room/table", &[]), Some("room".into()));
        assert_eq!(unit_key("room/table", &s(&["room"])), Some("room/table".into()));
        assert_eq!(unit_key("room", &s(&["room"])), None);
        assert_eq!(unit_key("room/chair/leg", &s(&["room", "table"])), Some("room/chair".into()));
        assert_eq!(unit_key("", &[]), None);
        assert!(in_group("room/table", &s(&["room"])) && !in_group("hall", &s(&["room"])) && in_group("", &[]));
        assert_eq!(into("table", &[], "room"), Some("room/table".into()));
        assert_eq!(into("room/table", &s(&["room"]), "set"), Some("room/set/table".into()));
        assert_eq!(without("room/table", &s(&["room"])), Some("table".into()));
        assert_eq!(without("room", &s(&["room"])), None);
        assert_eq!(renamed("room/table", "table", "desk"), Some("room/desk".into()));
        let mut k = 0;
        let mut rn = |o: &str| {
            k += 1;
            format!("{o}-{k}")
        };
        assert_eq!(copied("room/table/leg", &s(&["room", "table"]), &mut rn), Some("room/table-1/leg-2".into()));
        assert_eq!(path_of(["a/b", "c"].into_iter(), "b"), Some(s(&["a", "b"])));
        assert!(valid_name("table") && !valid_name("a/b") && !valid_name(" "));
        assert_eq!(fresh(&|n| n == "group-1", "group"), "group-2");
    }
}
