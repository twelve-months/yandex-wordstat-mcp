// Copyright (c) 2026 twelve-months
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

//! Region tree indexing, fast Russian `ё/е` lookup, and hierarchy filtering.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::types::RegionNode;

/// Normalized region record stored in [`RegionIndex`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegionRecord {
    /// Yandex region ID (e.g. `"213"`).
    pub id: String,
    /// Display name (e.g. `"Москва"`).
    pub label: String,
    /// Parent region ID when nested.
    pub parent_id: Option<String>,
    /// Full ancestor path including this region.
    pub path: Vec<String>,
    /// Depth in the region tree (1-based).
    pub depth: usize,
}

/// Match quality tier used for ranking [`RegionIndex::find`] results.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum MatchType {
    /// Exact match after casefolding and `ё -> е` normalization.
    Exact,
    /// Region name starts with query.
    Prefix,
    /// Region name contains query substring.
    ContainsName,
    /// Ancestor path contains query substring.
    ContainsPath,
}

/// Single ranked match returned by [`RegionIndex::find`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RegionMatch {
    /// Region ID.
    pub id: String,
    /// Region display name.
    pub label: String,
    /// Ancestor hierarchy path.
    pub path: Vec<String>,
    /// Match tier.
    pub match_type: MatchType,
}

/// Fast in-memory index built from `/v2/wordstat/getRegionsTree`.
#[derive(Debug, Clone, Default)]
pub struct RegionIndex {
    by_id: HashMap<String, RegionRecord>,
    by_name: HashMap<String, Vec<String>>,
    ordered_ids: Vec<String>,
}

impl RegionIndex {
    /// Indexes all nodes of a Wordstat region tree.
    #[must_use]
    pub fn from_tree(nodes: &[RegionNode]) -> Self {
        let mut index = Self::default();
        visit_nodes(nodes, None, &[], &mut index);
        index
    }

    /// Number of indexed regions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    /// Returns true if the index contains no regions.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// Resolves region display label by ID.
    #[must_use]
    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(|r| r.label.as_str())
    }

    /// Resolves full hierarchy path by ID.
    #[must_use]
    pub fn path_of(&self, id: &str) -> Option<&[String]> {
        self.by_id.get(id).map(|r| r.path.as_slice())
    }

    /// Looks up a region record by ID.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&RegionRecord> {
        self.by_id.get(id)
    }

    /// Finds regions matching `query` (case-insensitive, `ё -> е` normalized), ranked by relevance.
    #[must_use]
    pub fn find(&self, query: &str, limit: usize) -> Vec<RegionMatch> {
        if limit == 0 {
            return Vec::new();
        }
        let keys = lookup_keys(query);
        let Some(primary) = keys.first() else {
            return Vec::new();
        };
        let yo_query = keys.get(1).unwrap_or(primary);

        let mut matches = Vec::new();
        let mut seen = HashSet::new();

        for key in &keys {
            if let Some(ids) = self.by_name.get(key) {
                for id in ids {
                    if push_match(
                        &self.by_id,
                        id,
                        MatchType::Exact,
                        &mut seen,
                        &mut matches,
                        limit,
                    ) {
                        return matches;
                    }
                }
            }
        }

        // Ranked candidates: (MatchType, depth, lowercase_label, id)
        let mut candidates: BTreeSet<(MatchType, usize, String, String)> = BTreeSet::new();
        for id in &self.ordered_ids {
            if seen.contains(id) {
                continue;
            }
            let Some(rec) = self.by_id.get(id) else {
                continue;
            };
            let name_keys = lookup_keys(&rec.label);
            let path_norm = normalize_name(&rec.path.join(" "));
            let path_yo = path_norm.replace('ё', "е");

            let tier = if name_keys
                .iter()
                .any(|k| k.starts_with(primary) || k.starts_with(yo_query))
            {
                Some(MatchType::Prefix)
            } else if name_keys
                .iter()
                .any(|k| k.contains(primary) || k.contains(yo_query))
            {
                Some(MatchType::ContainsName)
            } else if path_norm.contains(primary) || path_yo.contains(yo_query) {
                Some(MatchType::ContainsPath)
            } else {
                None
            };

            if let Some(t) = tier {
                let sort_label = name_keys
                    .first()
                    .cloned()
                    .unwrap_or_else(|| rec.label.to_lowercase());
                candidates.insert((t, rec.depth, sort_label, rec.id.clone()));
            }
        }

        for (tier, _, _, id) in candidates {
            if push_match(&self.by_id, &id, tier, &mut seen, &mut matches, limit) {
                break;
            }
        }

        matches
    }
}

