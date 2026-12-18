//! Sanity tests on the tool registry.

use figma_mcp_rust::tools;
use std::collections::{BTreeSet, HashSet};

#[test]
fn registers_at_least_77_tools() {
    let count = tools::all().len();
    assert!(count >= 77, "expected at least 77 tools, got {count}");
}

#[test]
fn tool_names_are_unique() {
    let mut seen = HashSet::new();
    for def in tools::all() {
        assert!(seen.insert(def.name), "duplicate tool name: {}", def.name);
    }
}

/// glama.json carries a hand-written tool list for the Glama directory, which
/// went stale as tools were added.
#[test]
fn glama_manifest_lists_every_tool() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../glama.json")).expect("glama.json is valid JSON");
    let listed: BTreeSet<&str> = manifest["tools"]
        .as_array()
        .expect("glama.json has a tools array")
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    let registered: BTreeSet<&str> = tools::all().iter().map(|def| def.name).collect();
    assert_eq!(listed, registered);
}

#[test]
fn schema_is_object_with_type() {
    for def in tools::all() {
        let schema = (def.input_schema)();
        let obj = schema
            .as_object()
            .unwrap_or_else(|| panic!("tool {} schema must be an object", def.name));
        let ty = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        assert_eq!(
            ty, "object",
            "tool {} schema.type must be 'object'",
            def.name
        );
        assert!(
            obj.contains_key("properties"),
            "tool {} schema must have 'properties'",
            def.name
        );
    }
}

#[test]
fn lookup_by_name_matches_position() {
    for def in tools::all() {
        let found = tools::find(def.name).expect("found");
        assert_eq!(found.name, def.name);
    }
    assert!(tools::find("does_not_exist").is_none());
}

#[test]
fn dedupe_components_reaches_plugin_as_camel_case() {
    use serde_json::{json, Value};
    let mut params = json!({ "depth": 6, "detail": "full", "dedupe_components": true })
        .as_object()
        .cloned()
        .unwrap();
    tools::to_plugin_params("get_design_context", &mut params);
    assert_eq!(params.get("dedupeComponents"), Some(&Value::Bool(true)));
    assert!(!params.contains_key("dedupe_components"));
    assert_eq!(params.get("depth"), Some(&json!(6)));

    // The documented spelling wins over the undocumented one.
    let mut both = json!({ "dedupe_components": true, "dedupeComponents": false })
        .as_object()
        .cloned()
        .unwrap();
    tools::to_plugin_params("get_design_context", &mut both);
    assert_eq!(both.get("dedupeComponents"), Some(&Value::Bool(true)));
}

/// The plugin reads camelCase params, so any snake_case schema property must be
/// renamed on the way out or the plugin silently ignores it (issue #3).
#[test]
fn snake_case_schema_properties_have_plugin_aliases() {
    for def in tools::all() {
        let schema = (def.input_schema)();
        let Some(props) = schema.get("properties").and_then(|p| p.as_object()) else {
            continue;
        };
        for key in props.keys().filter(|k| k.contains('_')) {
            assert!(
                tools::PARAM_ALIASES
                    .iter()
                    .any(|&(t, s, _)| t == def.name && s == key),
                "tool {} property {key} is snake_case but has no entry in PARAM_ALIASES",
                def.name
            );
        }
    }
}

/// `set_image_fill` takes an array of node ids and either imagePath or imageData.
#[test]
fn set_image_fill_is_registered_with_a_multi_node_schema() {
    let def = tools::find("set_image_fill").expect("set_image_fill is registered");
    assert!(matches!(def.node_ids, tools::NodeIds::Multi));
    let schema = (def.input_schema)();
    let props = schema["properties"].as_object().expect("properties");
    for key in ["nodeIds", "imagePath", "imageData", "scaleMode"] {
        assert!(props.contains_key(key), "missing property {key}");
    }
    assert_eq!(schema["required"], serde_json::json!(["nodeIds"]));
}

/// The server-side pipeline: ids are split out, imagePath becomes imageData in the
/// receiving process and the params that reach validation are what the plugin reads.
#[test]
fn set_image_fill_params_resolve_image_path_before_validation() {
    use figma_mcp_rust::schema::validate_rpc;
    use serde_json::{json, Map, Value};

    let file = std::env::temp_dir().join(format!("figma-mcp-fill-{}.png", std::process::id()));
    std::fs::write(&file, [0x89, b'P', b'N', b'G', 1, 2, 3]).unwrap();
    let args: Map<String, Value> = json!({
        "nodeIds": ["1:2", "3:4"],
        "imagePath": file.to_str().unwrap(),
        "scaleMode": "FIT"
    })
    .as_object()
    .unwrap()
    .clone();

    let def = tools::find("set_image_fill").unwrap();
    let (ids, mut params) = tools::extract_node_ids(def.node_ids, args);
    assert_eq!(ids, vec!["1:2".to_string(), "3:4".to_string()]);
    assert!(params.get("nodeIds").is_none());
    // Without resolving the path, the call is not valid yet.
    assert!(validate_rpc("set_image_fill", &ids, &params).is_some());
    tools::resolve_image_path(&mut params).unwrap();
    tools::to_plugin_params(def.name, &mut params);
    assert!(params.get("imagePath").is_none());
    assert_eq!(params["imageData"], json!("iVBORwECAw=="));
    assert_eq!(params["scaleMode"], json!("FIT"));
    assert!(validate_rpc("set_image_fill", &ids, &params).is_none());

    // Passing both an imagePath and imageData is refused.
    let mut both: Map<String, Value> =
        json!({"imagePath": file.to_str().unwrap(), "imageData": "AAAA"})
            .as_object()
            .unwrap()
            .clone();
    assert!(tools::resolve_image_path(&mut both).is_err());
    let _ = std::fs::remove_file(&file);
}
