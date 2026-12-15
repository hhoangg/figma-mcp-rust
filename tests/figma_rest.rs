//! Tests for the REST-backed comment tools against a local mock Figma server
//! (no network), plus the guards that keep them off the bridge and `/rpc`.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;
use base64::Engine;
use figma_mcp_rust::figma_rest::client::{FigmaClient, Token};
use figma_mcp_rust::figma_rest::parse::percent_decode;
use figma_mcp_rust::figma_rest::{self, Block, Outcome};
use figma_mcp_rust::tools::{self, NodeIds};
use serde_json::{json, Map, Value};
use tokio::net::TcpListener;

// A fake token that looks nothing like a real one.
const FAKE_TOKEN: &str = concat!("figd_", "mock-token-for-tests");

#[derive(Default)]
struct Mock {
    /// "METHOD /path?query" for every request.
    log: Mutex<Vec<String>>,
    /// (path, JSON body) of every POST.
    posts: Mutex<Vec<(String, Value)>>,
    /// (path, X-Figma-Token header) of every request.
    tokens: Mutex<Vec<(String, Option<String>)>>,
}

impl Mock {
    fn count(&self, prefix: &str) -> usize {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with(prefix))
            .count()
    }
    fn find(&self, prefix: &str) -> Vec<String> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with(prefix))
            .cloned()
            .collect()
    }
}

fn comments_fixture() -> Value {
    json!({ "comments": [
        {"id": "1", "message": "Too much space here", "parent_id": "",
         "user": {"handle": "ana"}, "created_at": "2026-08-01T10:00:00.000Z", "resolved_at": null,
         "client_meta": {"node_id": "10:2", "node_offset": {"x": 1, "y": 2}},
         "reactions": [{"emoji": ":white_check_mark:", "user": {"handle": "me"}}]},
        {"id": "2", "message": "agreed", "parent_id": "1",
         "user": {"handle": "bo"}, "created_at": "2026-08-03T09:00:00.000Z", "resolved_at": null,
         "client_meta": null, "reactions": []},
        {"id": "3", "message": "Align this row", "parent_id": "",
         "user": {"handle": "cy"}, "created_at": "2026-08-02T10:00:00.000Z", "resolved_at": null,
         "client_meta": {"node_id": "10:3", "node_offset": {"x": 0, "y": 0},
                         "region_width": 120, "region_height": 40}, "reactions": []},
        {"id": "4", "message": "Elsewhere", "parent_id": "",
         "user": {"handle": "di"}, "created_at": "2026-08-05T10:00:00.000Z", "resolved_at": null,
         "client_meta": {"node_id": "50:1", "node_offset": {"x": 0, "y": 0}}, "reactions": []}
    ]})
}

fn tree_fixture() -> Value {
    json!({
        "id": "0:1", "name": "Page", "type": "CANVAS",
        "children": [{
            "id": "10:1", "name": "Section", "type": "SECTION",
            "children": [{
                "id": "10:2", "name": "Frame A", "type": "FRAME",
                "annotations": [{"label": "Use token spacing/4"}],
                "children": [{"id": "10:3", "name": "image 21", "type": "RECTANGLE"}]
            }, {"id": "50:1", "name": "Frame B", "type": "FRAME"}]
        }]
    })
}

fn query_param(uri: &Uri, key: &str) -> Option<String> {
    uri.query()?
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| percent_decode(v))
}

fn find_node<'a>(node: &'a Value, id: &str) -> Option<&'a Value> {
    if node["id"] == id {
        return Some(node);
    }
    node["children"]
        .as_array()?
        .iter()
        .find_map(|c| find_node(c, id))
}

