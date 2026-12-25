//! Tree navigation shared by the workspace and todo panes
//!
//! A pane shows a flattened list of its visible items. The cursor is tracked by
//! item id, so it survives reloads and reordering. While a search filter is
//! active, rows that don't match are dimmed (never hidden) and the cursor skips
//! them, like Textual's disabled options.

use std::collections::HashSet;

use crate::store::{Id, Store};

/// One item in either tree
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    Workspace(Id),
    Todo(Id),
}

impl Node {
    pub fn id(self) -> Id {
        match self {
            Node::Workspace(id) | Node::Todo(id) => id,
        }
    }
}

/// A visible row: the item, how deep it is nested, and whether a search
/// filtered it out
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: Node,
    pub depth: usize,
    /// Doesn't match the tree's search: drawn faded, skipped by the cursor
    pub dimmed: bool,
}

impl Row {
    pub fn new(node: Node, depth: usize) -> Self {
        Row {
            node,
            depth,
            dimmed: false,
        }
    }
}

/// Which items are expanded, shared by every tree for the session
#[derive(Clone, Debug, Default)]
pub struct Expanded {
    nodes: HashSet<Node>,
    pub all_workspaces: bool,
    pub all_todos: bool,
}

impl Expanded {
    pub fn is_expanded(&self, node: Node) -> bool {
        match node {
            Node::Workspace(_) if self.all_workspaces => true,
            Node::Todo(_) if self.all_todos => true,
            _ => self.nodes.contains(&node),
        }
    }

    pub fn set(&mut self, node: Node, expanded: bool) {
        if expanded {
            self.nodes.insert(node);
        } else {
            self.nodes.remove(&node);
        }
    }

    /// Flips the item's own flag; like Python, "expand all" settings don't
    /// count, so with them on this only matters once they're turned off
    pub fn toggle(&mut self, node: Node) {
        if !self.nodes.remove(&node) {
            self.nodes.insert(node);
        }
    }

    /// Drops a removed item's state
    pub fn forget(&mut self, node: Node) {
        self.nodes.remove(&node);
    }

    /// Keeps only the items `keep` accepts (after a reload)
    pub fn retain(&mut self, keep: impl Fn(Node) -> bool) {
        self.nodes.retain(|&node| keep(node));
    }
}

