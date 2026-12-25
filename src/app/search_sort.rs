//! The search bar (`/`) and the sort bar (`<ctrl+s>`)
//!
//! Search filters the focused tree live as the query is typed: `enter` keeps
//! the filter, `escape` clears it (so does `escape` later in NORMAL mode).
//! Sort offers `reverse` and the item's sortable fields; `enter` saves the
//! new order of the highlighted item's siblings.

use super::tree_actions::NO_ITEM;
use super::{App, BarOverlay, Mode};
use crate::input::Input;
use crate::notify::Level;
use crate::store::{SortKey, TODO_SORT_KEYS, WORKSPACE_SORT_KEYS};
use crate::tree::Node;

/// The sort bar's state: which item's siblings, the options, the selection
#[derive(Clone, Debug, PartialEq)]
pub struct SortBar {
    pub node: Node,
    pub options: Vec<SortKey>,
    pub selected: usize,
}

impl SortBar {
    pub fn new(node: Node) -> Self {
        let options = match node {
            Node::Workspace(_) => WORKSPACE_SORT_KEYS.to_vec(),
            Node::Todo(_) => TODO_SORT_KEYS.to_vec(),
        };
        SortBar {
            node,
            options,
            selected: 0,
        }
    }
}

impl App {
    /// `/`: opens the search bar for the focused tree
    pub(super) fn start_search(&mut self) -> Result<(), String> {
        // Python needs a highlighted item even though search doesn't use it
        self.focused_node().ok_or(NO_ITEM)?;
        let Some(tree) = self.focused_tree() else {
            return Ok(());
        };
        self.overlay = Some(BarOverlay::Search {
            input: Input::default(),
            tree,
        });
        self.mode = Mode::Search;
        Ok(())
    }

    /// A key in SEARCH mode
    pub(super) fn search_key(&mut self, key: &str) {
        let Some(BarOverlay::Search { input, tree }) = &mut self.overlay else {
            self.mode = Mode::Normal;
            return;
        };
        match key {
            "enter" => {
                self.overlay = None;
                self.mode = Mode::Normal;
            }
            "escape" => {
                let tree = *tree;
                self.tree_state(tree).filter.clear();
                self.overlay = None;
                self.mode = Mode::Normal;
            }
            _ => {
                input.keypress(key);
                self.apply_search();
            }
        }
    }

    /// Filters the searched tree by the query typed so far
    ///
    /// A cursor on a row that stops matching moves to the next match, as
    /// Textual moves off an option that gets disabled.
    pub(super) fn apply_search(&mut self) {
        if let Some(BarOverlay::Search { input, tree }) = &self.overlay {
            let (query, tree) = (input.value(), *tree);
            self.tree_state(tree).filter = query;
            let rows = self.tree_rows(tree);
            self.tree_state(tree).leave_dimmed(&rows);
        }
    }

    /// Clears the focused tree's search filter
    pub(super) fn clear_search(&mut self) {
        if let Some(tree) = self.focused_tree() {
            self.tree_state(tree).filter.clear();
        }
    }

    /// `<ctrl+s>`: opens the sort bar for the highlighted item's siblings
    pub(super) fn start_sort(&mut self) -> Result<(), String> {
        let node = self.focused_node().ok_or(NO_ITEM)?;
        self.overlay = Some(BarOverlay::Sort(SortBar::new(node)));
        self.mode = Mode::Sort;
        Ok(())
    }

    /// A key in SORT mode: left/right choose, enter sorts, escape cancels
    pub(super) fn sort_key(&mut self, key: &str) {
        let Some(BarOverlay::Sort(bar)) = &mut self.overlay else {
            self.mode = Mode::Normal;
            return;
        };
        match key {
            "left" => bar.selected = bar.selected.saturating_sub(1),
            "right" => bar.selected = (bar.selected + 1).min(bar.options.len() - 1),
            "escape" | "enter" => {
                let (node, choice) = (bar.node, bar.options[bar.selected]);
                self.overlay = None;
                self.mode = Mode::Normal;
                if key == "enter"
                    && let Err(message) = self.sort(node, choice)
                {
                    self.notify(Level::Error, message);
                }
            }
            _ => {}
        }
    }

    /// Sorts an item's siblings, saving their new order
    pub fn sort(&mut self, node: Node, key: SortKey) -> Result<(), String> {
        match node {
            Node::Workspace(id) => self.store.sort_workspace_siblings(id, key),
            Node::Todo(id) => self.store.sort_todo_siblings(id, key),
        }
        .map_err(|e| e.to_string())
    }
}
