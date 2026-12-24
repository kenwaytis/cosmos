//! A time-ordered projection of the Host tree. Node IDs increase in append
//! order, whereas the wire tree is DFS and timestamps can move backwards.
use cosmos_agent::{Entry, TreeNode};
use gpui::{ScrollStrategy, UniformListScrollHandle};
use std::collections::HashMap;

// Reserve the last lane for detached nodes. Beyond this bound, show a
// parent reference rather than drawing false connections or squeezing text.
pub const LANES: usize = 6;
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Filter {
    #[default]
    All,
    Forks,
    Failed,
}
impl Filter {
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "All nodes",
            Self::Forks => "Forks",
            Self::Failed => "Failed",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Forks,
            Self::Forks => Self::Failed,
            Self::Failed => Self::All,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Mode {
    #[default]
    Read,
    Branch,
    Edit,
}
impl Mode {
    pub fn can_submit(self, text: &str, original: Option<&str>) -> bool {
        let text = text.trim();
        !text.is_empty()
            && match self {
                Self::Read => false,
                Self::Branch => true,
                Self::Edit => original.is_some_and(|old| old.trim() != text),
            }
    }
}
#[derive(Clone)]
pub enum Action {
    Select(i64),
    Locate(i64),
    ToggleDetails,
    Filter,
    EditMessage { node: i64, row: usize },
    Compose(Mode),
    Commit,
    Jump,
}

impl Action {
    pub fn read_only(&self) -> bool {
        matches!(
            self,
            Self::Select(_) | Self::Locate(_) | Self::ToggleDetails | Self::Filter
        )
    }
}

#[derive(Default, Clone)]
pub struct Rail {
    pub lane: usize,
    pub incoming: bool,
    // None: empty, Some(true): active edge, Some(false): other branch.
    pub through: [Option<bool>; LANES],
    pub outgoing: [Option<bool>; LANES],
}
pub struct Row {
    pub index: usize,
    pub rail: Rail,
    pub forks: usize,
}
#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<TreeNode>,
    pub rows: Vec<Row>,
    pub head: i64,
    pub cursor: Option<i64>,
    pub lanes: usize,
    pub leaves: usize,
    pub selected: Option<i64>,
    pub preview: Option<Entry>,
    pub expected: i64,
    pub mode: Mode,
    pub inline_row: Option<usize>,
    pub busy: bool,
    pub details: bool,
    pub filter: Filter,
    pub scroll: UniformListScrollHandle,
    children: HashMap<i64, Vec<i64>>,
}
impl Tree {
    pub fn update(
        &mut self,
        mut nodes: Vec<TreeNode>,
        head: i64,
        cursor: Option<i64>,
        query: &str,
    ) {
        let first = self.cursor.is_none();
        self.cursor = cursor;
        self.head = head;
        nodes.sort_unstable_by_key(|n| n.id);
        self.nodes = nodes;
        self.children.clear();
        for n in &self.nodes {
            self.children.entry(n.parent).or_default().push(n.id);
        }
        self.leaves = self
            .nodes
            .iter()
            .filter(|n| !self.children.contains_key(&n.id))
            .count();
        self.rebuild(query);
        if first {
            self.reveal(self.selected.unwrap_or(self.head));
        }
    }
    pub fn node(&self, id: i64) -> Option<&TreeNode> {
        self.nodes
            .binary_search_by_key(&id, |n| n.id)
            .ok()
            .map(|i| &self.nodes[i])
    }
    pub fn siblings(&self, node: &TreeNode) -> Option<(usize, &[i64])> {
        let ids = self.children.get(&node.parent)?;
        if ids.len() < 2 {
            return None;
        }
        Some((ids.binary_search(&node.id).ok()?, ids))
    }
    pub fn reveal(&self, id: i64) {
        if let Ok(ix) = self
            .rows
            .binary_search_by_key(&id, |r| self.nodes[r.index].id)
        {
            self.scroll
                .scroll_to_item_strict(ix, ScrollStrategy::Center);
        }
    }
    pub fn rebuild(&mut self, query: &str) {
        let q = query.trim().to_lowercase();
        let mut nearest: HashMap<i64, usize> = HashMap::new();
        let mut edges: Vec<Vec<usize>> = vec![];
        self.rows.clear();
        self.lanes = 1;
        for (index, n) in self.nodes.iter().enumerate() {
            let forks = self.children.get(&n.id).map_or(0, Vec::len);
            let parent = nearest.get(&n.parent).copied();
            let matched = n.kind != "native_agent"
                && match self.filter {
                    Filter::All => true,
                    Filter::Forks => forks > 1,
                    Filter::Failed => n.failed,
                }
                && if let Some(key) = q.strip_prefix('#') {
                    key.parse::<i64>() == Ok(n.id)
                } else {
                    q.is_empty()
                        || n.preview.to_lowercase().contains(&q)
                        || n.kind.contains(&q)
                        || crate::tr(&n.kind).to_lowercase().contains(&q)
                };
            let collapsed = !self.details
                && q.is_empty()
                && self.filter == Filter::All
                && forks == 1
                && !n.failed
                && n.id != self.head
                && self.selected != Some(n.id)
                && matches!(n.kind.as_str(), "tool" | "call" | "notice");
            if !matched || collapsed {
                if let Some(p) = parent {
                    nearest.insert(n.id, p);
                }
                continue;
            }
            let ix = self.rows.len();
            if let Some(p) = parent {
                edges[p].push(ix);
            }
            edges.push(vec![]);
            nearest.insert(n.id, ix);
            self.rows.push(Row {
                index,
                rail: Rail::default(),
                forks,
            });
        }
        // Each reserved lane ends at a visible child. Only the parent row
        // curves into a new lane; all intervening rows carry a straight line.
        let mut pending = [None; LANES];
        for (ix, children) in edges.iter_mut().enumerate() {
            // Keep the active path continuous even when hundreds of siblings
            // compete for the bounded number of lanes.
            if let Some(pos) = children
                .iter()
                .position(|&child| self.nodes[self.rows[child].index].active)
            {
                children[..=pos].rotate_right(1);
            }
            let mut rail = Rail::default();
            if let Some(l) = pending.iter().position(|&end| end == Some(ix)) {
                rail.incoming = true;
                rail.lane = l;
                pending[l] = None;
            } else {
                rail.lane = pending
                    .iter()
                    .position(Option::is_none)
                    .unwrap_or(LANES - 1);
            }
            self.lanes = self.lanes.max(rail.lane + 1);
            for (l, end) in pending.iter().enumerate() {
                rail.through[l] = end.map(|i| self.nodes[self.rows[i].index].active);
            }
            for &child in children.iter() {
                let lane = if pending[rail.lane].is_none() && rail.lane < LANES - 1 {
                    rail.lane
                } else if let Some(l) = pending[..LANES - 1].iter().position(Option::is_none) {
                    l
                } else {
                    break;
                };
                pending[lane] = Some(child);
                rail.outgoing[lane] = Some(self.nodes[self.rows[child].index].active);
            }
            self.rows[ix].rail = rail;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_require_changed_text_but_branches_can_repeat_a_message() {
        assert!(!Mode::Edit.can_submit("  ", Some("before")));
        assert!(!Mode::Edit.can_submit("before\n", Some("before")));
        assert!(!Mode::Edit.can_submit("after", None));
        assert!(Mode::Edit.can_submit("after", Some("before")));
        assert!(Mode::Branch.can_submit("before", Some("before")));
        assert!(!Mode::Branch.can_submit("", None));
    }

    #[test]
    fn personal_history_can_inspect_but_not_change_paths() {
        use Action::*;
        for action in [Select(7), Locate(6), ToggleDetails, Filter] {
            assert!(action.read_only());
        }
        for action in [
            Compose(Mode::Branch),
            Compose(Mode::Edit),
            EditMessage { node: 7, row: 1 },
            Commit,
            Jump,
        ] {
            assert!(!action.read_only());
        }
    }
    fn node(id: i64, parent: i64, kind: &str) -> TreeNode {
        TreeNode {
            id,
            parent,
            kind: kind.into(),
            at: 1000 - id,
            active: matches!(id, 1 | 4),
            ..Default::default()
        }
    }
    #[test]
    fn append_order_and_active_lane_survive_projection() {
        let mut t = Tree::default();
        t.update(
            vec![
                node(1, 0, "user"),
                node(2, 1, "assistant"),
                node(5, 2, "user"),
                node(3, 1, "user"),
                node(4, 1, "user"),
            ],
            4,
            Some(9),
            "",
        );
        assert_eq!(
            t.nodes.iter().map(|n| n.id).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5]
        );
        assert_eq!(t.rows[0].forks, 3);
        assert_eq!(t.leaves, 3);
        let lane = t.rows[3].rail.lane;
        assert_ne!(lane, t.rows[1].rail.lane);
        assert_eq!(t.rows[0].rail.outgoing[lane], Some(true));
        assert_eq!(t.rows[2].rail.through[lane], Some(true));
        assert!(t.rows[3].rail.incoming);
        assert_eq!(t.siblings(&t.nodes[3]).unwrap().0, 2);
    }
    #[test]
    fn hidden_process_connects_nearest_ancestors_and_search_finds_calls() {
        let mut t = Tree::default();
        let mut failure = node(4, 3, "tool");
        failure.failed = true;
        t.update(
            vec![
                node(1, 0, "user"),
                node(2, 1, "assistant"),
                node(3, 2, "call"),
                failure,
                node(5, 4, "assistant"),
            ],
            5,
            Some(5),
            "",
        );
        assert_eq!(t.rows.len(), 4);
        assert!(t.rows[2].rail.incoming);
        t.rebuild("#3");
        assert_eq!(t.rows.len(), 1);
        assert_eq!(t.nodes[t.rows[0].index].kind, "call");
        t.filter = Filter::Failed;
        t.rebuild("");
        assert_eq!(t.nodes[t.rows[0].index].id, 4);
        t.filter = Filter::All;
        t.details = true;
        t.rebuild("");
        assert_eq!(t.rows.len(), 5);
    }
    #[test]
    fn dense_fanout_has_bounded_width_and_no_phantom_edges() {
        let mut t = Tree::default();
        let mut nodes = vec![node(1, 0, "user")];
        nodes.extend((2..=5000).map(|id| node(id, 1, "assistant")));
        for n in &mut nodes {
            n.active = matches!(n.id, 1 | 5000);
        }
        t.update(nodes, 5000, Some(5000), "");
        assert_eq!(t.rows.len(), 5000);
        assert!(t.lanes <= LANES);
        assert_eq!(t.rows.iter().filter(|r| r.rail.incoming).count(), LANES - 1);
        assert!(t.rows[4999].rail.incoming);
        assert!(!t.rows[4998].rail.incoming);
    }
}
