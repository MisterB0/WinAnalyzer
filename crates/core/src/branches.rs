//! The "tree" view: folders as branches that consist of nothing but their files.

use crate::scene::{Scene, ViewOptions};
use crate::tree::{NodeId, Tree};

/// Lays out `focus`, which must be a directory, and hints at the rest of the tree.
pub fn layout_tree(tree: &Tree, focus: NodeId, options: &ViewOptions) -> Scene {
    crate::boxes::layout_boxes(tree, focus, options)
}