/// Visible rows of the workspace tree
pub fn workspace_rows(store: &Store, expanded: &Expanded, expand_all: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut stack: Vec<(Id, usize)> = store
        .child_workspaces(store.root())
        .into_iter()
        .rev()
        .map(|id| (id, 0))
        .collect();

    while let Some((id, depth)) = stack.pop() {
        let node = Node::Workspace(id);
        rows.push(Row::new(node, depth));
        if expand_all || expanded.is_expanded(node) {
            for child in store.child_workspaces(id).into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }

    rows
}

/// Visible rows of one workspace's todo tree
pub fn todo_rows(store: &Store, workspace: Id, expanded: &Expanded, expand_all: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut stack: Vec<(Id, usize)> = store
        .workspace_todos(workspace)
        .into_iter()
        .rev()
        .map(|id| (id, 0))
        .collect();

    while let Some((id, depth)) = stack.pop() {
        let node = Node::Todo(id);
        rows.push(Row::new(node, depth));
        if expand_all || expanded.is_expanded(node) {
            for child in store.child_todos(id).into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }

    rows
}

/// Cursor, scroll position and search filter of one tree
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeState {
    pub cursor: Option<Node>,
    /// First visible row
    pub offset: usize,
    /// The search query; empty when there's no filter. Each tree keeps its
    /// own, like Python's per-tree `set_filter`.
    pub filter: String,
}

impl TreeState {
    pub fn index(&self, rows: &[Row]) -> Option<usize> {
        let cursor = self.cursor?;
        rows.iter().position(|r| r.node == cursor)
    }

    /// Keeps the cursor on an existing row (or nothing for an empty tree)
    pub fn fix(&mut self, rows: &[Row]) {
        if self.cursor.is_some() && self.index(rows).is_none() {
            self.cursor = rows.first().map(|r| r.node);
        }
    }

    /// Moves to the next row that isn't dimmed; stays put when there's none
    pub fn move_down(&mut self, rows: &[Row]) {
        let next = match self.index(rows) {
            Some(i) => rows.iter().enumerate().skip(i + 1).find(|(_, r)| !r.dimmed),
            None => rows.iter().enumerate().find(|(_, r)| !r.dimmed),
        };
        if let Some((_, row)) = next {
            self.cursor = Some(row.node);
        }
    }

    /// Moves to the previous row that isn't dimmed; stays put when there's none
    pub fn move_up(&mut self, rows: &[Row]) {
        let previous = match self.index(rows) {
            Some(i) => rows[..i].iter().rev().find(|r| !r.dimmed),
            // Like Textual's option list, moving up from nothing goes to the end
            None => rows.iter().rev().find(|r| !r.dimmed),
        };
        if let Some(row) = previous {
            self.cursor = Some(row.node);
        }
    }

    /// Leaves a row the search just dimmed for the next one that isn't,
    /// wrapping round to the top; stays when every row is dimmed
    ///
    /// Textual does this when the highlighted option gets disabled.
    pub fn leave_dimmed(&mut self, rows: &[Row]) {
        let Some(i) = self.index(rows) else {
            return;
        };
        if !rows[i].dimmed {
            return;
        }
        if let Some(row) = rows[i + 1..].iter().chain(&rows[..i]).find(|r| !r.dimmed) {
            self.cursor = Some(row.node);
        }
    }

    /// The first row that isn't dimmed
    pub fn go_to_top(&mut self, rows: &[Row]) {
        if let Some(row) = rows.iter().find(|r| !r.dimmed) {
            self.cursor = Some(row.node);
        }
    }

    /// The last row that isn't dimmed
    pub fn go_to_bottom(&mut self, rows: &[Row]) {
        if let Some(row) = rows.iter().rev().find(|r| !r.dimmed) {
            self.cursor = Some(row.node);
        }
    }

    /// Scrolls so the cursor stays inside a view `height` rows tall
    pub fn scroll_into_view(&mut self, rows: &[Row], height: usize) {
        if height == 0 {
            return;
        }
        if let Some(i) = self.index(rows) {
            if i < self.offset {
                self.offset = i;
            } else if i >= self.offset + height {
                self.offset = i + 1 - height;
            }
        }
        let max_offset = rows.len().saturating_sub(height);
        self.offset = self.offset.min(max_offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::TodoParent;

    fn sample() -> (Store, Id, Id, Id) {
        let mut store = Store::open_in_memory().unwrap();
        let work = store.add_workspace(None, "Work").unwrap();
        let sub = store.add_workspace(Some(work), "Sub").unwrap();
        let home = store.add_workspace(None, "Home").unwrap();
        (store, work, sub, home)
    }

    #[test]
    fn collapsed_workspaces_hide_their_children() {
        let (store, work, _, home) = sample();
        let rows = workspace_rows(&store, &Expanded::default(), false);
        let nodes: Vec<Node> = rows.iter().map(|r| r.node).collect();
        assert_eq!(nodes, [Node::Workspace(work), Node::Workspace(home)]);
    }

    #[test]
    fn expanded_workspaces_show_children_one_level_deeper() {
        let (store, work, sub, home) = sample();
        let mut expanded = Expanded::default();
        expanded.set(Node::Workspace(work), true);
        let rows = workspace_rows(&store, &expanded, false);
        assert_eq!(
            rows,
            [
                Row::new(Node::Workspace(work), 0),
                Row::new(Node::Workspace(sub), 1),
                Row::new(Node::Workspace(home), 0),
            ]
        );
    }

    #[test]
    fn todo_rows_follow_nesting() {
        let (mut store, work, _, _) = sample();
        let a = store.add_todo(TodoParent::Workspace(work), "a").unwrap();
        let b = store.add_todo(TodoParent::Todo(a), "b").unwrap();
        let rows = todo_rows(&store, work, &Expanded::default(), true);
        assert_eq!(rows[1], Row::new(Node::Todo(b), 1));
    }

    #[test]
    fn toggling_flips_only_the_items_own_flag() {
        let mut expanded = Expanded::default();
        let node = Node::Todo(1);
        expanded.toggle(node);
        assert!(expanded.is_expanded(node));
        expanded.toggle(node);
        assert!(!expanded.is_expanded(node));

        expanded.all_todos = true;
        expanded.toggle(node);
        expanded.all_todos = false;
        assert!(expanded.is_expanded(node));
        expanded.forget(node);
        assert!(!expanded.is_expanded(node));
    }

    #[test]
    fn cursor_moves_clamp_at_the_ends() {
        let (store, work, _, home) = sample();
        let rows = workspace_rows(&store, &Expanded::default(), false);
        let mut state = TreeState::default();

        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Workspace(work)));
        state.move_up(&rows);
        assert_eq!(state.cursor, Some(Node::Workspace(work)));
        state.go_to_bottom(&rows);
        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Workspace(home)));
    }

    #[test]
    fn moving_up_from_nothing_goes_to_the_last_row() {
        let (store, _, _, home) = sample();
        let rows = workspace_rows(&store, &Expanded::default(), false);
        let mut state = TreeState::default();
        state.move_up(&rows);
        assert_eq!(state.cursor, Some(Node::Workspace(home)));
    }

    #[test]
    fn scrolling_keeps_the_cursor_visible() {
        let rows: Vec<Row> = (0..10).map(|i| Row::new(Node::Todo(i), 0)).collect();
        let mut state = TreeState {
            cursor: Some(Node::Todo(7)),
            ..TreeState::default()
        };
        state.scroll_into_view(&rows, 3);
        assert_eq!(state.offset, 5);
        state.cursor = Some(Node::Todo(1));
        state.scroll_into_view(&rows, 3);
        assert_eq!(state.offset, 1);
    }

    #[test]
    fn the_cursor_skips_dimmed_rows() {
        let mut rows: Vec<Row> = (0..5).map(|i| Row::new(Node::Todo(i), 0)).collect();
        for i in [0, 2, 4] {
            rows[i].dimmed = true;
        }
        let mut state = TreeState::default();
        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));
        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(3)));
        // nothing below: stays (Textual would wrap around)
        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(3)));
        state.move_up(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));
        state.move_up(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));

        state.go_to_bottom(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(3)));
        state.go_to_top(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));

        // from a dimmed row, the next match in that direction
        state.cursor = Some(Node::Todo(2));
        state.move_up(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));

        // with every row dimmed the cursor stays where it is
        for row in &mut rows {
            row.dimmed = true;
        }
        state.go_to_top(&rows);
        state.move_down(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(1)));
    }

    #[test]
    fn a_dimmed_cursor_moves_to_the_next_match_wrapping_round() {
        let mut rows: Vec<Row> = (0..4).map(|i| Row::new(Node::Todo(i), 0)).collect();
        rows[1].dimmed = true;
        rows[2].dimmed = true;
        let mut state = TreeState {
            cursor: Some(Node::Todo(1)),
            ..TreeState::default()
        };
        state.leave_dimmed(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(3)));

        rows[3].dimmed = true;
        state.leave_dimmed(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(0)));

        // a row that matches keeps the cursor
        state.leave_dimmed(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(0)));

        rows[0].dimmed = true;
        state.leave_dimmed(&rows);
        assert_eq!(state.cursor, Some(Node::Todo(0)));
    }
}