async fn mock_handler(
    State(m): State<Arc<Mock>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    m.log.lock().unwrap().push(format!("{method} {}", uri));
    m.tokens.lock().unwrap().push((
        uri.path().to_string(),
        headers
            .get("x-figma-token")
            .and_then(|v| v.to_str().ok())
            .map(String::from),
    ));
    let path = uri.path().to_string();
    let host = headers
        .get("host")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    if method == Method::POST {
        let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let reaction_fails = path.starts_with("/files/REACTFAIL/") && path.ends_with("/reactions");
        m.posts.lock().unwrap().push((path, v));
        if reaction_fails {
            return (StatusCode::INTERNAL_SERVER_ERROR, "reaction boom").into_response();
        }
        // A real reaction POST answers 200 with an empty body.
        return (StatusCode::OK, "").into_response();
    }

    let segs: Vec<&str> = path.trim_matches('/').split('/').collect();
    match segs.as_slice() {
        ["files", "RATE", "comments"] => (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "120"), ("x-figma-plan-tier", "starter")],
            "slow down",
        )
            .into_response(),
        ["files", "CANVAS", "comments"] => axum::Json(json!({ "comments": [
            {"id": "8", "message": "On the canvas", "parent_id": "",
             "user": {"handle": "ca"}, "created_at": "2026-08-01T10:00:00.000Z",
             "resolved_at": null, "client_meta": {"x": 5, "y": 6}, "reactions": []}
        ]}))
        .into_response(),
        ["files", "NODES429", "nodes"] => (
            StatusCode::TOO_MANY_REQUESTS,
            [("retry-after", "30")],
            "slow down",
        )
            .into_response(),
        ["files", "DENIED", "comments"] => {
            (StatusCode::FORBIDDEN, format!("nope {FAKE_TOKEN}")).into_response()
        }
        ["files", _, "comments"] => axum::Json(comments_fixture()).into_response(),
        ["files", "NOANN"] => (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response(),
        ["files", _, "nodes"] => {
            let ids = query_param(&uri, "ids").unwrap_or_default();
            let tree = tree_fixture();
            let mut nodes = serde_json::Map::new();
            for id in ids.split(',') {
                let entry = match find_node(&tree, id) {
                    Some(n) if query_param(&uri, "depth").is_some() => {
                        // Depth-limited: node plus immediate children only.
                        let mut shallow = n.clone();
                        if let Some(ch) = shallow["children"].as_array_mut() {
                            for c in ch {
                                c["children"] = json!([]);
                            }
                        }
                        json!({ "document": shallow })
                    }
                    Some(n) => json!({ "document": n }),
                    None => Value::Null,
                };
                nodes.insert(id.to_string(), entry);
            }
            axum::Json(json!({ "nodes": nodes })).into_response()
        }
        ["files", _] => axum::Json(json!({ "document": tree_fixture() })).into_response(),
        ["images", key] => {
            let ids = query_param(&uri, "ids").unwrap_or_default();
            let scale: f64 = query_param(&uri, "scale")
                .and_then(|s| s.parse().ok())
                .unwrap_or(1.0);
            let target = match *key {
                "HUGE" if scale >= 0.9 => "huge",
                "REDIR" => "redirect",
                "BIG" => "big",
                _ if scale >= 0.9 => "big",
                _ => "small",
            };
            let url = format!("http://{host}/cdn/{target}");
            axum::Json(json!({ "err": null, "images": { ids: url } })).into_response()
        }
        ["cdn", "big"] => vec![7u8; 600_000].into_response(),
        // Over the 16 MB download cap.
        ["cdn", "huge"] => vec![5u8; 17 * 1024 * 1024].into_response(),
        // A redirect that would downgrade to plain http.
        ["cdn", "redirect"] => (
            StatusCode::FOUND,
            [("location", format!("http://{host}/cdn/small"))],
        )
            .into_response(),
        ["cdn", "small"] => vec![9u8; 100_000].into_response(),
        _ => (StatusCode::NOT_FOUND, "no such route").into_response(),
    }
}

async fn start_mock() -> (Arc<Mock>, FigmaClient) {
    let mock = Arc::new(Mock::default());
    let app = Router::new()
        .fallback(mock_handler)
        .with_state(mock.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });
    let client =
        FigmaClient::with_base(format!("http://{addr}"), Token::parse(FAKE_TOKEN).unwrap());
    (mock, client)
}

