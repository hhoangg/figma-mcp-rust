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

## Công cụ comment (REST Tier 2 + plugin)
3 tool `list_comments`, `get_comment_image`, `mark_comment_done` (port ý tưởng từ https://github.com/ejun-9/figma-comments-mcp, ISC). Từ nay chúng KHÔNG BAO GIỜ gọi endpoint Tier 1 (`GET /v1/files/:key`, `/files/:key/nodes`, `/v1/images`): gói Starter bị khoá Tier 1 hàng ngày trời (429, Retry-After hàng chục nghìn giây). `FigmaClient` chỉ cho phép `GET/POST /files/:key/comments`, `POST /files/:key/comments/:id/reactions` và `GET /me` (kiểm tra reply trùng); path khác bị từ chối trước khi gửi (`check_endpoint`, có test). Mọi thứ về document đi qua plugin (không rate limit):
- Tên/loại layer của node được pin và node được link trong comment: lệnh plugin mới `get_comment_nodes` (1 call batch, trả thêm chuỗi ancestor, tên file đang mở, `fileKey` nếu Figma cho đọc).
- `linkedNodes`: parse URL Figma trong text comment và reply (`/design/`, `/file/`, `/proto/`, `/board/`, `/slides/`, branch; `node-id` dạng `-`, `:`, `%3A`), chuẩn hoá `2092:49761`; chỉ link cùng file key mới được resolve tên, link file khác chỉ liệt kê kèm key.
- Scope theo frame (URL/`nodeId`): một thread vào scope khi node được pin HOẶC node được link (cùng file) là chính frame đó hoặc nằm trong nó (ancestor từ plugin). Ancestor của frame (section bao ngoài) không tính. Node id của page cũng là scope hợp lệ (mọi layer trên page). Thread chỉ ghim lên canvas (không node) luôn bị loại khỏi scope frame. Nếu scope không tồn tại trong file đang mở (thường là mở sai file) thì không áp dụng scope, trả đủ comment kèm note.
- Annotation: `get_annotations` của plugin (scope theo frame nếu có; không scope thì chỉ page đang mở, và chỉ đọc khi `includeAnnotations: true`). Plugin đã bổ sung `name`/`type` vào kết quả `get_annotations`.
- `get_comment_image`: render bằng `get_screenshot` của plugin (tối đa 4 lần render để co ảnh về ~400 KB). Comment ghim lên canvas không có node: dùng `client_meta` x/y để tìm layer top-level dưới điểm đó trên page đang mở (plugin `get_comment_nodes` với `points`); không có thì báo rõ.
- Không có plugin (chưa chạy, mở sai file, plugin cũ chưa reload): `list_comments` vẫn trả comment thô (id, author, text, node id được pin, `linkedNodes`) kèm note "names/annotations/scoping cần plugin"; scope yêu cầu không được áp dụng (note nói rõ). `get_comment_image` báo lỗi rõ (comment canvas: Figma không cho biết page nào nên có thể ra layer không liên quan nếu comment ở page khác, output có cảnh báo). Không bao giờ fallback sang REST Tier 1.
- Lưu ý file key: plugin dev không đọc được `figma.fileKey`, nên server không chắc file đang mở trong Figma đúng là file được hỏi. Output ghi tên file đang mở ("layer names ... come from the file open in Figma (...)"); nếu plugin đọc được key mà khác thì bỏ dữ liệu plugin và nói rõ. Cần mở đúng file trong Figma Desktop.
- Sau khi cập nhật phải `cd plugin && bun install --ignore-scripts && bun run build` rồi reload plugin trong Figma (Plugins > Development > figma-mcp-rust) để có lệnh `get_comment_nodes`.
- Chạy cục bộ ngay trong process nhận lời gọi MCP (leader hoặc follower), không proxy cả tool qua `/rpc` (`/rpc` từ chối các tên tool này). Phần plugin đi bằng `Node::send` như pipeline thường, nên follower tự đi qua `/rpc` của leader với lệnh `get_comment_nodes`/`get_annotations`/`get_screenshot`.
- Cần token. Thứ tự: biến môi trường `FIGMA_TOKEN`, rồi file `~/.config/figma-mcp-rust/token` (macOS/Linux, `chmod 600`; nếu group/other đọc được thì log cảnh báo một lần) hoặc `%USERPROFILE%\.config\figma-mcp-rust\token` (Windows; thư mục home lấy từ `HOME`, sau đó `USERPROFILE`). Token được đọc lúc gọi tool, không phải lúc khởi động, nên thiếu token chỉ làm 3 tool này báo lỗi, các tool khác vẫn chạy.
- Scope token: `Comments: read` (`file_comments:read`), thêm `Comments: write` (`file_comments:write`) cho `mark_comment_done`, tuỳ chọn `Current user: read` (`current_user:read`) để kiểm tra reply trùng khi retry. Không còn cần `File content: read`.
- LaunchAgent/leader chạy nền không thấy biến môi trường của client MCP; dùng file token là chắc nhất.
- Text comment, handle, tên layer, label annotation là dữ liệu KHÔNG tin cậy (prompt injection): output được bọc trong marker `FIGMA_UNTRUSTED` kèm id ngẫu nhiên mới cho mỗi response; marker giả trong nội dung (kể cả ký tự giống hệt hay ký tự vô hình) bị vô hiệu hoá. Không bảo agent "làm theo mọi comment" khi agent còn có tool ghi/xoá.
- `list_comments`: `includeAnnotations` mặc định tắt khi đọc cả file (quét cả page đang mở trong Figma), mặc định bật khi scope theo frame.
- `mark_comment_done` retry an toàn: nếu reply MỚI NHẤT của thread có cùng nội dung và do chính chủ token viết (kiểm tra bằng `GET /v1/me`, chỉ khi reply mới nhất trùng; cần scope `current_user:read`) thì không post lại, chỉ thêm reaction. Reply trùng cũ hơn mà sau đó đã có reply khác thì vẫn post. Nếu `/me` lỗi thì không post (báo lỗi nếu không làm được gì khác).
- Rate limit: chỉ còn endpoint comments (Tier 2) và `/me`. Gặp 429 thì hiện `Retry-After`, không retry, các lần gọi sau fail nhanh (tối đa 15 phút). Tier 1 bị khoá không ảnh hưởng 3 tool này; plugin đọc/render không có rate limit.

## Thay ảnh tại chỗ (`set_image_fill`)
Tool `set_image_fill` thay ảnh của node ĐÃ CÓ, giữ nguyên id, tên, vị trí, kích thước, bo góc, stroke, effect và thứ tự layer (trước đây phải clone node ảnh mới rồi xoá node cũ, làm đổi id và gãy comment/link).
- Input: `nodeIds` (mảng, ≥ 1), đúng một trong `imagePath` (đường dẫn tuyệt đối PNG/JPEG, tối đa 10 MiB, kiểm tra magic bytes, giống `import_image`) hoặc `imageData` (base64), tuỳ chọn `scaleMode` (`FILL`, `FIT`, `CROP`, `TILE`).
- `imagePath` được đọc và mã hoá base64 ngay trong process nhận lời gọi MCP (leader hoặc follower), nên follower không cần đọc file qua `/rpc`. `/rpc` của leader nhận body tới 32 MiB (mặc định 2 MiB của axum làm ảnh lớn từ follower bị 413).
- Plugin gọi `figma.createImage` một lần, rồi với từng node: mọi paint `IMAGE` trong `fills` được đổi `imageHash` (paint khác, opacity, filter, rotation giữ nguyên); node chưa có paint ảnh thì `fills` thành đúng một paint ảnh (nếu node hỗ trợ `fills`, không thì báo lỗi cho node đó; text nhiều style `fills` mixed cũng báo lỗi).
- `scaleMode` mặc định: giữ scaleMode ảnh hiện tại của từng node, không có thì `FILL`. Khi đổi sang mode khác, `imageTransform`/`scalingFactor` của mode cũ bị bỏ (Figma từ chối giá trị cũ); khi giữ nguyên mode thì giữ cả transform crop.
- Kết quả: `{imageHash, updated, failed, results: [{nodeId, ok, error?, name, type, replaced, scaleMode}]}`. Một node lỗi không làm hỏng cả batch; `imageHash` dùng để đối chiếu với file.
- Cần `cd plugin && bun run build` rồi reload plugin trong Figma (Plugins > Development > figma-mcp-rust), và một session Claude mới để thấy tool.
