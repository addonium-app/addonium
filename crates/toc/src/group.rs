//! Grouping addon folders into logical addons, conservatively.
//!
//! Rules run from most to least certain (see [`GroupReason`]). One safety rule always holds:
//! folders that declare **different** IDs for the same source are never merged. Folders that
//! declare an ID are only grouped by the first two rules (hint, shared ID), never by name
//! heuristics. A folder that matches several groups stays alone and is flagged as ambiguous.
//! Source matching (M2) refines this with the real release file lists.

use addonium_core::GroupReason;

use crate::toc::{SourceIds, Toc};

/// A loadable addon folder and its chosen TOC.
#[derive(Debug, Clone, Copy)]
pub struct FolderInput<'a> {
    pub name: &'a str,
    pub toc: &'a Toc,
}

/// A logical addon: its root folder and members (root first, with [`GroupReason::Root`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub root: String,
    pub members: Vec<(String, GroupReason)>,
    /// For a lone folder whose grouping was ambiguous: the candidate roots.
    pub ambiguous_with: Vec<String>,
}

fn is_sep(c: char) -> bool {
    c == '-' || c == '_'
}

/// Name up to the first separator: `Mods-Party-A` → `Mods`.
fn stem(name: &str) -> &str {
    name.split(is_sep).next().unwrap_or(name)
}

fn has_any_id(ids: &SourceIds) -> bool {
    ids.curseforge.is_some()
        || ids.wago.is_some()
        || ids.wowinterface.is_some()
        || ids.tukui.is_some()
}

/// Merges `b` into `a` if they don't conflict; `None` on conflict.
fn merge_ids(a: &SourceIds, b: &SourceIds) -> Option<SourceIds> {
    fn pick<T: Clone + PartialEq>(x: &Option<T>, y: &Option<T>) -> Option<Option<T>> {
        match (x, y) {
            (Some(p), Some(q)) if p != q => None,
            _ => Some(x.clone().or_else(|| y.clone())),
        }
    }
    Some(SourceIds {
        curseforge: pick(&a.curseforge, &b.curseforge)?,
        wago: pick(&a.wago, &b.wago)?,
        wowinterface: pick(&a.wowinterface, &b.wowinterface)?,
        tukui: pick(&a.tukui, &b.tukui)?,
    })
}

struct Grouper {
    parent: Vec<usize>,
    /// Merged IDs per set (valid at set roots).
    ids: Vec<SourceIds>,
    reason: Vec<GroupReason>,
    /// How often other folders pointed at this one (hint, dependency, name); picks the root.
    pointed: Vec<usize>,
}

impl Grouper {
    fn find(&mut self, mut i: usize) -> usize {
        while self.parent[i] != i {
            self.parent[i] = self.parent[self.parent[i]];
            i = self.parent[i];
        }
        i
    }

    /// Attaches `child` to `target`'s group unless their IDs conflict. Returns whether it did.
    fn link(&mut self, child: usize, target: usize, reason: GroupReason) -> bool {
        let (a, b) = (self.find(child), self.find(target));
        if a == b {
            return true;
        }
        let Some(merged) = merge_ids(&self.ids[a], &self.ids[b]) else {
            return false;
        };
        self.parent[a] = b;
        self.ids[b] = merged;
        // The joining folder and the representative of its set (when a whole set joins) both
        // record why; otherwise folders carried along indirectly would look like roots.
        for member in [child, a] {
            if self.reason[member] == GroupReason::Root {
                self.reason[member] = reason;
            }
        }
        self.pointed[target] += 1;
        true
    }
}

