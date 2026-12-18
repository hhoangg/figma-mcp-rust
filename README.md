# figma-mcp-rust

> A high-performance Rust port of **[vkhanhqui/figma-mcp-go](https://github.com/vkhanhqui/figma-mcp-go)**.
> All credit for the original design, the Figma plugin bridge, and the tool catalogue goes to
> [@vkhanhqui](https://github.com/vkhanhqui). This repo migrates that same MCP server to Rust
> with structured logging, race-free request correlation, and a declarative tool table;
> see "What changed in the Rust rewrite" below.

## Credits / Nguồn gốc

1. **Bản Go gốc `figma-mcp-go`** của vkhanhqui (Qui Vo Khanh): https://github.com/vkhanhqui/figma-mcp-go. Repo này đã bị gỡ (DMCA); source tham chiếu lấy từ mirror Glama https://glama.ai/mcp/servers/vkhanhqui/figma-mcp-go (commit `d55dc6c558c2a5e03ecbca887fdb1869775b1dc6`).
2. **Bản Rust gốc `figma-mcp-rust`** của Alvin Indra: https://github.com/alvinindra/figma-mcp-rust (upstream của fork private này). Xem [docs/LOCAL.md](docs/LOCAL.md) cho các bản vá và cách đồng bộ upstream.

Figma MCP: Free, No Rate Limits
<p>
  <a href="https://www.npmjs.com/package/@alvinindra/figma-mcp-rust"><img src="https://img.shields.io/npm/v/@alvinindra/figma-mcp-rust?color=blue" alt="npm version" /></a>
  <a href="https://registry.modelcontextprotocol.io/?q=figma-mcp-rust"><img src="https://img.shields.io/badge/MCP-Registry-purple" alt="MCP Registry" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="License: MIT" /></a>
  <a href="https://github.com/alvinindra/figma-mcp-rust/stargazers"><img src="https://img.shields.io/github/stars/alvinindra/figma-mcp-rust?style=social" alt="GitHub stars" /></a>
</p>

Open-source Figma MCP server with full read/write access via plugin. The plugin tools use no REST API and have no rate limits; three optional comment tools read the comments from the REST API (comments endpoint only, with a token) and use the plugin for everything else. Turn text into designs and designs into real code. Works with Cursor, Claude, GitHub Copilot, Antigravity, and any MCP-compatible AI tool.

**Highlights**
- No Figma API token required for the plugin tools (only the 3 comment tools need one)
- No rate limits on the plugin tools, free plan friendly
- **Read and Write** live Figma data via plugin bridge, 77 tools in total
- Full design automation: styles, variables, components, prototypes, and content
- Design strategies built in as MCP prompts, plus matching Claude Code skills

---

## Why this exists

Most Figma MCP servers rely on the **Figma REST API**.

That sounds fine until you hit this:

| Plan | Limit |
|------|-------|
| Starter / View / Collab | **6 tool calls/month** |
| Pro / Org (Dev seat) | 200 tool calls/day |
| Enterprise | 600 tool calls/day |

If you're experimenting with AI tools, you'll burn through that in minutes.

I didn't have enough money to pay for higher limits.
So I built something that **doesn't use the API at all**.

---

## Installation & Setup

Install via `npx`, no build step required.

### 1. Configure your AI tool

**Claude Code CLI**
```bash
claude mcp add -s project figma-mcp-rust -- npx -y @alvinindra/figma-mcp-rust@latest
```

**Claude Code plugin marketplace**
```bash
/plugin marketplace add alvinindra/figma-mcp-rust
/plugin install figma-mcp-rust@figma-mcp-rust
```

Installing the plugin also adds 13 skills covering the workflows below, from reading designs to generating tokens and troubleshooting the bridge.

**Codex CLI**
```bash
codex mcp add figma-mcp-rust -- npx -y @alvinindra/figma-mcp-rust@latest
```

**.mcp.json** (Claude and other MCP-compatible tools)
```json
{
  "mcpServers": {
    "figma-mcp-rust": {
      "command": "npx",
      "args": ["-y", "@alvinindra/figma-mcp-rust"]
    }
  }
}
```

**Antigravity**

In the Agent panel, open **… → MCP Servers → Manage MCP Servers → View raw config**, then add the server to `mcp_config.json`:
```json
{
  "mcpServers": {
    "figma-mcp-rust": {
      "command": "npx",
      "args": ["-y", "@alvinindra/figma-mcp-rust@latest"]
    }
  }
}
```

Leave out the `type` field, because Antigravity rejects it. If the tools don't show up, put the absolute path to `npx` (from `which npx`) in `command` and restart Antigravity.

**.vscode/mcp.json** (Cursor / VS Code / GitHub Copilot)
```json
{
  "servers": {
    "figma-mcp-rust": {
      "type": "stdio",
      "command": "npx",
      "args": [
        "-y",
        "@alvinindra/figma-mcp-rust"
      ]
    }
  }
}
```

### 2. Install the Figma plugin

1. In Figma Desktop: **Plugins → Development → Import plugin from manifest**
2. Select `manifest.json` from the [plugin.zip](https://github.com/alvinindra/figma-mcp-rust/releases)
3. Run the plugin inside any Figma file

---

## Available Tools

### Write: Create

| Tool | Description |
|------|-------------|
| `create_frame` | Create a frame with optional auto-layout, fill, and parent |
| `create_rectangle` | Create a rectangle with optional fill and corner radius |
| `create_ellipse` | Create an ellipse or circle |
| `create_text` | Create a text node (font loaded automatically) |
| `import_image` | Place an image (local `imagePath` or base64 `imageData`) as a rectangle fill |
| `create_component` | Convert an existing FRAME node into a reusable component |
| `create_section` | Create a Figma Section node to organise frames on a page |

### Write: Modify

| Tool | Description |
|------|-------------|
| `set_text` | Update text content of an existing TEXT node |
| `set_fills` | Set solid fill color (hex) on a node |
| `set_image_fill` | Replace the image of existing nodes in place (ids, names, layout, strokes and effects kept); takes `nodeIds`, `imagePath` or `imageData`, optional `scaleMode`, returns the `imageHash` and a per-node result |
| `set_strokes` | Set solid stroke color and weight on a node |
| `set_opacity` | Set opacity of one or more nodes (0 = transparent, 1 = opaque) |
| `set_corner_radius` | Set corner radius, uniform or per-corner |
| `set_auto_layout` | Set or update auto-layout (flex) properties on a frame |
| `set_visible` | Show or hide one or more nodes |
| `lock_nodes` | Lock one or more nodes to prevent accidental edits |
| `unlock_nodes` | Unlock one or more nodes |
| `rotate_nodes` | Set absolute rotation in degrees on one or more nodes |
| `reorder_nodes` | Change z-order: `bringToFront`, `sendToBack`, `bringForward`, `sendBackward` |
| `set_blend_mode` | Set blend mode (MULTIPLY, SCREEN, OVERLAY, and more) on one or more nodes |
| `set_constraints` | Set responsive constraints `{ horizontal, vertical }` on one or more nodes |
| `move_nodes` | Move nodes to an absolute x/y position |
| `resize_nodes` | Resize nodes by width and/or height |
| `rename_node` | Rename a node |
| `clone_node` | Clone a node, optionally repositioning or reparenting |
| `reparent_nodes` | Move nodes to a different parent frame, group, or section |
| `batch_rename_nodes` | Bulk rename nodes via find/replace, regex, or prefix/suffix |
| `find_replace_text` | Find and replace text across all TEXT nodes in a subtree or page; supports regex |

### Write: Delete

| Tool | Description |
|------|-------------|
| `delete_nodes` | Delete one or more nodes permanently |

### Write: Prototype

| Tool | Description |
|------|-------------|
| `set_reactions` | Set prototype reactions (triggers + actions) on a node; mode `replace` or `append` |
| `remove_reactions` | Remove all or specific reactions by zero-based index from a node |

### Write: Styles

| Tool | Description |
|------|-------------|
| `set_effects` | Apply drop shadow / blur effects directly on a node (no style required) |
| `create_paint_style` | Create a named paint style with a solid color |
| `create_text_style` | Create a named text style with font, size, and spacing |
| `create_effect_style` | Create a named effect style (drop shadow, inner shadow, blur) |
| `create_grid_style` | Create a named layout grid style (columns, rows, or grid) |
| `update_paint_style` | Rename or recolor an existing paint style |
| `apply_style_to_node` | Apply an existing local style to a node, linking it to that style |
| `delete_style` | Delete any style (paint, text, effect, or grid) by ID |

### Write: Variables

| Tool | Description |
|------|-------------|
| `create_variable_collection` | Create a new local variable collection with an optional initial mode |
| `add_variable_mode` | Add a new mode to an existing collection (e.g. Light/Dark) |
| `create_variable` | Create a variable (COLOR/FLOAT/STRING/BOOLEAN) in a collection |
| `set_variable_value` | Set a variable's value for a specific mode |
| `bind_variable_to_node` | Bind a variable to a node property; supports `fillColor`, `strokeColor`, `visible`, `opacity`, `rotation`, `width`, `height`, corner radii, spacing, and more |
| `delete_variable` | Delete a variable or an entire collection |

### Write: Pages

| Tool | Description |
|------|-------------|
| `add_page` | Add a new page to the document (optional name and index) |
| `delete_page` | Delete a page by ID or name (cannot delete the only page) |
| `rename_page` | Rename a page by ID or current name |

### Write: Components & Navigation

| Tool | Description |
|------|-------------|
| `navigate_to_page` | Switch the active Figma page by ID or name |
| `group_nodes` | Group two or more nodes into a GROUP |
| `ungroup_nodes` | Ungroup GROUP nodes, moving children to the parent |
| `swap_component` | Swap the main component of an INSTANCE node |
| `detach_instance` | Detach component instances, converting them to plain frames |

### Read: Document & Selection

| Tool | Description |
|------|-------------|
| `get_document` | Full current page tree |
| `get_metadata` | File name, pages, current page |
| `get_pages` | All pages (IDs + names), lightweight, no tree loading |
| `get_selection` | Currently selected nodes |
| `get_node` | Single node by ID |
| `get_nodes_info` | Multiple nodes by ID |
| `get_design_context` | Depth-limited tree with `detail` level (`minimal`/`compact`/`full`) |
| `search_nodes` | Find nodes by name substring and/or type within a subtree |
| `scan_text_nodes` | All text nodes in a subtree |
| `scan_nodes_by_types` | Nodes matching given type list |
| `get_viewport` | Current viewport center, zoom, and visible bounds |

Serialized nodes carry `id`, `name`, `type`, `bounds` and `styles`, plus these fields when a node departs from the Figma defaults:

- `fillsFull` / `strokesFull`: gradient, image and video paints, which `styles.fills` / `styles.strokes` (solid hex only) leave out; `stroke` for weight, align and dash pattern
- `visible`, `opacity`, `blendMode`, `rotation`, `isMask` / `maskType`, `clipsContent`
- `cornerRadii`, `cornerSmoothing`, `layout` (auto-layout), `sizing`, `absolute`, `constraints`
- `text` (auto-resize, vertical align, case, truncation, paragraph spacing) and `textSegments` for text with mixed styling
- `motion`: [Motion](https://developers.figma.com/docs/plugins/api/Motion/) `manualKeyframeTracks`, `animations` and `animationStyles`, with the `timelines` they play on

Serialized nodes carry `id`, `name`, `type`, `bounds` and `styles`, plus these fields when a node departs from Figma's defaults:

- `fillsFull` / `strokesFull`: gradient, image and video paints, which `styles.fills` / `styles.strokes` (solid hex only) leave out; `stroke` for weight, align and dash pattern
- `visible`, `opacity`, `blendMode`, `rotation`, `isMask` / `maskType`, `clipsContent`
- `cornerRadii`, `cornerSmoothing`, `layout` (auto-layout), `sizing`, `absolute`, `constraints`
- `text` (auto-resize, vertical align, case, truncation, paragraph spacing) and `textSegments` for text with mixed styling
- `motion`: [Motion](https://developers.figma.com/docs/plugins/api/Motion/) `manualKeyframeTracks`, `animations` and `animationStyles`, with the `timelines` they play on

### Read: Styles & Variables

| Tool | Description |
|------|-------------|
| `get_styles` | Paint, text, effect, and grid styles |
| `get_variable_defs` | Variable collections and values |
| `get_local_components` | All components + component sets with variant properties |
| `get_annotations` | Dev-mode annotations |
| `get_fonts` | All fonts used on the current page, sorted by frequency |
| `get_reactions` | Prototype/interaction reactions on a node |

### Export

| Tool | Description |
|------|-------------|
| `get_screenshot` | Base64 image export of any node |
| `save_screenshots` | Export images to disk (server-side, no API call) |
| `export_frames_to_pdf` | Export multiple frames as a single multi-page PDF file saved to disk |
| `export_tokens` | Export design tokens (variables + paint styles) as JSON or CSS |

### Comments (REST comments endpoint + plugin)

These three tools read and answer review feedback. They need a personal access token, because
the comments themselves come from the **Figma REST comments endpoint** (Tier 2). They **never**
call the rate-limited file, nodes or images endpoints (Tier 1, which can lock a Starter plan out
for days): the client refuses any other path. Everything about the document (layer names,
which frame a layer is in, annotations, images) comes from the **plugin**, which has no rate
limit, so the plugin should be running with the file open. Without it `list_comments` still
returns the raw comments, with a note on what is missing. Everything else in this server keeps
working without a token.

| Tool | Description |
|------|-------------|
| `list_comments` | Comment threads (replies, author, time, resolved, "marked done") and Dev Mode annotations for a file or one frame; each comment is resolved to the layer it is pinned to (`[area]` for dragged regions), and Figma links in comment text are returned as `linkedNodes` |
| `get_comment_image` | Render the layer a comment is pinned to (or any node) through the plugin and return it as an image |
| `mark_comment_done` | Reply on a thread (default "Done") and add a `:white_check_mark:` reaction. Never edits the design |

Example prompt: *"Read the open comments on https://www.figma.com/design/KEY/Name?node-id=132-5, summarize what each one asks for, and mark a thread done only for the changes I confirm."*

> **Security: comment text is untrusted input.** Anyone who can comment on a file can write text
> that an AI agent will read. Comments, author handles, layer names and annotation labels are
> returned inside `FIGMA_UNTRUSTED` markers with a notice. Each response uses a new random id in
> its markers, and marker-like text inside the data (including look-alike and zero-width tricks) is
> neutralized, so it cannot close the block early. That reduces the risk but cannot remove it: an
> agent that also has write or delete tools (`delete_nodes`, `set_text`, ...) can still be talked
> into using them. Only point these tools at files whose commenters you trust, review what the agent
> plans to change before approving write tools, and avoid prompts that tell it to blindly do
> whatever the comments say.

**`list_comments`**

| Parameter | Description |
|-----------|-------------|
| `file` | Figma URL (`/design`, `/file`, `/proto`, `/board`, `/slides`) or a bare file key. Required |
| `nodeId` | Scope to this frame (`132:5` or `132-5`); overrides the URL |
| `scope` | `auto` (default): `nodeId`, else the URL's `node-id`, else the whole file. `file`: whole file |
| `since` | ISO 8601; threads with any activity after it, including new replies on old threads |
| `includeResolved` | Include resolved threads (default `false`) |
| `includeAnnotations` | Include Dev Mode annotations. Default: off for a whole-file read, on for a frame-scoped read. Pass `true` or `false` to override |

What comes from where:

| Data | Source |
|------|--------|
| comment threads, replies, authors, pin positions | REST `GET /v1/files/:key/comments` (Tier 2) |
| layer name and type of every pinned and linked node | plugin command `get_comment_nodes`, one batched call |
| `linkedNodes` | parsed from the comment and reply text; only links to the same file key are resolved, others are listed with their key |
| frame scoping | plugin: the pinned or linked node is the frame or inside it (ancestor chain) |
| annotations | plugin `get_annotations`, scoped to the frame the same way |

`linkedNodes` understands `https://www.figma.com/design/<key>/<name>?node-id=2092-49761&t=...`,
the older `/file/`, `/proto/`, `/board/` and `/slides/` forms, branch URLs, and a `node-id` written
with `-`, `:` or `%3A`. Ids are normalized to `2092:49761`.

A scoped call includes the frame's descendants (not its ancestors), keeps a thread when its pinned
node **or a node linked in its text** is inside the frame, and reports how many threads were left
out (threads pinned only to the canvas never match a frame scope; a page id scopes to the whole page; a scope that does not exist in the open file is not applied and the call says so). Annotations are a Dev Mode feature, which needs a paid plan: a file on a free or Starter plan
has none. Scoped to a frame they are read for that frame; in a whole-file read they cover only the
page open in Figma and are read only with `includeAnnotations: true`.

Without the plugin (not running, wrong file open, or an old build that needs a reload) the call still
returns every comment with ids, authors, text, pinned node ids and `linkedNodes`, plus a note that
names, annotations and frame scoping need the plugin; a requested scope is then not applied. It
never falls back to a REST file read. The plugin cannot tell this server which file key it has
open, so layer data is taken from the file open in Figma and the output names that file: make sure
it is the one you asked about (the plugin build that can read its key is checked automatically).

**`get_comment_image`**: `file` (required), exactly one of `commentId` or `nodeId` (passing both is an error; a reply id uses its thread's pin), `scale` (0.01 to 4, default 1), `format` (`png` or `jpg`). The image is rendered by the plugin (`get_screenshot`). Renders above about 400 KB are re-rendered smaller, at most 4 renders per call. A comment placed on the canvas with no layer (only an x/y position) renders the top-level layer under that point on the page open in Figma, or says there is none.

**`mark_comment_done`**: `file` and `commentId` (required; a reply id resolves to its thread), `message` (reply text, default `Done`, empty string skips the reply), `react` (default `true`; skipped when the reaction is already there). Figma's API cannot resolve a thread, so the user still resolves it in Figma.

`mark_comment_done` is safe to retry. It posts the reply first and the reaction second, so if the
reaction fails (for example a 429 or 5xx) and the call is repeated, it does not post the reply
twice: when the thread's newest reply has the same text (trimmed, case-sensitive), it asks Figma
who the token owner is (`GET /v1/me`, only in that case) and skips the reply if you wrote it. An
older identical reply with anything written after it does not count, so a new "Done" after
"still broken" (or after your own "reverted") is posted. If the identity check fails, the reply is
not posted and the output says so (an error when nothing else was done); adding the
`Current user: read` (`current_user:read`) scope to the token makes the check work.

#### Token setup

1. In Figma open Settings > Security > Personal access tokens and create a token with the scopes
   `Comments: read` (`file_comments:read`); add
   `Comments: write` (`file_comments:write`) for `mark_comment_done`, and optionally
   `Current user: read` (`current_user:read`) so `mark_comment_done` can tell its own earlier reply
   from someone else's when retried.
2. Provide it in one of two ways (the environment variable wins):
   - set `FIGMA_TOKEN` in the environment of the MCP client process that starts this server, or
   - write it to the token file: `~/.config/figma-mcp-rust/token` on macOS and Linux (then run
     `chmod 600` on it; a warning is logged once if group or others can read it), or
     `%USERPROFILE%\.config\figma-mcp-rust\token` on Windows. The home directory comes from `HOME`,
     then `USERPROFILE`.

The token is read when one of these tools is called, never at startup, and it is sent only in
the `X-Figma-Token` header. It is never logged or included in error messages.

These tools run in the process that receives the MCP call, whether that process is the bridge
leader or a follower. They are never proxied through the leader. So with a persistent
leader (for example under a LaunchAgent) an environment variable set only for the MCP client
is not visible to that leader, and it does not need to be: each client process uses its own
environment. If your setup is unclear, use the token file, which works everywhere.

#### Rate limits

Only Tier 2 comment endpoints are used: `GET /v1/files/:key/comments` (one request per
`list_comments`, `get_comment_image` by comment id or `mark_comment_done` call), the comment and
reaction POSTs of `mark_comment_done`, and `GET /v1/me` only in the duplicate-reply check described
above. The file, nodes and images endpoints (Tier 1, about 10 calls a minute on Starter Full seats,
and a 429 can carry a Retry-After of days) are never called, so a Tier 1 lockout does not affect
these tools. On a 429 from the comments endpoint the `Retry-After` value is shown, nothing is
retried, and further comment calls fail fast until it passes (at most 15 minutes; this server does
not hold off longer than that). Plugin reads and renders are not rate limited.

The comment logic is ported from [ejun-9/figma-comments-mcp](https://github.com/ejun-9/figma-comments-mcp)
(ISC license), rewritten in Rust.

### MCP Prompts

| Prompt | Description |
|--------|-------------|
| `read_design_strategy` | Best practices for reading Figma designs |
| `design_strategy` | Best practices for creating and modifying designs |
| `text_replacement_strategy` | Chunked approach for replacing text across a design |
| `annotation_conversion_strategy` | Convert manual annotations to native Figma annotations |
| `swap_overrides_instances` | Transfer overrides between component instances |
| `reaction_to_connector_strategy` | Map prototype reactions into interaction flow diagrams |
| `style_audit_strategy` | Find nodes using raw values instead of linked styles or variables |
| `bulk_rename_strategy` | Rename nodes to follow a consistent naming convention |
| `design_token_generation_strategy` | Build a variable and style token system from an existing design |
| `generate_color_palette` | Create a primitive color scale plus semantic aliases as variables |
| `generate_type_scale` | Create a full typographic scale as text styles |
| `generate_component_variants` | Clone a component into size, theme, state, or dark-mode variants |

Each prompt is also available as a Claude Code skill when the server is installed through the plugin marketplace, alongside a `bridge-troubleshooting` skill for connection issues.

---

## Related Projects

- [vkhanhqui/figma-mcp-go](https://github.com/vkhanhqui/figma-mcp-go), the Go original
- [magic-spells/figma-mcp-bridge](https://github.com/magic-spells/figma-mcp-bridge)
- [grab/cursor-talk-to-figma-mcp](https://github.com/grab/cursor-talk-to-figma-mcp)
- [gethopp/figma-mcp-bridge](https://github.com/gethopp/figma-mcp-bridge)
- [ejun-9/figma-comments-mcp](https://github.com/ejun-9/figma-comments-mcp), the TypeScript original of the comment tools (ISC)

---

## What changed in the Rust rewrite

- **Memory-safe websocket bridge**: request/response correlation uses `tokio::sync::oneshot`
  instead of Go channels guarded by `sync.Once`, removing the send-on-closed-channel race.
- **Declarative tool table**: all 76 tool registrations live in a single static array
  (`src/tools/definitions.rs`) instead of ~700 lines of repetitive Go handlers. New tools
  are added by appending one entry plus an optional JSON Schema builder.
- **Structured logging via `tracing`**: every component emits per-target events
  (`bridge`, `leader`, `follower`, `election`, `node`) at adjustable levels. Set
  `FIGMA_MCP_LOG=debug` for verbose output.
- **`thiserror`-based error types** instead of formatted strings, so callers can match on
  specific failure modes (`NotConnected`, `Timeout`, etc.).
- **Pure-Rust PDF merging** via `lopdf`, no external CLI dependency.
- **First-class CLI via `clap`** with derived help text and validation.

## Contributing

Issues and PRs are welcome.

## Star History

<a href="https://www.star-history.com/#alvinindra/figma-mcp-rust&Date">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=alvinindra/figma-mcp-rust&type=Date&theme=dark" />
   <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=alvinindra/figma-mcp-rust&type=Date" />
   <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=alvinindra/figma-mcp-rust&type=Date" />
 </picture>
</a>
