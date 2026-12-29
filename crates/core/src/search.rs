//! Finds files and folders by a part of their name.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::tree::{NodeId, Tree};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResult {
    /// The largest matches, largest first.
    pub hits: Vec<NodeId>,
    /// Number of all matches.
    pub total: u64,
}

/// Looks for `text` in all names, ignoring case and spaces around it. The scanned folder itself
/// is not a match.
pub fn search(tree: &Tree, text: &str, limit: usize) -> SearchResult {
    let wanted: Vec<u16> = text.trim().encode_utf16().map(fold).collect();
    let Some((&first, rest)) = wanted.split_first() else {
        return SearchResult::default();
    };
    let mut total = 0;
    // Smallest on top, so that it can be replaced by something larger.
    let mut largest = BinaryHeap::with_capacity(limit + 1);
    for id in tree.nodes().skip(1) {
        let name = tree.name_units(id);
        let starts = 0..(name.len() + 1).saturating_sub(wanted.len());
        let found = starts.into_iter().any(|i| {
            fold(name[i]) == first
                && rest
                    .iter()
                    .zip(&name[i + 1..])
                    .all(|(&want, &unit)| fold(unit) == want)
        });
        if found && !tree.is_removed(id) {
            total += 1;
            largest.push((Reverse(tree.allocated(id)), id));
            if largest.len() > limit {
                largest.pop();
            }
        }
    }
    SearchResult {
        hits: largest
            .into_sorted_vec()
            .into_iter()
            .map(|(_, id)| id)
            .collect(),
        total,
    }
}

/// Lower case of a UTF-16 unit. Units outside of the basic plane stay as they are.
fn fold(unit: u16) -> u16 {
    if unit < 128 {
        return u16::from((unit as u8).to_ascii_lowercase());
    }
    let Some(c) = char::from_u32(unit.into()) else {
        return unit;
    };
    let mut lower = c.to_lowercase();
    match (
        lower.next().map(|c| u16::try_from(u32::from(c))),
        lower.next(),
    ) {
        (Some(Ok(lower)), None) => lower,
        _ => unit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::{DirBatch, EntryKind};

    fn sample() -> Tree {
        use EntryKind::*;
        let mut tree = Tree::new(std::path::Path::new("root film"));
        let mut insert = |dir, entries: &[(&str, EntryKind, u64)]| {
            let mut batch = DirBatch::new();
            for &(name, kind, bytes) in entries {
                let name: Vec<u16> = name.encode_utf16().collect();
                batch.push(&name, kind, bytes, bytes, 0);
            }
            tree.insert(dir, &batch);
        };
        insert(
            Tree::ROOT,
            &[
                ("Filme", Dir, 0),
                ("ÜBUNG.txt", File, 5),
                ("b.film", File, 10),
                ("link film", Link, 0),
            ],
        );
        let films = NodeId::first_child_of_root();
        insert(films, &[("Urlaubsfilm.MP4", File, 300), ("a", File, 1)]);
        tree
    }

    impl NodeId {
        fn first_child_of_root() -> NodeId {
            let mut tree = Tree::new(std::path::Path::new("x"));
            let mut batch = DirBatch::new();
            batch.push(&[65], EntryKind::Dir, 0, 0, 0);
            tree.insert(Tree::ROOT, &batch);
            tree.children(Tree::ROOT).next().unwrap()
        }
    }

    fn names(tree: &Tree, text: &str, limit: usize) -> (Vec<String>, u64) {
        let result = search(tree, text, limit);
        let name = |&id: &NodeId| tree.name(id).into_string().unwrap();
        (result.hits.iter().map(name).collect(), result.total)
    }

    #[test]
    fn finds_parts_of_names_largest_first() {
        let tree = sample();
        let (hits, total) = names(&tree, "film", 10);
        assert_eq!(hits, ["Filme", "Urlaubsfilm.MP4", "b.film", "link film"]);
        assert_eq!(total, 4);
    }

    #[test]
    fn limit_keeps_the_largest_and_counts_all() {
        let (hits, total) = names(&sample(), "film", 2);
        assert_eq!(hits, ["Filme", "Urlaubsfilm.MP4"]);
        assert_eq!(total, 4);
        assert_eq!(names(&sample(), "film", 0), (vec![], 4));
    }

    #[test]
    fn case_does_not_matter_even_for_umlauts() {
        for text in ["übung", "ÜBUNG", "Übung.TXT"] {
            assert_eq!(names(&sample(), text, 5).0, ["ÜBUNG.txt"], "{text}");
        }
    }

    #[test]
    fn empty_text_finds_nothing() {
        for text in ["", "   "] {
            assert_eq!(names(&sample(), text, 5), (vec![], 0));
        }
        assert_eq!(names(&sample(), " mp4 ", 5).1, 1);
    }

    #[test]
    fn removed_files_are_not_found() {
        let mut tree = sample();
        tree.remove(NodeId::first_child_of_root());
        assert_eq!(names(&tree, "film", 9).0, ["b.film", "link film"]);
    }

    #[test]
    fn overlapping_starts_are_found() {
        let mut tree = Tree::new(std::path::Path::new("x"));
        let mut batch = DirBatch::new();
        batch.push(
            &"aaab".encode_utf16().collect::<Vec<_>>(),
            EntryKind::File,
            1,
            1,
            0,
        );
        tree.insert(Tree::ROOT, &batch);
        assert_eq!(names(&tree, "aab", 5).1, 1);
        assert_eq!(names(&tree, "aaabc", 5).1, 0);
    }
}
