//! Declarative tool table. Each entry describes:
//! - its MCP-facing name, description, and JSON Schema
//! - how to extract `nodeIds` from the call args (most tools share a single rule)
//! - special handlers for the two tools that touch the local filesystem
//!
//! Compared to the Go version (one hand-rolled handler per tool), this collapses
//! ~700 lines of repetitive plumbing into a single data table plus a generic dispatcher.

pub mod definitions;
pub mod special;

use serde_json::{Map, Value};

/// How a tool extracts node IDs from its raw call arguments.
#[derive(Debug, Clone, Copy)]
pub enum NodeIds {
    /// No node IDs are passed; everything goes into `params`.
    None,
    /// Pull `args["nodeId"]` (string) into `nodeIds[0]`; everything else into `params`.
    SingleField,
    /// Pull `args["nodeId"]` if present (optional); used by find_replace_text.
    SingleOptional,
    /// Pull `args["nodeIds"]` (array of strings) into `nodeIds`; rest into `params`.
    Multi,
    /// A comment tool (see [`crate::figma_rest`]): runs in-process, reads comments
    /// over REST (Tier 2 only) and uses the plugin through the node for everything
    /// else. The handler dispatches it before the generic pipeline, and the tool
    /// name itself is never forwarded to the plugin or accepted over `/rpc`. Its
    /// arguments are passed through untouched.
    Local,
}

/// Custom-handler hook for tools whose Rust-side behaviour differs from the plain forward
/// (file IO for save_screenshots, PDF merging for export_frames_to_pdf).
pub type SpecialFn = fn(
    crate::handler::HandlerArc,
    Map<String, Value>,
) -> futures::future::BoxFuture<'static, Result<String, String>>;

pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema for `inputSchema` — pre-built `serde_json::Value::Object`.
    pub input_schema: fn() -> Value,
    pub node_ids: NodeIds,
    /// Optional custom handler that overrides the default "validate → forward" pipeline.
    pub special: Option<SpecialFn>,
}

pub fn all() -> &'static [ToolDef] {
    definitions::TOOLS
}

pub fn find(name: &str) -> Option<&'static ToolDef> {
    definitions::TOOLS.iter().find(|t| t.name == name)
}

/// Split call args into (nodeIDs, params) according to a tool's node-id rule.
pub fn extract_node_ids(
    rule: NodeIds,
    mut args: Map<String, Value>,
) -> (Vec<String>, Map<String, Value>) {
    match rule {
        NodeIds::None | NodeIds::Local => (Vec::new(), args),
        NodeIds::SingleField => {
            let id = args
                .remove("nodeId")
                .and_then(|v| match v {
                    Value::String(s) => Some(s),
                    // Tolerate numeric IDs — validation will report the bad format
                    // instead of a misleading "nodeId is required".
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                })
                .unwrap_or_default();
            (vec![id], args)
        }
        NodeIds::SingleOptional => {
            let id = args.remove("nodeId").and_then(|v| match v {
                Value::String(s) if !s.is_empty() => Some(s),
                _ => None,
            });
            (id.into_iter().collect(), args)
        }
        NodeIds::Multi => {
            let ids = args
                .remove("nodeIds")
                .and_then(|v| match v {
                    Value::Array(arr) => Some(
                        arr.into_iter()
                            .filter_map(|x| match x {
                                Value::String(s) => Some(s),
                                _ => None,
                            })
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .unwrap_or_default();
            (ids, args)
        }
    }
}

/// Public (MCP schema) argument names that the Figma plugin reads under a
/// different key, as `(tool, schema_name, plugin_name)`.
///
/// The MCP schema keeps the names it has always advertised; the plugin reads
/// camelCase. Anything listed here is renamed before the call reaches the bridge.
pub const PARAM_ALIASES: &[(&str, &str, &str)] = &[(
    "get_design_context",
    "dedupe_components",
    "dedupeComponents",
)];

/// Rename schema argument names to the keys the plugin reads (see [`PARAM_ALIASES`]).
/// The documented name wins when a caller sends both spellings.
pub fn to_plugin_params(tool: &str, params: &mut Map<String, Value>) {
    for &(t, schema_name, plugin_name) in PARAM_ALIASES {
        if t != tool {
            continue;
        }
        if let Some(v) = params.remove(schema_name) {
            params.insert(plugin_name.to_string(), v);
        }
    }
}

/// Largest image file `import_image` will read from disk.
const MAX_IMAGE_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// `import_image` may take `imagePath` (a local PNG/JPEG file) instead of
/// `imageData`. The file is read and base64-encoded here, in the process that
/// received the call, so the model never has to copy a long base64 string.
/// Only PNG and JPEG files (checked by magic bytes) up to 10 MiB are accepted.
pub fn resolve_image_path(params: &mut Map<String, Value>) -> Result<(), String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let Some(path) = params.remove("imagePath") else {
        return Ok(());
    };
    let Value::String(path) = path else {
        return Err("imagePath must be a string".into());
    };
    if params
        .get("imageData")
        .is_some_and(|v| v.as_str().is_some_and(|s| !s.is_empty()))
    {
        return Err("pass either imagePath or imageData, not both".into());
    }
    let meta = std::fs::metadata(&path).map_err(|e| format!("imagePath {path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("imagePath {path} is not a file"));
    }
    if meta.len() > MAX_IMAGE_FILE_BYTES {
        return Err(format!("imagePath {path} is larger than 10 MiB"));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("imagePath {path}: {e}"))?;
    let is_png = bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    if !is_png && !is_jpeg {
        return Err(format!("imagePath {path} is not a PNG or JPEG file"));
    }
    params.insert("imageData".into(), Value::String(STANDARD.encode(&bytes)));
    Ok(())
}

#[cfg(test)]
mod image_path_tests {
    use super::*;
    use serde_json::json;

    fn params(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn a_png_path_becomes_image_data() {
        let file = std::env::temp_dir().join(format!("figma-mcp-test-{}.png", std::process::id()));
        std::fs::write(&file, [0x89, b'P', b'N', b'G', 1, 2, 3]).unwrap();
        let mut p = params(json!({"imagePath": file.to_str().unwrap(), "x": 1}));
        resolve_image_path(&mut p).unwrap();
        assert!(p.get("imagePath").is_none());
        assert_eq!(p["imageData"], json!("iVBORwECAw=="));
        assert_eq!(p["x"], json!(1));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn a_non_image_file_is_refused() {
        let file = std::env::temp_dir().join(format!("figma-mcp-test-{}.txt", std::process::id()));
        std::fs::write(&file, b"token=abc").unwrap();
        let mut p = params(json!({"imagePath": file.to_str().unwrap()}));
        let err = resolve_image_path(&mut p).unwrap_err();
        assert!(err.contains("not a PNG or JPEG"), "{err}");
        assert!(p.get("imageData").is_none());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn both_path_and_data_is_refused() {
        let mut p = params(json!({"imagePath": "/tmp/x.png", "imageData": "AAAA"}));
        assert!(resolve_image_path(&mut p).is_err());
    }

    #[test]
    fn no_path_leaves_params_alone() {
        let mut p = params(json!({"imageData": "AAAA"}));
        resolve_image_path(&mut p).unwrap();
        assert_eq!(p["imageData"], json!("AAAA"));
    }
}
