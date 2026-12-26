---
title: Hỏi đáp
metaTitle: "Hỏi đáp Coppice: agent, kế hoạch, review, giá"
description: "Chạy Claude Code, Codex, Cursor và 6 CLI khác trên một bảng. Duyệt kế hoạch, review diff, và giữ gói đăng ký CLI bạn đang trả."
---

# Hỏi đáp

<a id="can-i-run-several-agent-clis-on-one-board"></a>

## Có chạy được nhiều agent CLI trên một bảng không?
Được. Coppice chạy Claude Code, Codex, Cursor và 6 CLI khác trên một bảng: OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code và Grok. Nhiều ticket có thể chạy cùng lúc. Danh sách đầy đủ nằm ở [Nhà cung cấp](/docs/providers).

<a id="do-parallel-tickets-share-one-checkout"></a>

## Các ticket chạy song song có dùng chung một checkout không?
Không. Mỗi ticket có git worktree riêng, nên agent làm trên branch tách biệt và không đụng vào checkout chính của bạn. Bạn có thể theo dõi lần chạy ngay trên ticket.

<a id="can-planning-coding-and-review-use-different-models"></a>

## Lên kế hoạch, viết code và review có dùng model khác nhau được không?
Được. Mỗi agent có một vai trò, như PM, Technical Lead hay Backend Engineer, và chạy trên một CLI. Bạn chọn model cho từng agent, nên agent viết kế hoạch và agent viết code có thể dùng CLI hoặc model khác nhau.

<a id="do-i-approve-a-plan-before-code-is-written"></a>

## Tôi có phải duyệt kế hoạch trước khi code được viết không?
Có. Bấm **Run agent**, agent PM sẽ viết kế hoạch. Ticket nằm ở Plan Review cho đến khi bạn duyệt kế hoạch hoặc yêu cầu sửa. Bước lên kế hoạch không đổi code của ticket.

<a id="can-i-skip-planning-for-a-small-task"></a>

## Việc nhỏ có bỏ qua bước lên kế hoạch được không?
Được. Bật **Skip planning** trên ticket, ticket sẽ đi thẳng từ Backlog sang Ready. Dùng khi thay đổi đủ nhỏ để không cần kế hoạch viết sẵn.

<a id="how-do-i-review-an-agents-change"></a>

## Tôi review thay đổi của agent thế nào?
Agent viết code, review và test trên branch của ticket. Khi việc đã xong, bạn mở git diff trong Coppice. Bạn có thể bình luận trên từng dòng và gửi góp ý đó lại cho agent.

<a id="does-accept-merge-the-change"></a>

## Bấm Accept thì thay đổi có được merge luôn không?
Không. **Accept** và **Merge…** là hai bước riêng. Sau khi chấp nhận, bạn chọn lúc merge. Nếu file bị conflict với main, Coppice để nguyên main và liệt kê các file bị conflict.

<a id="is-coppice-free"></a>

## Coppice có miễn phí không?
Có. Coppice miễn phí và mã nguồn mở theo giấy phép Apache-2.0. Bạn không cần tài khoản Coppice hay một gói đăng ký Coppice mới. Coppice dùng các coding CLI bạn đang chạy, với gói đăng ký hoặc API key mà các CLI đó đã có.

<a id="which-platforms-does-coppice-run-on"></a>

## Coppice chạy trên những nền tảng nào?
Coppice là ứng dụng desktop chạy trên máy bạn. Gói chính thức là file `.dmg` cho macOS và file `.deb` cho Linux. Trên Windows 11, bạn có thể chạy bản Linux qua WSL. Xem [Cài đặt](/docs/install).
