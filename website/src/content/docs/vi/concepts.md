---
title: Khái niệm
metaTitle: "Khái niệm: ticket, agent, chat và review"
description: "Ticket trong Coppice đi từ Backlog đến Done ra sao, mỗi agent làm gì, chat và knowledge hoạt động thế nào, và bạn review rồi chấp nhận diff ở đâu."
---

# Khái niệm

Coppice là một bảng để quản lý việc lập trình. Bạn viết ticket, agent làm trên branch riêng, và bạn review mọi thay đổi trước khi đưa vào code. Một khi bạn đã bắt đầu ticket, các agent có thể tự tiếp tục qua quy trình. Bạn review và chấp nhận diff cuối cùng. Bạn chưa chọn merge thì chưa có gì được merge.

<a id="how-a-ticket-moves"></a>

## Ticket đi qua các cột thế nào

1. **Backlog.** Bạn tạo ticket, hoặc duyệt ticket mà agent đề xuất.
2. **Plan Review.** Bấm **Run agent**, agent PM sẽ viết kế hoạch. Đọc xong thì duyệt, hoặc để lại bình luận. Nếu ticket còn mơ hồ, agent PM có thể hỏi tối đa 3 lượt, mỗi lượt 1 đến 3 câu ngắn. Agent tự tra trong dự án và chỉ hỏi khi bạn cần chọn. Mỗi câu đã có sẵn câu trả lời gợi ý. Bấm **Accept all recommended** để dùng các câu đó, hoặc sửa một câu rồi bấm **Send answers**. Nếu không có gì chưa rõ, agent viết kế hoạch mà không hỏi. Trong lúc chờ, thẻ hiện "Waiting for your answers". Lên kế hoạch không bao giờ sửa code của ticket. Nếu bật **Skip planning**, ticket đi thẳng từ Backlog sang Ready. Với luồng xử lý, kiến trúc hay mô hình dữ liệu, kế hoạch có thể kèm một sơ đồ nhỏ, nhưng phần viết bằng chữ thì lúc nào cũng có.
3. **Ready.** Kế hoạch đã duyệt trở thành một phần mô tả của ticket, dưới mục **Approved plan**. Agent Technical Lead đối chiếu phần đó với code, chỉ sửa mục đó khi cần, rồi chọn người làm. Agent được giao tự bắt đầu chạy; muốn tự bấm chạy thì đặt `auto_start_runs = false` trong Settings. Nếu không có Technical Lead hoặc không ai phù hợp, ticket nằm lại ở Ready, chưa giao cho ai, kèm một bình luận.
4. **In Progress, In Review, In QA.** Các agent viết code, review và test trên branch riêng của ticket. Bản checkout chính của bạn không bị thay đổi.
5. **Wait for Human Review.** Bạn mở diff, góp ý bằng bình luận, và bấm **Accept** khi đã ổn. Human Review hiển thị kết quả của QC cho từng tiêu chí, kèm ảnh chụp khi có trình duyệt, và "Not checked" khi không có. Nếu sau đó agent thêm commit, ticket quay lại In Review, rồi mới trở lại cho bạn.
6. **Done.** Chấp nhận chưa phải là merge. Khi sẵn sàng, chọn **Merge…**, và thứ bạn đã chấp nhận chính là thứ được merge. Nếu có file bị conflict, Coppice để nguyên main và đưa ticket về In Progress để chính agent đó xử lý. Bạn chấp nhận lại một lần nữa rồi mới merge.

Ticket bị kẹt sẽ chuyển sang **Blocked**, kèm bình luận giải thích lý do.

<a id="agents"></a>

## Agent

Coppice chạy các agent CLI bạn đang dùng, như Claude Code, Codex, Cursor, OpenCode, Kilo Code, GitHub Copilot, Qwen Code, Kimi Code và Grok. Mỗi agent có một vai trò, như PM, Technical Lead hay Backend Engineer, và chạy trên một CLI. Xem [Nhà cung cấp](/docs/providers).

Mỗi agent có thể dùng model riêng, kể cả khi chung một CLI. Ví dụ PM chạy Claude Opus, còn Backend Engineer chạy Claude Sonnet.

<a id="chat"></a>

## Chat

Mở **Chat** và bấm vào một agent để bàn về code, một ý tưởng hay một ticket. Agent nào cũng xem được mọi repository, bảng, ticket và Knowledge của bạn. Agent có thể soạn sẵn ticket hoặc gợi ý một ghi chú Knowledge, nhưng phải đợi bạn duyệt mới được lưu. Chọn **New chat** để mở một cuộc chat mới.

CLI nào cũng chat được. Trong chat với Claude Code hoặc Kilo Code, agent vẫn có thể chạy lệnh trên máy bạn.

<a id="everything-is-on-the-card"></a>

## Mọi thứ đều nằm trên thẻ

Bình luận, kế hoạch và các lần chạy agent đều lưu trên ticket. Các agent chỉ nói chuyện với nhau qua bình luận của ticket, nên có chuyện gì xảy ra bạn cũng đọc được ở đó. Agent mở được các file bạn đính kèm vào mô tả hoặc bình luận.

<a id="the-browser"></a>

## Trình duyệt

Coppice có trình duyệt riêng, tách khỏi trình duyệt bạn dùng hàng ngày. Mở **System → Browser**. Đăng nhập một lần ở đó. Agent sau đó đọc được trang đó. Phiên đăng nhập vẫn còn sau khi khởi động lại Coppice, và không nằm trong trình duyệt của bạn. [Để agent dùng các trang bạn đã đăng nhập](/docs/signed-in-sites) nói rõ agent đọc được gì, khi nào được bấm, và cách đăng xuất.

<a id="knowledge"></a>

## Knowledge

Agent có thể ghi chú lại những điều về dự án để dùng cho các ticket sau. Mặc định, ghi chú nào được giữ là do bạn duyệt.