fn args(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

fn text_of(o: &Outcome) -> String {
    o.blocks
        .iter()
        .filter_map(|b| match b {
            Block::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn list_comments_whole_file_uses_three_calls() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(&client, "list_comments", &args(json!({"file": "KEY"}))).await;
    assert!(!out.is_error, "{}", text_of(&out));
    let text = text_of(&out);

    // 1 comments GET, ONE batched nodes GET, 1 file GET for annotations.
    assert_eq!(mock.count("GET /files/KEY/comments"), 1);
    assert_eq!(mock.count("GET /files/KEY/nodes"), 1);
    assert_eq!(
        mock.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| *l == "GET /files/KEY")
            .count(),
        1
    );
    assert_eq!(mock.log.lock().unwrap().len(), 3);
    let nodes_req = &mock.find("GET /files/KEY/nodes")[0];
    assert!(nodes_req.contains("depth=1"), "{nodes_req}");
    let ids = query_param(
        &nodes_req.split_once(' ').unwrap().1.parse().unwrap(),
        "ids",
    )
    .unwrap();
    let ids: HashSet<&str> = ids.split(',').collect();
    assert_eq!(ids, HashSet::from(["10:2", "10:3", "50:1"]));

    assert!(
        text.starts_with("KEY · whole file · 3 threads · 1 annotation"),
        "{text}"
    );
    assert!(
        text.contains("on 10:3 \"image 21\" RECTANGLE [area]"),
        "{text}"
    );
    assert!(text.contains("marked done"), "{text}");
    assert!(text.contains("↳ bo: agreed"), "{text}");
    assert!(
        text.contains("annotation on 10:2 \"Frame A\" FRAME"),
        "{text}"
    );

    // The token travels in the header on API calls, and never in the output.
    assert!(!text.contains(FAKE_TOKEN));
    for (path, tok) in mock.tokens.lock().unwrap().iter() {
        assert_eq!(tok.as_deref(), Some(FAKE_TOKEN), "{path}");
    }
}

#[tokio::test]
async fn list_comments_scoped_by_url_counts_left_out_threads() {
    let (mock, client) = start_mock().await;
    let file = "https://www.figma.com/design/KEY/Name?node-id=10-2";
    let out = figma_rest::dispatch(&client, "list_comments", &args(json!({"file": file}))).await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    // Exactly the comments GET plus the subtree GET; names and annotations come from it.
    assert_eq!(
        mock.log.lock().unwrap().len(),
        2,
        "{:?}",
        mock.log.lock().unwrap()
    );
    let nodes_req = &mock.find("GET /files/KEY/nodes")[0];
    assert!(
        !nodes_req.contains("depth"),
        "scoped read must not use depth: {nodes_req}"
    );
    assert!(
        text.starts_with("KEY · frame 10:2 \"Frame A\" · 2 threads · 1 annotation"),
        "{text}"
    );
    assert!(
        text.contains(
            "1 more thread elsewhere on this file - re-run with scope \"file\" to read it."
        ),
        "{text}"
    );
    assert!(!text.contains("Elsewhere"), "{text}");

    // scope "file" reads everything even with a node-id in the URL.
    let out = figma_rest::dispatch(
        &client,
        "list_comments",
        &args(json!({"file": file, "scope": "file"})),
    )
    .await;
    assert!(
        text_of(&out).contains("· whole file · 3 threads"),
        "{}",
        text_of(&out)
    );
}

#[tokio::test]
async fn list_comments_unknown_scope_node_is_an_error() {
    let (_mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "list_comments",
        &args(json!({"file": "KEY", "nodeId": "99:99"})),
    )
    .await;
    assert!(out.is_error);
    assert!(
        text_of(&out).contains("No node \"99:99\""),
        "{}",
        text_of(&out)
    );
}

#[tokio::test]
async fn annotation_failure_does_not_fail_the_call() {
    let (_mock, client) = start_mock().await;
    let out = figma_rest::dispatch(&client, "list_comments", &args(json!({"file": "NOANN"}))).await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(text.contains("annotations could not be read"), "{text}");
    assert!(text.contains("1 · ana"), "comments still listed: {text}");
}

#[tokio::test]
async fn include_annotations_false_skips_the_file_read() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "list_comments",
        &args(json!({"file": "KEY", "includeAnnotations": false})),
    )
    .await;
    assert!(text_of(&out).contains("annotations not read"));
    assert_eq!(
        mock.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| *l == "GET /files/KEY")
            .count(),
        0
    );
}

