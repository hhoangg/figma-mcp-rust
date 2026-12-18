//! The comment tools' view of the Figma plugin.
//!
//! `list_comments` and `get_comment_image` never read the document through the
//! REST file, nodes or images endpoints (Tier 1, rate limited). Layer names,
//! ancestry, annotations and renders come from the plugin over the bridge, which
//! has no rate limit. [`PluginApi`] is that bridge as the tools see it, so tests
//! can swap in a fake; [`NodePlugin`] is the real one and reaches the plugin the
//! same way the generic pipeline does (the leader's bridge, or the leader's
//! `/rpc` from a follower).

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::model::inline;
use crate::error::BridgeError;
use crate::node::Node;

/// Plugin command that describes nodes (name, type, ancestors) and canvas points.
pub const GET_COMMENT_NODES: &str = "get_comment_nodes";

/// Why a plugin call did not produce data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginError {
    /// No plugin connected to the leader.
    NotConnected,
    /// Anything else: plugin error text, timeout, transport failure.
    Failed(String),
}

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PluginError::NotConnected => f.write_str("the Figma plugin is not connected"),
            PluginError::Failed(m) => f.write_str(m),
        }
    }
}

/// The plugin bridge as the comment tools use it.
// async_trait boxes the future (already must_use) and `Result` is must_use too.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait PluginApi: Send + Sync {
    async fn call(
        &self,
        tool: &str,
        node_ids: Vec<String>,
        params: Map<String, Value>,
    ) -> Result<Value, PluginError>;
}

/// The real thing: [`Node::send`], which works from a leader and from a follower.
pub struct NodePlugin(pub Arc<Node>);

#[async_trait]
impl PluginApi for NodePlugin {
    async fn call(
        &self,
        tool: &str,
        node_ids: Vec<String>,
        params: Map<String, Value>,
    ) -> Result<Value, PluginError> {
        match self.0.send(tool, node_ids, params).await {
            Ok(resp) if resp.error.is_empty() => Ok(resp.data.unwrap_or(Value::Null)),
            Ok(resp) => Err(classify(&resp.error)),
            Err(BridgeError::NotConnected) => Err(PluginError::NotConnected),
            Err(e) => Err(classify(&e.to_string())),
        }
    }
}

/// A follower only sees the leader's error text, so recognise "not connected" there too.
fn classify(error: &str) -> PluginError {
    if error.trim() == BridgeError::NotConnected.to_string() {
        PluginError::NotConnected
    } else {
        PluginError::Failed(error.to_string())
    }
}

/// One node as the plugin describes it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginNode {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub found: bool,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub r#type: String,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub page_name: Option<String>,
    /// Parent ids, nearest first, stopping before the page.
    #[serde(default)]
    pub ancestors: Vec<String>,
}

impl PluginNode {
    /// Is this node `frame` itself or inside it? A page counts as a frame: a
    /// URL with the page's node-id scopes to everything on that page.
    pub fn is_within(&self, frame: &str) -> bool {
        self.id == frame
            || self.ancestors.iter().any(|a| a == frame)
            || self.page_id.as_deref() == Some(frame)
    }
}

/// A canvas point and the top-level layer under it, if any.
#[derive(Debug, Clone, Deserialize)]
pub struct PointHit {
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub node: Option<PluginNode>,
}

/// Answer of `get_comment_nodes`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentNodes {
    #[serde(default)]
    pub file_name: String,
    /// `None` when Figma withholds it from this plugin (the usual case).
    #[serde(default)]
    pub file_key: Option<String>,
    #[serde(default)]
    pub current_page_name: String,
    #[serde(default)]
    pub nodes: Vec<PluginNode>,
    #[serde(default)]
    pub scope: Option<PluginNode>,
    #[serde(default)]
    pub points: Vec<PointHit>,
}

impl CommentNodes {
    /// Nodes the plugin found, by id.
    pub fn by_id(&self) -> HashMap<String, PluginNode> {
        self.nodes
            .iter()
            .filter(|n| n.found)
            .map(|n| (n.id.clone(), n.clone()))
            .collect()
    }
}

