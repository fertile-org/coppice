---
title: Để agent dùng các trang bạn đã đăng nhập
metaTitle: "Agent đọc các trang bạn đã đăng nhập"
description: "Nhờ agent mở một trang. Khi cần đăng nhập, thẻ đăng nhập hiện ra. Mở trình duyệt, đăng nhập, rồi chọn Done. Agent làm tiếp."
---

# Để agent dùng các trang bạn đã đăng nhập

Nhờ agent làm một việc trên trang web: xem trang staging, đọc issue riêng, hoặc mở tài liệu chỉ nhóm bạn xem được. Coppice dùng trình duyệt riêng cho việc này, không dùng trình duyệt bạn mở hàng ngày.

Khi agent cần bạn đăng nhập, thẻ đăng nhập hiện trong chat, hoặc trên ticket. Trên bảng, ticket ghi **Needs you · Sign in**.

1. Bấm **Open browser**.
2. Đăng nhập trên trang đó.
3. Bấm **Done**.

Agent làm tiếp từ đó. Agent mở được trang, đọc nội dung và chụp ảnh.

<figure>
<img src="/assets/docs/sign-in-card.webp" width="1440" height="900" alt="Một cuộc chat nhờ mở Gmail và tạo ticket, kèm thẻ đăng nhập mail.google.com với Open browser, Done và Cancel.">
<figcaption>Mở Gmail, đăng nhập, rồi chọn Done.</figcaption>
</figure>

**Cancel** dừng lần đăng nhập này. Agent không làm tiếp từ lần đó. Khi muốn thử lại, nhờ agent một lần nữa.

Nếu bạn chưa xong, lần đăng nhập hết hạn sau 24 giờ. Nhờ agent yêu cầu đăng nhập lại.

Bạn cũng có thể đăng nhập trước. Mở **System → Browser**, đăng nhập, rồi rời trang. Lần sau agent mở site đó, phiên đăng nhập đã sẵn. Nếu agent vẫn cần bạn, dùng thẻ đăng nhập.

<figure>
<img src="/assets/docs/browser-sign-in.webp" width="1440" height="900" alt="Trang Browser trong System, đang hiện trang đăng nhập Google của Gmail.">
<figcaption>Trang đăng nhập Gmail, mở từ System → Browser.</figcaption>
</figure>

## Bấm và gõ

Bấm, gõ, chọn trong menu và nhấn phím vẫn tắt cho đến khi bạn bật cho đúng agent đó. Các thao tác này chỉ chạy trong chat, và chỉ trên những site bạn liệt kê cho agent đó. Lần chạy ticket mở và đọc được trang. Lần chạy ticket không bấm hay gõ được.

Để cho phép, mở agent đó và bật **Let this agent click and type**. Thêm site. Các site khác vẫn chỉ đọc với agent đó. Thêm `example.com` cũng gồm các subdomain, chẳng hạn `www.example.com`.

Đăng, gửi, mua, xóa và gửi form không chạy cho đến khi bạn duyệt. Agent hỏi trong chat rồi chờ.

Khi agent đang dùng trình duyệt, bạn có thể lấy lại và tự dùng. Bước tiếp theo của agent chờ đến lúc bạn trả trình duyệt lại. Nếu bạn không trả, bước đó dừng sau năm phút.

## Phần nào vẫn riêng

Phiên đăng nhập nằm trong Coppice, không nằm trong Chrome, Safari hay Firefox. Nó vẫn còn sau khi bạn khởi động lại Coppice. Xóa ở đây không đăng xuất trình duyệt của bạn, và đăng xuất ở đó cũng không xóa Coppice. Việc này cũng không đăng xuất bạn khỏi chính Coppice.

Mọi agent trên ứng dụng desktop đều mở và đọc được site bạn đã đăng nhập. Chỉ agent bạn cho phép mới bấm hoặc gõ được, và chỉ trên những site bạn đã liệt kê cho agent đó. Những cú bấm này xảy ra trong chat, không phải trong lần chạy ticket.

Mỗi lần chỉ một thao tác trình duyệt chạy. Địa chỉ phải là địa chỉ web thông thường, `http` hoặc `https`.

## Đăng xuất

Mở **System → Settings**. Trong mục **Browser**, xóa một site, hoặc xóa mọi site. Phiên đăng nhập biến mất khỏi Coppice. Trình duyệt của bạn giữ nguyên.

Agent không dùng cookie từ trình duyệt của bạn, và không mở một file trên máy như thể đó là trang web.

Bản ngắn nằm ở [Khái niệm](/docs/concepts#the-browser).
