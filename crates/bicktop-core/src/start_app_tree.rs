//! Pure Start Menu left-side app mapping tree model, grouping, and row layout.

use std::collections::HashSet;

use crate::collation::list_group_for_text;
use crate::tile_board::TileSourceKind;

pub const START_APP_GROUP_HEADER_HEIGHT_DIP: f32 = 32.0;
pub const START_APP_FOLDER_HEIGHT_DIP: f32 = 38.0;
pub const START_APP_ITEM_HEIGHT_DIP: f32 = 38.0;
pub const START_APP_RECENT_ITEM_HEIGHT_DIP: f32 = 46.0;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartAppItem {
    pub title: String,
    pub target: String,
    pub kind: TileSourceKind,
    pub is_recent: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartAppNode {
    App(StartAppItem),
    Folder {
        name: String,
        children: Vec<StartAppItem>,
    },
}

impl StartAppNode {
    #[must_use]
    pub fn sort_name(&self) -> &str {
        match self {
            Self::App(item) => &item.title,
            Self::Folder { name, .. } => name,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartAppGroup {
    pub letter: char,
    pub nodes: Vec<StartAppNode>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StartAppRowKind {
    GroupHeader {
        letter: char,
    },
    Folder {
        key: String,
        name: String,
        expanded: bool,
        child_count: usize,
    },
    App {
        item: StartAppItem,
        indented: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartAppRow {
    pub y_dip: f32,
    pub height_dip: f32,
    pub kind: StartAppRowKind,
}

/// Groups Start Menu apps and folders by `#` / `A`..`Z` (Pinyin-aware) and sorts
/// entries case-insensitively within each group.
#[must_use]
pub fn build_start_app_tree(nodes: Vec<StartAppNode>) -> Vec<StartAppGroup> {
    let mut buckets: std::collections::BTreeMap<char, Vec<StartAppNode>> =
        std::collections::BTreeMap::new();
    for mut node in nodes {
        if let StartAppNode::Folder { children, .. } = &mut node {
            if children.is_empty() {
                continue;
            }
            children.sort_by_key(|a| a.title.to_lowercase());
        }
        let letter = list_group_for_text(node.sort_name())
            .chars()
            .next()
            .unwrap_or('#');
        buckets.entry(letter).or_default().push(node);
    }

    let mut groups: Vec<StartAppGroup> = buckets
        .into_iter()
        .map(|(letter, mut group_nodes)| {
            group_nodes.sort_by_key(|a| a.sort_name().to_lowercase());
            StartAppGroup {
                letter,
                nodes: group_nodes,
            }
        })
        .collect();
    groups.sort_by_key(|g| {
        if g.letter == '#' {
            (0u8, ' ')
        } else {
            (1u8, g.letter)
        }
    });
    groups
}

/// Flattens grouped Start Menu nodes into positioned DIP rows for rendering and
/// hit testing, returning `(rows, total_content_height_dip)`.
#[must_use]
pub fn flatten_start_app_tree(
    groups: &[StartAppGroup],
    expanded_folders: &HashSet<String>,
) -> (Vec<StartAppRow>, f32) {
    let mut rows = Vec::new();
    let mut y = 8.0_f32;
    for group in groups {
        rows.push(StartAppRow {
            y_dip: y,
            height_dip: START_APP_GROUP_HEADER_HEIGHT_DIP,
            kind: StartAppRowKind::GroupHeader {
                letter: group.letter,
            },
        });
        y += START_APP_GROUP_HEADER_HEIGHT_DIP;
        for node in &group.nodes {
            match node {
                StartAppNode::Folder { name, children } => {
                    let key = name.to_lowercase();
                    let expanded = expanded_folders.contains(&key);
                    rows.push(StartAppRow {
                        y_dip: y,
                        height_dip: START_APP_FOLDER_HEIGHT_DIP,
                        kind: StartAppRowKind::Folder {
                            key,
                            name: name.clone(),
                            expanded,
                            child_count: children.len(),
                        },
                    });
                    y += START_APP_FOLDER_HEIGHT_DIP;
                    if expanded {
                        for child in children {
                            let h = if child.is_recent {
                                START_APP_RECENT_ITEM_HEIGHT_DIP
                            } else {
                                START_APP_ITEM_HEIGHT_DIP
                            };
                            rows.push(StartAppRow {
                                y_dip: y,
                                height_dip: h,
                                kind: StartAppRowKind::App {
                                    item: child.clone(),
                                    indented: true,
                                },
                            });
                            y += h;
                        }
                    }
                }
                StartAppNode::App(item) => {
                    let h = if item.is_recent {
                        START_APP_RECENT_ITEM_HEIGHT_DIP
                    } else {
                        START_APP_ITEM_HEIGHT_DIP
                    };
                    rows.push(StartAppRow {
                        y_dip: y,
                        height_dip: h,
                        kind: StartAppRowKind::App {
                            item: item.clone(),
                            indented: false,
                        },
                    });
                    y += h;
                }
            }
        }
    }
    (rows, y + 12.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(title: &str, is_recent: bool) -> StartAppItem {
        StartAppItem {
            title: title.to_owned(),
            target: format!("C:\\Apps\\{title}.lnk"),
            kind: TileSourceKind::Application,
            is_recent,
        }
    }

    #[test]
    fn groups_hash_and_alphabetical_and_pinyin_correctly() {
        let tree = build_start_app_tree(vec![
            StartAppNode::App(app("7-Zip", false)),
            StartAppNode::App(app("Blender", false)),
            StartAppNode::App(app("Access", false)),
            StartAppNode::Folder {
                name: "百度网盘".to_owned(),
                children: vec![app("卸载", false), app("百度网盘", false)],
            },
        ]);
        let letters: Vec<char> = tree.iter().map(|g| g.letter).collect();
        assert_eq!(letters, vec!['#', 'A', 'B']);
        assert_eq!(tree[2].nodes.len(), 2);
    }

    #[test]
    fn flatten_handles_folder_expand_and_recent_height() {
        let tree = build_start_app_tree(vec![
            StartAppNode::App(app("Argus", true)),
            StartAppNode::Folder {
                name: "EA".to_owned(),
                children: vec![app("EA Desktop", false)],
            },
        ]);
        let mut expanded = HashSet::new();
        let (collapsed_rows, collapsed_h) = flatten_start_app_tree(&tree, &expanded);
        assert_eq!(collapsed_rows.len(), 4); // A, Argus, E, EA
        assert_eq!(
            collapsed_rows[1].height_dip,
            START_APP_RECENT_ITEM_HEIGHT_DIP
        );

        expanded.insert("ea".to_owned());
        let (expanded_rows, expanded_h) = flatten_start_app_tree(&tree, &expanded);
        assert_eq!(expanded_rows.len(), 5);
        assert!(expanded_h > collapsed_h);
        assert!(matches!(
            expanded_rows[4].kind,
            StartAppRowKind::App { indented: true, .. }
        ));
    }
}
