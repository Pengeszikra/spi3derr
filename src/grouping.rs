// Real groups in the workshop (Spider Paint's, the same rules: groups.rs): a group is handled exactly as one object. The
// pointer, B, Tab, G R S, the gizmo, Ctrl+D, Shift+X, K, /lock and the MCP all take a whole UNIT: at the top of the scene
// an outermost group or a loose object; inside an entered group (Q on it, /enter; Esc, /leave come back out) that group's
// own objects and the groups directly in it. Ctrl+G (/group [name]) makes a group of what is selected (groups nest),
// /ungroup takes the group under the cross apart by one level, /groups lists the tree.
use crate::app::{App, Tgt};
use crate::groups;
use crate::mesh::Bounds;

impl App {
    /// Is the object inside the entered group (every object is at the top of the scene)?
    pub fn in_scope(&self, i: usize) -> bool {
        self.scene.objects.get(i).is_some_and(|o| groups::in_group(o.group(), &self.scope))
    }

    /// The group that is one unit with this object, seen from the entered group (None: the object is a unit by itself).
    pub fn unit_key(&self, i: usize) -> Option<String> {
        self.scene.objects.get(i).and_then(|o| groups::unit_key(o.group(), &self.scope))
    }

    /// The objects handled as one with this one (itself alone when it is in no group there), in the scene's order.
    pub fn unit_of(&self, i: usize) -> Vec<usize> {
        match self.unit_key(i) {
            Some(k) => (0..self.scene.objects.len()).filter(|&j| self.unit_key(j).as_deref() == Some(k.as_str())).collect(),
            None => vec![i],
        }
    }

    /// These objects with their whole units, each once, in the order met.
    pub fn units_of(&self, objs: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = vec![];
        for &i in objs {
            if i < self.scene.objects.len() && !out.contains(&i) {
                out.extend(self.unit_of(i).into_iter().filter(|j| !out.contains(j)).collect::<Vec<_>>());
            }
        }
        out
    }

    /// The unit's name: the group's own name, or the object's.
    pub fn unit_name(&self, i: usize) -> String {
        match self.unit_key(i) {
            Some(k) => groups::path(&k).pop().unwrap_or_default(),
            None => self.scene.objects.get(i).map(|o| o.name.clone()).unwrap_or_default(),
        }
    }

    /// The box round the whole unit.
    pub fn unit_bounds(&self, i: usize) -> Option<Bounds> {
        self.bounds_of(&self.unit_of(i))
    }

    /// The box round these objects (the empty ones left out).
    pub fn bounds_of(&self, objs: &[usize]) -> Option<Bounds> {
        let mut all: Option<Bounds> = None;
        for &j in objs {
            let Some(o) = self.scene.objects.get(j).filter(|o| !o.mesh.positions.is_empty()) else { continue };
            let b = o.shown().bounds();
            all = Some(match all {
                Some(a) => Bounds::union(&a, &b),
                None => b,
            });
        }
        all
    }

    /// How many units the selection is.
    pub fn selected_units(&self) -> usize {
        let mut seen: Vec<usize> = vec![];
        let mut n = 0;
        for &i in &self.sel {
            if !seen.contains(&i) {
                seen.extend(self.unit_of(i));
                n += 1;
            }
        }
        n
    }

    fn group_name_taken(&self, n: &str) -> bool {
        self.scene.objects.iter().any(|o| groups::path(o.group()).iter().any(|s| s == n))
    }

    /// A group name nothing has yet, from `base` ("table-2" gives "table-3"…); `also` are names just given out.
    pub fn fresh_group_name(&self, base: &str, also: &[String]) -> String {
        let taken = |n: &str| self.group_name_taken(n) || also.iter().any(|a| a == n) || self.scene.objects.iter().any(|o| o.name == n);
        if !taken(base) {
            return base.to_string();
        }
        let stem = match base.rsplit_once('-') {
            Some((a, b)) if !a.is_empty() && !b.is_empty() && b.chars().all(|c| c.is_ascii_digit()) => a,
            _ => base,
        };
        groups::fresh(&taken, stem)
    }

    /// Copies of these objects, at the same place, as the last objects of the scene: a copied group is a new group beside
    /// the original (it and every group in it under a fresh name). Their indices.
    pub fn copy_objs(&mut self, objs: &[usize]) -> Vec<usize> {
        let at: Vec<Option<String>> = objs.iter().map(|&i| self.unit_key(i)).collect();
        self.copy_objs_of(objs, &at)
    }

    /// The same, the copied group of each object given (its path joined; None: the object alone is copied, where it is).
    pub fn copy_objs_of(&mut self, objs: &[usize], units: &[Option<String>]) -> Vec<usize> {
        let mut renamed: Vec<(String, String)> = vec![];
        let mut fresh = vec![];
        for (n, &i) in objs.iter().enumerate() {
            let Some(src) = self.scene.objects.get(i) else { continue };
            let mut o = src.clone();
            if let Some(key) = units.get(n).cloned().flatten() {
                let at = groups::path(&key);
                let given: Vec<String> = renamed.iter().map(|(_, b)| b.clone()).collect();
                let mut rename = |old: &str| -> String {
                    if let Some((_, b)) = renamed.iter().find(|(a, _)| a == old) {
                        return b.clone();
                    }
                    let n = self.fresh_group_name(old, &[given.clone(), renamed.iter().map(|(_, b)| b.clone()).collect()].concat());
                    renamed.push((old.to_string(), n.clone()));
                    n
                };
                let g = groups::copied(src.group(), &at, &mut rename);
                // (a member named after its group, "tree.crown", follows the new name)
                for (old, new) in &renamed {
                    if let Some(rest) = o.name.strip_prefix(&format!("{old}.")) {
                        o.name = format!("{new}.{rest}");
                    }
                }
                o.set_group(g);
            }
            o.name = self.scene.fresh_name(&o.name);
            o.ghost = false;
            self.scene.objects.push(o);
            fresh.push(self.scene.objects.len() - 1);
        }
        fresh
    }