#[tokio::test]
async fn since_keeps_old_thread_with_a_fresh_reply() {
    let (_mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "list_comments",
        &args(json!({"file": "KEY", "since": "2026-08-02T23:00:00Z"})),
    )
    .await;
    let text = text_of(&out);
    assert!(text.contains("· 2 threads"), "{text}");
    assert!(
        text.contains("1 · ana") && text.contains("4 · di"),
        "{text}"
    );
    assert!(!text.contains("3 · cy"), "{text}");
}

#[tokio::test]
async fn image_is_shrunk_with_a_capped_number_of_renders() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "KEY", "commentId": "3"})),
    )
    .await;
    assert!(!out.is_error, "{}", text_of(&out));
    // 1 comments GET + 2 renders (first too big, second fits) + 2 downloads.
    assert_eq!(mock.count("GET /files/KEY/comments"), 1);
    assert_eq!(mock.count("GET /images/KEY"), 2);
    assert_eq!(mock.count("GET /cdn/"), 2);
    let renders = mock.find("GET /images/KEY");
    assert!(renders[0].contains("scale=1"), "{renders:?}");
    assert!(renders[0].contains("ids=10%3A3"), "{renders:?}");
    assert!(renders[0].contains("format=png"), "{renders:?}");
    assert!(renders[1].contains("scale=0.694"), "{renders:?}");

    let img = out.blocks.iter().find_map(|b| match b {
        Block::Image { data_base64, mime } => Some((data_base64, mime)),
        _ => None,
    });
    let (data, mime) = img.expect("image block");
    assert_eq!(mime, "image/png");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .unwrap();
    assert_eq!(bytes.len(), 100_000);
    let text = text_of(&out);
    assert!(
        text.contains("pinned to node 10:3") && text.contains("2 renders"),
        "{text}"
    );
    assert!(text.contains("instead of 1"), "{text}");

    // The signed CDN link gets no token.
    for (path, tok) in mock.tokens.lock().unwrap().iter() {
        if path.starts_with("/cdn/") {
            assert!(tok.is_none(), "token leaked to the CDN");
        }
    }
}

#[tokio::test]
async fn render_attempts_are_capped_at_three() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "BIG", "nodeId": "10-3", "format": "jpg"})),
    )
    .await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert_eq!(
        mock.count("GET /images/BIG"),
        3,
        "never more than 3 renders"
    );
    assert_eq!(
        mock.count("GET /files/BIG/comments"),
        0,
        "nodeId needs no comments fetch"
    );
    assert!(
        text.contains("3 renders") && text.contains("Still above"),
        "{text}"
    );
    assert!(out
        .blocks
        .iter()
        .any(|b| matches!(b, Block::Image { mime, .. } if mime == "image/jpeg")));
}

#[tokio::test]
async fn image_for_unpinned_or_missing_comment_is_an_error() {
    let (mock, client) = start_mock().await;
    // Comment 8 is pinned to the canvas, not a layer.
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "CANVAS", "commentId": "8"})),
    )
    .await;
    assert!(
        out.is_error && text_of(&out).contains("not pinned"),
        "{}",
        text_of(&out)
    );
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "KEY", "commentId": "77"})),
    )
    .await;
    assert!(
        out.is_error && text_of(&out).contains("No comment with id"),
        "{}",
        text_of(&out)
    );
    let out =
        figma_rest::dispatch(&client, "get_comment_image", &args(json!({"file": "KEY"}))).await;
    assert!(out.is_error && text_of(&out).contains("commentId or nodeId"));
    assert_eq!(mock.count("GET /images/"), 0);
}

