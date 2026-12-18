//! Figma node links written inside comment text.
//!
//! A comment or reply often says "see https://www.figma.com/design/KEY/Name?node-id=12-34".
//! [`extract_links`] finds every such URL, so `list_comments` can report the
//! linked nodes (resolved through the plugin, never through REST).

use once_cell::sync::Lazy;
use regex::Regex;

use super::parse::{normalize_node_id, parse_file_key, percent_decode};
use crate::schema::valid_node_id;

/// Anything that looks like a Figma URL. Stops at whitespace and brackets or
/// quotes that usually wrap a link in prose or markdown.
static URL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)https?://(?:[a-z0-9-]+\.)*figma\.com/[^\s<>()\[\]{}"'`]+"#)
        .expect("hard-coded regex")
});
static NODE_QUERY_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)[?&]node[-_]id=([^&#]+)").expect("hard-coded regex"));

/// A node link: which file, which node.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct NodeLink {
    pub file_key: String,
    /// Colon form, e.g. `2092:49761`.
    pub node_id: String,
}

impl NodeLink {
    /// Does this link point into `file_key`?
    pub fn is_in(&self, file_key: &str) -> bool {
        self.file_key == file_key
    }
}

/// Every Figma URL in `text` that carries a valid `node-id`, in order of
/// appearance, without duplicates. URLs without a node id, with a malformed one,
/// or without a file key are skipped.
pub fn extract_links(text: &str) -> Vec<NodeLink> {
    let mut out: Vec<NodeLink> = Vec::new();
    for m in URL_RE.find_iter(text) {
        // Sentence punctuation right after a link is not part of it.
        let url = m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?']);
        let Some(link) = parse_link(url) else {
            continue;
        };
        if !out.contains(&link) {
            out.push(link);
        }
    }
    out
}

fn parse_link(url: &str) -> Option<NodeLink> {
    let file_key = parse_file_key(url).ok()?;
    let caps = NODE_QUERY_RE.captures(url)?;
    // `node-id=2092-49761`, `2092:49761` and `2092%3A49761` are all in use.
    let node_id = normalize_node_id(&percent_decode(&caps[1]));
    valid_node_id(&node_id).then_some(NodeLink { file_key, node_id })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(key: &str, id: &str) -> NodeLink {
        NodeLink {
            file_key: key.into(),
            node_id: id.into(),
        }
    }

    #[test]
    fn design_url_with_hyphen_node_id() {
        let t = "see https://www.figma.com/design/AbC123/My-File?node-id=2092-49761&t=xyz-0 ok";
        assert_eq!(extract_links(t), vec![link("AbC123", "2092:49761")]);
    }

    #[test]
    fn legacy_file_url_and_other_path_kinds() {
        for kind in ["file", "design", "proto", "board", "slides"] {
            let t = format!("https://www.figma.com/{kind}/KEY9/Name?node-id=1-2");
            assert_eq!(extract_links(&t), vec![link("KEY9", "1:2")], "{kind}");
        }
    }

    #[test]
    fn colon_and_percent_encoded_node_ids() {
        let t = "a https://figma.com/design/K1/n?node-id=2092:49761 b \
                 https://figma.com/design/K2/n?node-id=2092%3A49761&t=1 c \
                 https://figma.com/design/K3/n?t=1&node_id=7-8#frag";
        assert_eq!(
            extract_links(t),
            vec![
                link("K1", "2092:49761"),
                link("K2", "2092:49761"),
                link("K3", "7:8")
            ]
        );
    }

    #[test]
    fn branch_urls_use_the_branch_key() {
        let t = "https://www.figma.com/design/MAIN/branch/BR1/Name?node-id=3-4";
        assert_eq!(extract_links(t), vec![link("BR1", "3:4")]);
    }

    #[test]
    fn instance_path_ids_are_kept() {
        let t = "https://www.figma.com/design/K/n?node-id=I44%3A9%3B44%3A3";
        assert_eq!(extract_links(t), vec![link("K", "I44:9;44:3")]);
    }

    #[test]
    fn punctuation_and_markdown_around_a_link() {
        let t = "Look at (https://www.figma.com/design/K/n?node-id=1-2). Also <https://www.figma.com/design/K/n?node-id=3-4>, \
                 [x](https://www.figma.com/design/K/n?node-id=5-6) and https://www.figma.com/design/K/n?node-id=7-8.";
        assert_eq!(
            extract_links(t),
            vec![
                link("K", "1:2"),
                link("K", "3:4"),
                link("K", "5:6"),
                link("K", "7:8")
            ]
        );
    }

    #[test]
    fn duplicates_collapse_and_order_is_kept() {
        let t = "https://figma.com/design/K/n?node-id=1-2 https://figma.com/design/K/n?node-id=3-4 https://figma.com/design/K/n?node-id=1:2";
        assert_eq!(extract_links(t), vec![link("K", "1:2"), link("K", "3:4")]);
    }

    #[test]
    fn urls_without_a_usable_node_id_are_skipped() {
        for t in [
            "https://www.figma.com/design/K/Name",
            "https://www.figma.com/design/K/Name?node-id=",
            "https://www.figma.com/design/K/Name?node-id=abc",
            "https://www.figma.com/design/K/Name?node-id=1-2-3",
            "https://www.figma.com/files/team/123",
            "https://example.com/design/K/n?node-id=1-2",
            "figma.com/design/K/n?node-id=1-2",
            "no links here",
            "",
        ] {
            assert!(extract_links(t).is_empty(), "{t}");
        }
    }

    #[test]
    fn same_file_check() {
        let l = link("K", "1:2");
        assert!(l.is_in("K"));
        assert!(!l.is_in("OTHER"));
    }
}
