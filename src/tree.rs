//! Tree navigation shared by the workspace and todo panes
//!
//! A pane shows a flattened list of its visible items. The cursor is tracked by
//! item id, so it survives reloads and reordering.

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

/// A visible row: the item and how deep it is nested
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub node: Node,
    pub depth: usize,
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
        rows.push(Row { node, depth });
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
        rows.push(Row { node, depth });
        if expand_all || expanded.is_expanded(node) {
            for child in store.child_todos(id).into_iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }

    rows
}

/// Cursor and scroll position of one tree
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TreeState {
    pub cursor: Option<Node>,
    /// First visible row
    pub offset: usize,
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

    pub fn move_down(&mut self, rows: &[Row]) {
        let next = match self.index(rows) {
            Some(i) => (i + 1).min(rows.len().saturating_sub(1)),
            None => 0,
        };
        self.cursor = rows.get(next).map(|r| r.node);
    }

    pub fn move_up(&mut self, rows: &[Row]) {
        let next = match self.index(rows) {
            Some(i) => i.saturating_sub(1),
            // Like Textual's option list, moving up from nothing goes to the end
            None => rows.len().saturating_sub(1),
        };
        self.cursor = rows.get(next).map(|r| r.node);
    }

    pub fn go_to_top(&mut self, rows: &[Row]) {
        self.cursor = rows.first().map(|r| r.node);
    }

    pub fn go_to_bottom(&mut self, rows: &[Row]) {
        self.cursor = rows.last().map(|r| r.node);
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
                Row {
                    node: Node::Workspace(work),
                    depth: 0
                },
                Row {
                    node: Node::Workspace(sub),
                    depth: 1
                },
                Row {
                    node: Node::Workspace(home),
                    depth: 0
                },
            ]
        );
    }

    #[test]
    fn todo_rows_follow_nesting() {
        let (mut store, work, _, _) = sample();
        let a = store.add_todo(TodoParent::Workspace(work), "a").unwrap();
        let b = store.add_todo(TodoParent::Todo(a), "b").unwrap();
        let rows = todo_rows(&store, work, &Expanded::default(), true);
        assert_eq!(
            rows[1],
            Row {
                node: Node::Todo(b),
                depth: 1
            }
        );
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
        let rows: Vec<Row> = (0..10)
            .map(|i| Row {
                node: Node::Todo(i),
                depth: 0,
            })
            .collect();
        let mut state = TreeState {
            cursor: Some(Node::Todo(7)),
            offset: 0,
        };
        state.scroll_into_view(&rows, 3);
        assert_eq!(state.offset, 5);
        state.cursor = Some(Node::Todo(1));
        state.scroll_into_view(&rows, 3);
        assert_eq!(state.offset, 1);
    }
}