#[tokio::test]
async fn image_for_a_reply_renders_its_thread_pin() {
    let (mock, client) = start_mock().await;
    // Comment 2 is a reply (no pin of its own) in thread 1, pinned to 10:2.
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "KEY", "commentId": "2", "scale": 0.5})),
    )
    .await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(text.contains("pinned to node 10:2"), "{text}");
    assert!(mock.find("GET /images/KEY")[0].contains("ids=10%3A2"));
}

#[tokio::test]
async fn render_over_the_download_cap_is_retried_smaller() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "HUGE", "nodeId": "10:3"})),
    )
    .await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    let renders = mock.find("GET /images/HUGE");
    assert_eq!(renders.len(), 2, "{renders:?}");
    assert!(renders[1].contains("scale=0.2"), "{renders:?}");
    assert!(text.contains("instead of 1"), "{text}");
}

#[tokio::test]
async fn render_download_never_follows_a_redirect_to_http() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "get_comment_image",
        &args(json!({"file": "REDIR", "nodeId": "10:3"})),
    )
    .await;
    let text = text_of(&out);
    assert!(out.is_error, "{text}");
    assert!(text.contains("302"), "{text}");
    assert_eq!(
        mock.count("GET /cdn/small"),
        0,
        "redirect must not be followed"
    );
}

#[tokio::test]
async fn whole_file_name_lookup_429_is_surfaced_not_hidden() {
    let (mock, client) = start_mock().await;
    let out =
        figma_rest::dispatch(&client, "list_comments", &args(json!({"file": "NODES429"}))).await;
    let text = text_of(&out);
    // The comments themselves were read, so the call still succeeds...
    assert!(!out.is_error, "{text}");
    assert!(text.contains("1 · ana"), "{text}");
    // ...but the 429 and its Retry-After are reported.
    assert!(
        text.contains("could not be resolved") && text.contains("Retry-After: 30"),
        "{text}"
    );
    // The annotation read is skipped by the cooldown instead of hitting Figma again.
    assert_eq!(
        mock.log
            .lock()
            .unwrap()
            .iter()
            .filter(|l| *l == "GET /files/NODES429")
            .count(),
        0
    );
    assert!(
        text.contains("Note: annotations:") && text.contains("Not calling the API again"),
        "{text}"
    );
}

#[tokio::test]
async fn mark_done_reports_a_posted_reply_when_the_reaction_fails() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "mark_comment_done",
        &args(json!({"file": "REACTFAIL", "commentId": "3"})),
    )
    .await;
    let text = text_of(&out);
    assert!(out.is_error, "{text}");
    assert!(
        text.contains("The reply was posted") && text.contains("reaction failed"),
        "{text}"
    );
    assert!(text.contains("500"), "{text}");
    assert_eq!(mock.posts.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn mark_done_on_a_reply_targets_the_root() {
    let (mock, client) = start_mock().await;
    // Reply id 2 -> root 1, which already carries the done reaction.
    let out = figma_rest::dispatch(
        &client,
        "mark_comment_done",
        &args(json!({"file": "KEY", "commentId": "2"})),
    )
    .await;
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert_eq!(
        mock.count("GET /files/KEY/comments"),
        1,
        "one comments fetch per call"
    );
    let posts = mock.posts.lock().unwrap().clone();
    assert_eq!(
        posts.len(),
        1,
        "reaction already there, so only the reply: {posts:?}"
    );
    assert_eq!(posts[0].0, "/files/KEY/comments");
    assert_eq!(posts[0].1, json!({"message": "Done", "comment_id": "1"}));
    assert!(
        text.contains("Thread 1") && text.contains("was already there"),
        "{text}"
    );
}

#[tokio::test]
async fn mark_done_adds_reply_and_reaction_in_order() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "mark_comment_done",
        &args(json!({"file": "KEY", "commentId": "3", "message": "Fixed in v2"})),
    )
    .await;
    assert!(!out.is_error, "{}", text_of(&out));
    let posts = mock.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 2, "{posts:?}");
    assert_eq!(
        posts[0].1,
        json!({"message": "Fixed in v2", "comment_id": "3"})
    );
    assert_eq!(posts[1].0, "/files/KEY/comments/3/reactions");
    assert_eq!(posts[1].1, json!({"emoji": ":white_check_mark:"}));
    // No design endpoint is ever written to.
    assert!(mock
        .log
        .lock()
        .unwrap()
        .iter()
        .all(|l| l.starts_with("GET") || l.contains("/comments")));
}