fn push_match(
    by_id: &HashMap<String, RegionRecord>,
    id: &str,
    match_type: MatchType,
    seen: &mut HashSet<String>,
    out: &mut Vec<RegionMatch>,
    limit: usize,
) -> bool {
    if out.len() >= limit {
        return true;
    }
    if seen.insert(id.to_owned())
        && let Some(rec) = by_id.get(id)
    {
        out.push(RegionMatch {
            id: rec.id.clone(),
            label: rec.label.clone(),
            path: rec.path.clone(),
            match_type,
        });
    }
    out.len() >= limit
}

fn visit_nodes(
    nodes: &[RegionNode],
    parent_id: Option<&str>,
    prefix: &[String],
    index: &mut RegionIndex,
) {
    for node in nodes {
        let label = node.label.trim().to_owned();
        let id = node.id.trim().to_owned();
        if id.is_empty() || label.is_empty() {
            visit_nodes(&node.children, parent_id, prefix, index);
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(label.clone());
        let depth = path.len();

        for key in lookup_keys(&label) {
            let list = index.by_name.entry(key).or_default();
            if !list.contains(&id) {
                list.push(id.clone());
            }
        }
        if !index.by_id.contains_key(&id) {
            index.ordered_ids.push(id.clone());
        }
        index.by_id.insert(
            id.clone(),
            RegionRecord {
                id: id.clone(),
                label,
                parent_id: parent_id.map(str::to_owned),
                path: path.clone(),
                depth,
            },
        );
        visit_nodes(&node.children, Some(&id), &path, index);
    }
}

/// Normalizes whitespace and case for region name matching.
#[must_use]
pub fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Produces exact lookup keys including `ё -> е` normalization.
#[must_use]
pub fn lookup_keys(value: &str) -> Vec<String> {
    let norm = normalize_name(value);
    if norm.is_empty() {
        return Vec::new();
    }
    let mut keys = vec![norm.clone()];
    let yo = norm.replace('ё', "е");
    if yo != norm {
        keys.push(yo);
    }
    keys
}

/// Returns a tree trimmed to `max_depth` levels (1-based).
#[must_use]
pub fn trim_tree(nodes: &[RegionNode], max_depth: usize) -> Vec<RegionNode> {
    if max_depth == 0 {
        return Vec::new();
    }
    nodes
        .iter()
        .map(|n| RegionNode {
            id: n.id.clone(),
            label: n.label.clone(),
            children: if max_depth > 1 {
                trim_tree(&n.children, max_depth - 1)
            } else {
                Vec::new()
            },
        })
        .collect()
}

/// Searches the region tree for a node with matching ID.
#[must_use]
pub fn find_node<'a>(nodes: &'a [RegionNode], id: &str) -> Option<&'a RegionNode> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find_node(&node.children, id) {
            return Some(found);
        }
    }
    None
}

/// Returns the target region (with empty children) and its trimmed descendants.
#[must_use]
pub fn children_of(
    nodes: &[RegionNode],
    id: &str,
    max_depth: usize,
) -> Option<(RegionNode, Vec<RegionNode>)> {
    let target = find_node(nodes, id)?;
    let summary = RegionNode {
        id: target.id.clone(),
        label: target.label.clone(),
        children: Vec::new(),
    };
    let children = trim_tree(&target.children, max_depth);
    Some((summary, children))
}

