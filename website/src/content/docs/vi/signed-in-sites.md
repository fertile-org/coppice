---
title: Để agent dùng các trang bạn đã đăng nhập
metaTitle: "Agent đọc các trang bạn đã đăng nhập"
description: "Đăng nhập một lần trong trình duyệt của Coppice. Agent mở được trang, đọc và chụp ảnh. Bấm chỉ bật khi bạn cho phép. Gửi hoặc xóa thì phải hỏi bạn trước."
---

# Để agent dùng các trang bạn đã đăng nhập

Có việc bạn giao cho agent nằm sau trang đăng nhập: site staging, issue riêng, tài liệu chỉ nhóm bạn mở được. Ứng dụng desktop có trình duyệt riêng cho việc này. Bạn đăng nhập ở đó một lần. Agent sau đó mở trang và đọc được. Trình duyệt bạn dùng hàng ngày không liên quan.

## Agent làm được gì

Trên ứng dụng desktop, agent có thể:

- Mở một địa chỉ web, rồi mở địa chỉ tiếp theo khi cần đi theo một liên kết
- Đọc trang, kể cả trang bạn đã đăng nhập
- Chụp ảnh trang đó
- Xem những tab này đang mở

Một vài việc thường gặp trong Coppice dùng được khả năng này:

- Mở site staging và đọc xem thay đổi vừa đưa lên đã có thật trên trang chưa.
- Đọc một issue riêng hoặc tài liệu nội bộ, rồi soạn ticket hoặc kế hoạch từ nội dung đó.
- Chụp một trang đã đăng nhập sau khi deploy, để bạn tự kiểm tra thay đổi.

Bấm, gõ, chọn trong menu và nhấn phím vẫn tắt cho đến khi bạn bật cho đúng agent đó. Các thao tác này chỉ chạy trong chat, và chỉ trên những site bạn liệt kê cho agent đó. Lần chạy ticket mở và đọc được trang. Lần chạy ticket không bấm hay gõ được.

Đăng, gửi, mua, xóa và gửi form không chạy cho đến khi bạn duyệt. Agent hỏi trong chat rồi chờ.

Khi agent đang dùng trình duyệt, bạn có thể lấy lại và tự dùng. Bước tiếp theo của agent chờ đến lúc bạn trả trình duyệt lại. Nếu bạn không trả, bước đó dừng sau năm phút.

## Cách thiết lập

1. Mở **System**, rồi **Browser**.
2. Gõ địa chỉ site và đăng nhập, như trên bất kỳ trình duyệt nào.
3. Rời trang. Phiên đăng nhập vẫn còn.

Lần sau agent mở site đó, phiên đăng nhập đã sẵn.

Để một agent được bấm và gõ, mở agent đó và bật **Let this agent click and type**. Thêm site. Các site khác vẫn chỉ đọc với agent đó. Thêm `example.com` cũng gồm các subdomain, chẳng hạn `www.example.com`.

## Phần nào vẫn riêng

Phiên đăng nhập nằm trong Coppice, không nằm trong Chrome, Safari hay Firefox. Nó vẫn còn sau khi bạn khởi động lại Coppice. Xóa ở đây không đăng xuất trình duyệt của bạn, và đăng xuất ở đó cũng không xóa Coppice. Việc này cũng không đăng xuất bạn khỏi chính Coppice.

Mọi agent trên ứng dụng desktop đều mở và đọc được site bạn đã đăng nhập. Chỉ agent bạn cho phép mới bấm hoặc gõ được, và chỉ trên những site bạn đã liệt kê cho agent đó. Những cú bấm này xảy ra trong chat, không phải trong lần chạy ticket.

Mỗi lần chỉ một thao tác trình duyệt chạy. Địa chỉ phải là địa chỉ web thông thường, `http` hoặc `https`.

## Đăng xuất, và agent không làm được gì

Mở **System → Settings**. Trong mục **Browser**, xóa một site, hoặc xóa mọi site. Phiên đăng nhập biến mất khỏi Coppice. Trình duyệt của bạn giữ nguyên.

Agent không thể:

- Dùng cookie từ trình duyệt của bạn
- Bấm hoặc gõ nếu bạn chưa bật cho agent đó, và sau khi bật thì chỉ trên những site bạn liệt kê
- Đăng, gửi, mua, xóa hoặc gửi form trước khi bạn duyệt
- Mở một file trên máy như thể đó là trang web

Bản ngắn nằm ở [Khái niệm](/docs/concepts#the-browser).