#[tokio::test]
async fn mark_done_empty_message_skips_the_reply() {
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "mark_comment_done",
        &args(json!({"file": "KEY", "commentId": "3", "message": ""})),
    )
    .await;
    assert!(!out.is_error, "{}", text_of(&out));
    let posts = mock.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, "/files/KEY/comments/3/reactions");

    // Nothing to do: empty message and react=false never posts.
    let (mock, client) = start_mock().await;
    let out = figma_rest::dispatch(
        &client,
        "mark_comment_done",
        &args(json!({"file": "KEY", "commentId": "3", "message": "", "react": false})),
    )
    .await;
    assert!(out.is_error);
    assert!(mock.posts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn rate_limit_is_reported_once_then_fails_fast() {
    let (mock, client) = start_mock().await;
    let a = args(json!({"file": "RATE"}));
    let out = figma_rest::dispatch(&client, "list_comments", &a).await;
    let text = text_of(&out);
    assert!(out.is_error);
    assert!(
        text.contains("429") && text.contains("Retry-After: 120"),
        "{text}"
    );
    assert_eq!(mock.count("GET /files/RATE/comments"), 1);

    // The second call never reaches the server.
    let out = figma_rest::dispatch(&client, "list_comments", &a).await;
    assert!(out.is_error);
    assert!(
        text_of(&out).contains("Not calling the API again"),
        "{}",
        text_of(&out)
    );
    assert_eq!(
        mock.count("GET /files/RATE/comments"),
        1,
        "no retry, no hammering"
    );
    // Other files are blocked too: the limit is per token, not per file.
    let out = figma_rest::dispatch(&client, "list_comments", &args(json!({"file": "KEY"}))).await;
    assert!(out.is_error);
    assert_eq!(mock.count("GET /files/KEY"), 0);
}

#[tokio::test]
async fn forbidden_error_never_echoes_the_token() {
    let (_mock, client) = start_mock().await;
    let out =
        figma_rest::dispatch(&client, "list_comments", &args(json!({"file": "DENIED"}))).await;
    let text = text_of(&out);
    assert!(out.is_error);
    assert!(
        text.contains("403") && text.contains("Comments: write"),
        "{text}"
    );
    assert!(
        !text.contains(FAKE_TOKEN),
        "token echoed by the server must be redacted: {text}"
    );
}

#[test]
fn rest_tools_are_marked_local_and_never_reach_the_bridge() {
    let local: HashSet<&str> = tools::all()
        .iter()
        .filter(|d| matches!(d.node_ids, NodeIds::Local))
        .map(|d| d.name)
        .collect();
    let rest: HashSet<&str> = figma_rest::TOOL_NAMES.iter().copied().collect();
    assert_eq!(
        local, rest,
        "NodeIds::Local and figma_rest::TOOL_NAMES must list the same tools"
    );
    for name in rest {
        let def = tools::find(name).expect("registered");
        assert!(
            def.special.is_none(),
            "{name} is dispatched by the handler, not a special hook"
        );
        // The RPC validator refuses them, so neither the generic pipeline nor /rpc can forward one.
        let err = figma_mcp_rust::schema::validate_rpc(name, &[], &Map::new()).expect("refused");
        assert!(err.contains("runs locally"), "{err}");
        let schema = (def.input_schema)();
        assert_eq!(schema["type"], "object");
        assert!(schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == "file"));
    }
}

