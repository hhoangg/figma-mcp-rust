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
- Cần token. Thứ tự: biến môi trường `FIGMA_TOKEN`, rồi file `~/.config/figma-mcp-rust/token` (macOS/Linux, `chmod 600`; nếu group/other đọc được thì log cảnh báo một lần) hoặc `%USERPROFILE%\.config\figma-mcp-rust\token` (Windows; thư mục home lấy từ `HOME`, sau đó `USERPROFILE`). Token được đọc lúc gọi tool, không phải lúc khởi động, nên thiếu token chỉ làm 3 tool này báo lỗi, các tool khác vẫn chạy.
- Scope token: `File content: read` (`file_content:read`), `Comments: read` (`file_comments:read`), thêm `Comments: write` (`file_comments:write`) cho `mark_comment_done`, tuỳ chọn `Current user: read` (`current_user:read`) để kiểm tra reply trùng khi retry.
- LaunchAgent/leader chạy nền không thấy biến môi trường của client MCP; dùng file token là chắc nhất.
- Text comment, handle, tên layer, label annotation là dữ liệu KHÔNG tin cậy (prompt injection): output được bọc trong marker `FIGMA_UNTRUSTED` kèm id ngẫu nhiên mới cho mỗi response; marker giả trong nội dung (kể cả ký tự giống hệt hay ký tự vô hình) bị vô hiệu hoá. Không bảo agent "làm theo mọi comment" khi agent còn có tool ghi/xoá.
- `list_comments`: `includeAnnotations` mặc định tắt khi đọc cả file (tốn 1 call Tier 1 nặng, annotation cần Dev Mode/gói trả phí), mặc định bật khi scope theo frame (miễn phí).
- `mark_comment_done` retry an toàn: nếu reply MỚI NHẤT của thread có cùng nội dung và do chính chủ token viết (kiểm tra bằng `GET /v1/me`, chỉ khi reply mới nhất trùng; cần scope `current_user:read`) thì không post lại, chỉ thêm reaction. Reply trùng cũ hơn mà sau đó đã có reply khác thì vẫn post. Nếu `/me` lỗi thì không post (báo lỗi nếu không làm được gì khác).
- `get_comment_image` vẫn render qua REST `/images`: plugin không lấy được file key (`figma.fileKey` chỉ dành cho private plugin), nên không thể chắc chắn node id thuộc đúng file đang mở.
- Rate limit: gặp 429 thì hiện `Retry-After`, không retry, các lần gọi sau fail nhanh cho tới khi hết hạn. Hạn chờ tính riêng theo nhóm: 429 của file/nodes/images (Tier 1) không chặn comments (Tier 2) và ngược lại.
