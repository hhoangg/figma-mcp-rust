//! Figma REST API tools: `list_comments`, `get_comment_image`, `mark_comment_done`.
//!
//! Unlike every other tool these do not go through the plugin bridge. They run
//! **locally in whichever process receives the MCP call** (leader or follower),
//! need no plugin connection, and are never proxied over the leader's `/rpc`.
//! The handler dispatches them before the generic pipeline (see
//! [`crate::tools::NodeIds::Local`]), and [`crate::schema::validate_rpc`] refuses
//! them so a stray `/rpc` call fails clearly instead of reaching the plugin.
//!
//! The token comes from `FIGMA_TOKEN` or `~/.config/figma-mcp-rust/token` (under
//! `%USERPROFILE%` on Windows; home is `HOME`, then `USERPROFILE`), read
//! lazily on each call, so a missing token only affects these three tools.
//!
//! The comment logic is ported from the ideas of
//! <https://github.com/ejun-9/figma-comments-mcp> (ISC license).

pub mod client;
pub mod model;
pub mod parse;
pub mod tools;

use serde_json::{Map, Value};

pub use client::{FigmaClient, RestError, Token};

pub const LIST_COMMENTS: &str = "list_comments";
pub const GET_COMMENT_IMAGE: &str = "get_comment_image";
pub const MARK_COMMENT_DONE: &str = "mark_comment_done";

/// Names of the tools implemented here. Keep in sync with `tools/definitions.rs`
/// (a test in `tests/figma_rest.rs` enforces it).
pub const TOOL_NAMES: [&str; 3] = [LIST_COMMENTS, GET_COMMENT_IMAGE, MARK_COMMENT_DONE];

pub fn is_rest_tool(name: &str) -> bool {
    TOOL_NAMES.contains(&name)
}

/// One content block of a tool result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Text(String),
    Image { data_base64: String, mime: String },
}

/// What a REST tool returns; the handler turns it into an MCP `CallToolResponse`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub blocks: Vec<Block>,
    pub is_error: bool,
}

impl Outcome {
    fn text(text: String) -> Self {
        Self {
            blocks: vec![Block::Text(text)],
            is_error: false,
        }
    }

    fn error(err: &RestError) -> Self {
        Self {
            blocks: vec![Block::Text(err.to_string())],
            is_error: true,
        }
    }
}

/// Run a REST tool with the real API. The token is read now, not at startup.
pub async fn call(name: &str, args: Map<String, Value>) -> Outcome {
    match FigmaClient::from_environment() {
        Ok(client) => dispatch(&client, name, &args).await,
        Err(e) => Outcome::error(&e),
    }
}

/// Run a REST tool against a given client (a local mock in tests).
pub async fn dispatch(client: &FigmaClient, name: &str, args: &Map<String, Value>) -> Outcome {
    match name {
        LIST_COMMENTS => match tools::list_comments(client, args).await {
            Ok(text) => Outcome::text(text),
            Err(e) => Outcome::error(&e),
        },
        GET_COMMENT_IMAGE => match tools::get_comment_image(client, args).await {
            Ok(img) => Outcome {
                blocks: vec![
                    Block::Text(img.text),
                    Block::Image {
                        data_base64: img.data_base64,
                        mime: img.mime.to_string(),
                    },
                ],
                is_error: false,
            },
            Err(e) => Outcome::error(&e),
        },
        MARK_COMMENT_DONE => match tools::mark_comment_done(client, args).await {
            Ok(text) => Outcome::text(text),
            Err(e) => Outcome::error(&e),
        },
        other => Outcome::error(&RestError::Invalid(format!("not a REST tool: {other}"))),
    }
}