/// Groups folders into logical addons.
#[must_use]
pub fn group_folders(folders: &[FolderInput<'_>]) -> Vec<Group> {
    let n = folders.len();
    let lower: Vec<String> = folders
        .iter()
        .map(|f| f.name.to_ascii_lowercase())
        .collect();
    let index = |name: &str| lower.iter().position(|l| l.eq_ignore_ascii_case(name));
    let own_ids: Vec<SourceIds> = folders.iter().map(|f| f.toc.source_ids()).collect();
    let mut g = Grouper {
        parent: (0..n).collect(),
        ids: own_ids.clone(),
        reason: vec![GroupReason::Root; n],
        pointed: vec![0; n],
    };
    let mut ambiguous: Vec<Vec<String>> = vec![Vec::new(); n];

    // 1. Explicit hints.
    for (i, f) in folders.iter().enumerate() {
        if let Some(t) = f.toc.part_of().and_then(index).filter(|&t| t != i) {
            g.link(i, t, GroupReason::Hint);
        }
    }

    // 2. Shared source IDs.
    for i in 0..n {
        for j in 0..i {
            let (a, b) = (&own_ids[i], &own_ids[j]);
            let shared = (a.curseforge.is_some() && a.curseforge == b.curseforge)
                || (a.wago.is_some() && a.wago == b.wago)
                || (a.wowinterface.is_some() && a.wowinterface == b.wowinterface)
                || (a.tukui.is_some() && a.tukui == b.tukui);
            if shared {
                g.link(i, j, GroupReason::SharedSourceId);
            }
        }
    }

    // 3. Sibling prefix: an ID-less folder joins the single *established* group (one with an ID
    //    or several folders) whose members share its name up to the last separator. Only for
    //    names with at least two separators; other lone ID-less siblings don't compete.
    for i in 0..n {
        if has_any_id(&own_ids[i]) || g.find(i) != i || folders[i].name.matches(is_sep).count() < 2
        {
            continue;
        }
        let cut = lower[i].rfind(is_sep).map_or(0, |p| p + 1);
        let prefix = &lower[i][..cut];
        let size_of = |g: &mut Grouper, r: usize| (0..n).filter(|&k| g.find(k) == r).count();
        let mut groups: Vec<usize> = Vec::new();
        for j in (0..n).filter(|&j| j != i && lower[j].starts_with(prefix)) {
            let r = g.find(j);
            if has_any_id(&g.ids[r]) || size_of(&mut g, r) > 1 {
                groups.push(r);
            }
        }
        groups.sort_unstable();
        groups.dedup();
        if let [target] = groups[..] {
            let anchor = (0..n)
                .find(|&j| j != i && g.find(j) == target)
                .unwrap_or(target);
            g.link(i, anchor, GroupReason::SiblingPrefix);
        }
    }

    // 4. Required dependency with the same name stem (ID-less folders only).
    for (i, f) in folders.iter().enumerate() {
        if has_any_id(&own_ids[i]) {
            continue;
        }
        let deps: Vec<usize> = f
            .toc
            .dependencies()
            .iter()
            .filter_map(|d| index(d))
            .filter(|&d| d != i && stem(&lower[d]) == stem(&lower[i]))
            .collect();
        let mut groups: Vec<usize> = deps.iter().map(|&d| g.find(d)).collect();
        groups.sort_unstable();
        groups.dedup();
        match groups[..] {
            [_] => {
                g.link(i, deps[0], GroupReason::PrefixDependency);
            }
            [_, _, ..] if g.find(i) == i => {
                ambiguous[i] = deps.iter().map(|&d| folders[d].name.to_owned()).collect();
            }
            _ => {}
        }
    }

    // 5. Name extension: `<Root>_x` / `<Root>-x` next to an existing `<Root>` (lone, ID-less).
    for i in 0..n {
        if has_any_id(&own_ids[i]) || g.find(i) != i || !ambiguous[i].is_empty() {
            continue;
        }
        let name = &lower[i];
        let target = name
            .char_indices()
            .filter(|&(_, c)| is_sep(c))
            .filter_map(|(p, _)| index(&name[..p]))
            .rfind(|&t| t != i);
        if let Some(t) = target {
            g.link(i, t, GroupReason::NameExtension);
        }
    }

    // Collect sets and pick each root.
    let mut sets: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..n {
        let r = g.find(i);
        match sets.iter_mut().find(|(root, _)| *root == r) {
            Some((_, members)) => members.push(i),
            None => sets.push((r, vec![i])),
        }
    }
    sets.into_iter()
        .map(|(set, members)| {
            let group_ids = &g.ids[set];
            let root = *members
                .iter()
                .min_by_key(|&&m| {
                    let carries_id = own_ids[m] == *group_ids && has_any_id(group_ids);
                    (
                        std::cmp::Reverse(g.pointed[m]),
                        !carries_id,
                        folders[m].name.len(),
                        lower[m].clone(),
                    )
                })
                .unwrap_or(&set);
            let mut ordered: Vec<(String, GroupReason)> =
                vec![(folders[root].name.to_owned(), GroupReason::Root)];
            let mut rest: Vec<usize> = members.iter().copied().filter(|&m| m != root).collect();
            rest.sort_by_key(|&m| lower[m].clone());
            for m in rest {
                let reason = if g.reason[m] == GroupReason::Root {
                    // Linked indirectly (it was the target others joined); describe it plainly.
                    GroupReason::SharedSourceId
                } else {
                    g.reason[m]
                };
                ordered.push((folders[m].name.to_owned(), reason));
            }
            let ambiguous_with = if members.len() == 1 {
                ambiguous[root].clone()
            } else {
                Vec::new()
            };
            Group {
                root: folders[root].name.to_owned(),
                members: ordered,
                ambiguous_with,
            }
        })
        .collect()
}
