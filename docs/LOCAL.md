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

## Công cụ comment (REST API)
3 tool `list_comments`, `get_comment_image`, `mark_comment_done` gọi Figma REST API (port ý tưởng từ https://github.com/ejun-9/figma-comments-mcp, ISC). Khác các tool còn lại:
- Chạy cục bộ ngay trong process nhận lời gọi MCP (leader hoặc follower), không đi qua `/rpc` của leader, không cần plugin kết nối. `/rpc` từ chối các tên tool này.
- Cần token. Thứ tự: biến môi trường `FIGMA_TOKEN`, rồi file `~/.config/figma-mcp-rust/token` (`chmod 600`). Token được đọc lúc gọi tool, không phải lúc khởi động, nên thiếu token chỉ làm 3 tool này báo lỗi, các tool khác vẫn chạy.
- Scope token: `File content: read` (`file_content:read`), `Comments: read` (`file_comments:read`), thêm `Comments: write` (`file_comments:write`) cho `mark_comment_done`.
- LaunchAgent/leader chạy nền không thấy biến môi trường của client MCP; dùng file token là chắc nhất.
- Rate limit: gặp 429 thì hiện `Retry-After`, không retry, các lần gọi sau fail nhanh cho tới khi hết hạn.