#[tokio::test]
async fn leader_rpc_refuses_rest_tools() {
    use figma_mcp_rust::bridge::Bridge;
    let app = figma_mcp_rust::leader::router(Bridge::new(), "test".into());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .ok();
    });
    let client = reqwest::Client::new();
    for tool in figma_rest::TOOL_NAMES {
        let resp = client
            .post(format!("http://{addr}/rpc"))
            .json(&json!({"tool": tool, "params": {"file": "KEY"}}))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 400, "{tool}");
        let body: Value = resp.json().await.unwrap();
        assert!(
            body["error"].as_str().unwrap().contains("runs locally"),
            "{body}"
        );
    }
}

/// End to end through the real MCP handler over an in-memory transport: with no
/// token and a bridge that was never started, a comment tool still answers with
/// the token message (it ran locally) instead of a bridge error, and a plugin
/// tool is unaffected by the missing token. This is the only test that touches
/// process environment variables.
#[tokio::test]
async fn handler_runs_comment_tools_locally_and_reads_the_token_lazily() {
    use figma_mcp_rust::handler::Handler;
    use figma_mcp_rust::node::Node;
    use rmcp::ServiceExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let empty_home = std::env::temp_dir().join("figma-mcp-rust-test-no-home");
    std::env::set_var("HOME", &empty_home);
    std::env::remove_var("FIGMA_TOKEN");

    let node = Arc::new(Node::new("127.0.0.1:1".parse().unwrap(), "test".into()));
    let handler = Handler::new(node, "test".into());
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (sr, sw) = tokio::io::split(server_io);
    let serving = tokio::spawn(async move {
        let running = handler.serve((sr, sw)).await.expect("serve");
        let _ = running.waiting().await;
    });

    let (cr, mut cw) = tokio::io::split(client_io);
    let mut lines = BufReader::new(cr).lines();
    fn send(v: Value) -> String {
        let mut s = v.to_string();
        s.push('\n');
        s
    }
    cw.write_all(
        send(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}),
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let init = lines.next_line().await.unwrap().expect("initialize reply");
    assert!(init.contains("\"id\":1"), "{init}");
    cw.write_all(send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).as_bytes())
        .await
        .unwrap();

    // tools/list shows the three tools.
    cw.write_all(send(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).as_bytes())
        .await
        .unwrap();
    let list = lines.next_line().await.unwrap().expect("list reply");
    for name in figma_rest::TOOL_NAMES {
        assert!(list.contains(name), "{name} missing from tools/list");
    }

    // A comment tool without a token: local error naming the token, not a bridge error.
    cw.write_all(
        send(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
        "name":"list_comments","arguments":{"file":"KEY"}}}),
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let reply = lines.next_line().await.unwrap().expect("call reply");
    assert!(reply.contains("\"isError\":true"), "{reply}");
    assert!(
        reply.contains("No Figma token found") && reply.contains("FIGMA_TOKEN"),
        "{reply}"
    );
    assert!(!reply.contains("plugin not connected"), "{reply}");

    // A plugin tool is unaffected by the missing token: it goes down the bridge
    // path (and fails there, since no leader is running) without any token talk.
    cw.write_all(
        send(
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{
        "name":"get_selection","arguments":{}}}),
        )
        .as_bytes(),
    )
    .await
    .unwrap();
    let reply = lines.next_line().await.unwrap().expect("plugin call reply");
    assert!(reply.contains("\"id\":4"), "{reply}");
    assert!(!reply.contains("token"), "{reply}");

    // With the env var set the token is picked up at call time (no restart).
    std::env::set_var("FIGMA_TOKEN", FAKE_TOKEN);
    assert!(figma_rest::FigmaClient::from_environment().is_ok());
    std::env::remove_var("FIGMA_TOKEN");
    assert!(figma_rest::FigmaClient::from_environment().is_err());

    drop(cw);
    serving.abort();
}
