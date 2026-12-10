# Local patched build (private fork)

Bản này là fork private của https://github.com/alvinindra/figma-mcp-rust (MIT, giữ ghi công tác giả gốc).

## Bản vá bảo mật
- Server chỉ lắng nghe loopback (localhost).
- Kiểm tra header `Origin` cho kết nối WebSocket.
- Plugin chỉ được truy cập mạng `ws://localhost:1994` (`allowedDomains`).
- Plugin đổi tên "Figma MCP Rust (patched)", id `figma-mcp-rust-patched`.

## Build và cài
```
scripts/install-local.sh          # cargo build --release + copy tới ~/.local/bin/figma-mcp-rust
cd plugin && bun install --ignore-scripts && bun run build   # ra plugin/dist
cargo test
```

## Import plugin
Figma Desktop → Plugins → Development → Import plugin from manifest… → chọn `plugin/manifest.json` (sau khi đã build ra `plugin/dist`).

## Đăng ký MCP
```
claude mcp add -s user figma -- ~/.local/bin/figma-mcp-rust
```

## Đồng bộ upstream
```
git fetch upstream && git merge upstream/main
git diff ORIG_HEAD   # audit diff
cargo test && scripts/install-local.sh
git push origin main
```