/// Collects `root_ids` and all of their descendant IDs in the region tree.
#[must_use]
pub fn descendant_ids(nodes: &[RegionNode], root_ids: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    for root in root_ids {
        if let Some(node) = find_node(nodes, root) {
            collect_subtree_ids(node, &mut set);
        } else {
            set.insert(root.clone());
        }
    }
    set
}

fn collect_subtree_ids(node: &RegionNode, out: &mut HashSet<String>) {
    out.insert(node.id.clone());
    for child in &node.children {
        collect_subtree_ids(child, out);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample_tree() -> Vec<RegionNode> {
        vec![RegionNode {
            id: "225".into(),
            label: "Россия".into(),
            children: vec![
                RegionNode {
                    id: "3".into(),
                    label: "Центр".into(),
                    children: vec![RegionNode {
                        id: "1".into(),
                        label: "Москва и область".into(),
                        children: vec![
                            RegionNode {
                                id: "213".into(),
                                label: "Москва".into(),
                                children: vec![],
                            },
                            RegionNode {
                                id: "20728".into(),
                                label: "Королёв".into(),
                                children: vec![],
                            },
                        ],
                    }],
                },
                RegionNode {
                    id: "17".into(),
                    label: "Северо-Запад".into(),
                    children: vec![RegionNode {
                        id: "2".into(),
                        label: "Санкт-Петербург".into(),
                        children: vec![],
                    }],
                },
            ],
        }]
    }

    #[test]
    fn finds_exact_prefix_substring_and_yo_normalized_regions() {
        let tree = sample_tree();
        let idx = RegionIndex::from_tree(&tree);
        assert_eq!(idx.len(), 7);
        assert_eq!(idx.name_of("213"), Some("Москва"));
        assert_eq!(
            idx.path_of("213"),
            Some(
                [
                    "Россия".to_owned(),
                    "Центр".to_owned(),
                    "Москва и область".to_owned(),
                    "Москва".to_owned()
                ]
                .as_slice()
            )
        );

        let moscow = idx.find("москва", 5);
        assert_eq!(moscow[0].id, "213");
        assert_eq!(moscow[0].match_type, MatchType::Exact);
        assert_eq!(moscow[1].id, "1");
        assert_eq!(moscow[1].match_type, MatchType::Prefix);

        let korolev = idx.find("королев", 5);
        assert_eq!(korolev[0].id, "20728");
        assert_eq!(korolev[0].match_type, MatchType::Exact);

        let path_match = idx.find("северо-запад", 5);
        assert_eq!(path_match[0].id, "17");
        assert_eq!(path_match[1].id, "2");
        assert_eq!(path_match[1].match_type, MatchType::ContainsPath);
    }

    #[test]
    fn trims_tree_and_extracts_descendants() {
        let tree = sample_tree();
        let trimmed = trim_tree(&tree, 2);
        assert_eq!(trimmed[0].children.len(), 2);
        assert!(trimmed[0].children[0].children.is_empty());

        let (parent, children) = children_of(&tree, "1", 1).expect("moscow obl");
        assert_eq!(parent.label, "Москва и область");
        assert_eq!(children.len(), 2);

        let desc = descendant_ids(&tree, &["3".to_owned(), "999".to_owned()]);
        assert!(desc.contains("3"));
        assert!(desc.contains("1"));
        assert!(desc.contains("213"));
        assert!(desc.contains("20728"));
        assert!(desc.contains("999"));
        assert!(!desc.contains("2"));

        assert!(!idx_empty_check(&tree));
        assert!(trim_tree(&tree, 0).is_empty());
        assert!(RegionIndex::from_tree(&tree).find("москва", 0).is_empty());
        assert!(RegionIndex::from_tree(&tree).find("   ", 5).is_empty());
    }

    fn idx_empty_check(tree: &[RegionNode]) -> bool {
        let mut nodes = tree.to_vec();
        nodes.push(RegionNode {
            id: String::new(),
            label: "Пустой".into(),
            children: vec![],
        });
        RegionIndex::from_tree(&nodes).is_empty()
    }
}