    /// Ctrl+G, /group [name]: what is selected (or under the cross) becomes one group, made in the entered group. Groups
    /// nest: a group among them goes into the new one whole.
    pub fn group_now(&mut self, name: Option<&str>) {
        let subj = self.subjects();
        if subj.is_empty() {
            return self.note("group: select the parts with B first (or put the cross on one)");
        }
        let name = match name {
            Some(n) if !groups::valid_name(n) => return self.note("group: a name without / (at most 64 letters)"),
            Some(n) if self.group_name_taken(n) => return self.note(format!("there is a group {n} already")),
            Some(n) => n.to_string(),
            None => groups::fresh(&|n| self.group_name_taken(n) || self.scene.objects.iter().any(|o| o.name == n), "group"),
        };
        self.push_undo();
        let scope = self.scope.clone();
        for &i in &subj {
            let g = groups::into(self.scene.objects[i].group(), &scope, &name);
            self.scene.objects[i].set_group(g);
        }
        self.sel = subj.clone();
        self.after_change();
        self.note(format!("group {name}: {} objects, handled as one · Q goes into it · /ungroup takes it apart", subj.len()));
    }

    /// /ungroup: the groups among the selection (or the one under the cross) taken apart by one level: their objects and
    /// the groups in them become units of their own.
    pub fn ungroup_now(&mut self) {
        let subj = self.subjects();
        let mut keys: Vec<String> = vec![];
        for &i in &subj {
            if let Some(k) = self.unit_key(i) {
                if !keys.contains(&k) {
                    keys.push(k);
                }
            }
        }
        if keys.is_empty() {
            return self.note("ungroup: put the cross on a group (or select it with B)");
        }
        if self.locked_note(&subj) {
            return;
        }
        self.push_undo();
        for k in &keys {
            let at = groups::path(k);
            for o in self.scene.objects.iter_mut() {
                if groups::in_group(o.group(), &at) {
                    let g = groups::without(o.group(), &at);
                    o.set_group(g);
                }
            }
        }
        self.sel = subj;
        self.after_change();
        let names: Vec<String> = keys.iter().map(|k| groups::path(k).pop().unwrap_or_default()).collect();
        self.note(format!("ungrouped {}", names.join(", ")));
    }

    /// Q, /enter: into the group under the cross (or the target's); true when there was one.
    pub fn enter_group(&mut self) -> bool {
        if self.edit.is_some() {
            return false;
        }
        let i = self.aim_obj().filter(|&i| self.in_scope(i)).or(match self.target {
            Some(Tgt::Obj(i)) => Some(i),
            _ => None,
        });
        let Some(key) = i.and_then(|i| self.unit_key(i)) else { return false };
        let i = i.unwrap();
        // (only a group that lies in the entered one is entered: seen from outside it would not be a step in)
        let at = groups::path(&key);
        if at.len() != self.scope.len() + 1 || !groups::in_group(self.scene.objects[i].group(), &self.scope) {
            return false;
        }
        self.scope = at;
        self.sel.clear();
        self.gg = None;
        self.dirty = true;
        let n = self.scope.join(" / ");
        self.note(format!("in the group {n}: its parts are handled one by one · Esc comes back out"));
        true
    }

    /// Esc, /leave: out of the entered group by one level; true when one was entered.
    pub fn leave_group(&mut self) -> bool {
        if self.scope.pop().is_none() {
            return false;
        }
        self.sel.clear();
        self.gg = None;
        self.dirty = true;
        if self.scope.is_empty() {
            self.note("out of the group");
        } else {
            let n = self.scope.join(" / ");
            self.note(format!("in the group {n}"));
        }
        true
    }

    /// The entered group still exists (an undo, a delete or an ungroup may have taken it): if not, out to the one that does.
    pub fn heal_scope(&mut self) {
        while !self.scope.is_empty() && !self.scene.objects.iter().any(|o| groups::in_group(o.group(), &self.scope)) {
            self.scope.pop();
        }
    }

    /// The members of the group named `name` (every object in it, the groups in it too).
    pub fn group_members(&self, name: &str) -> Vec<usize> {
        match groups::path_of(self.scene.objects.iter().map(|o| o.group()), name) {
            Some(at) => (0..self.scene.objects.len()).filter(|&i| groups::in_group(self.scene.objects[i].group(), &at)).collect(),
            None => vec![],
        }
    }

    /// The group tree as one line: room(table(top, leg ×4), lamp), …
    pub fn groups_text(&self) -> String {
        fn walk(a: &App, at: &[String]) -> Vec<String> {
            let mut kids: Vec<String> = vec![];
            let mut loose = 0;
            for o in &a.scene.objects {
                let p = groups::path(o.group());
                if p.len() < at.len() || p[..at.len()] != *at {
                    continue;
                }
                if p.len() == at.len() {
                    loose += 1;
                } else if !kids.contains(&p[at.len()]) {
                    kids.push(p[at.len()].clone());
                }
            }
            let mut out: Vec<String> = kids
                .iter()
                .map(|k| {
                    let mut next = at.to_vec();
                    next.push(k.clone());
                    format!("{k}({})", walk(a, &next).join(", "))
                })
                .collect();
            if loose > 0 && !at.is_empty() {
                out.push(format!("{loose} object{}", if loose == 1 { "" } else { "s" }));
            }
            out
        }
        let t = walk(self, &[]);
        if t.is_empty() { "no groups: select parts with B, then Ctrl+G (or /group name)".into() } else { format!("groups: {}", t.join(" · ")) }
    }
}