/// Why the plugin's data could not be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unavailable {
    NotConnected,
    /// The plugin has the wrong file open.
    OtherFile {
        open: String,
        wanted: String,
    },
    Failed(String),
}

impl Unavailable {
    /// Why, as a clause ("the Figma plugin is not connected").
    pub fn cause(&self) -> String {
        match self {
            Unavailable::NotConnected => "the Figma plugin is not connected".into(),
            Unavailable::OtherFile { open, wanted } => format!(
                "the Figma file open in the plugin (key {}) is not the requested file ({})",
                inline(open),
                inline(wanted)
            ),
            Unavailable::Failed(e) => format!("the plugin could not be read ({})", inline(e)),
        }
    }

    /// What the user can do about it.
    pub fn hint(&self) -> &'static str {
        match self {
            Unavailable::NotConnected => "Open the file in Figma Desktop and run the plugin (Plugins > Development > figma-mcp-rust).",
            Unavailable::OtherFile { .. } => "Open the requested file in Figma Desktop.",
            Unavailable::Failed(_) => "If the plugin was not rebuilt or reloaded after an update, reload it in Figma.",
        }
    }

    /// The sentence that goes into the output when `what` could not be provided.
    pub fn note(&self, what: &str) -> String {
        format!(
            "Note: {}, so {what} are unavailable. {}",
            self.cause(),
            self.hint()
        )
    }
}

impl From<PluginError> for Unavailable {
    fn from(e: PluginError) -> Self {
        match e {
            PluginError::NotConnected => Unavailable::NotConnected,
            PluginError::Failed(m) => Unavailable::Failed(m),
        }
    }
}

/// Ask the plugin about `ids`, optionally a `scope` frame and canvas `points`.
///
/// Fails with [`Unavailable::OtherFile`] when the plugin can read its file key
/// and it differs from `file_key`: node ids from another file would resolve to
/// unrelated layers.
pub async fn describe_nodes(
    plugin: &dyn PluginApi,
    file_key: &str,
    ids: Vec<String>,
    scope: Option<&str>,
    points: &[(f64, f64)],
) -> Result<CommentNodes, Unavailable> {
    let mut params = Map::new();
    if let Some(s) = scope {
        params.insert("scopeId".into(), json!(s));
    }
    if !points.is_empty() {
        let pts: Vec<Value> = points
            .iter()
            .map(|(x, y)| json!({"x": x, "y": y}))
            .collect();
        params.insert("points".into(), Value::Array(pts));
    }
    let data = plugin
        .call(GET_COMMENT_NODES, ids, params)
        .await
        .map_err(Unavailable::from)?;
    let nodes: CommentNodes = serde_json::from_value(data)
        .map_err(|e| Unavailable::Failed(format!("unexpected plugin answer: {e}")))?;
    match nodes.file_key.as_deref().filter(|k| !k.is_empty()) {
        Some(open) if open != file_key => Err(Unavailable::OtherFile {
            open: open.to_string(),
            wanted: file_key.to_string(),
        }),
        _ => Ok(nodes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_connected_is_recognised_from_a_followers_error_text() {
        assert_eq!(classify("plugin not connected"), PluginError::NotConnected);
        assert_eq!(
            classify("Unknown request type: get_comment_nodes"),
            PluginError::Failed("Unknown request type: get_comment_nodes".into())
        );
    }

    #[test]
    fn within_means_the_frame_itself_or_an_ancestor() {
        let n = PluginNode {
            id: "3:3".into(),
            found: true,
            ancestors: vec!["2:2".into(), "1:1".into()],
            ..Default::default()
        };
        assert!(n.is_within("3:3"));
        assert!(n.is_within("1:1"));
        assert!(!n.is_within("9:9"));
        // A page is a valid scope for every node on it.
        let on_page = PluginNode {
            page_id: Some("0:1".into()),
            ..n
        };
        assert!(on_page.is_within("0:1"));
    }
}
