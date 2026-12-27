# Feather — báo cáo đo lại RAM và chất lượng hình

**Kết luận: ngân sách 10 MB không đạt ở bất kỳ profile preview nào.** Trong đoạn phát giữa lượt, toàn bộ 598 mẫu đều vượt 10 MB; private working set P50 là **45,02 MB (720p30), 168,75 MB (4K30), 191,20 MB (4K60)**. Kiểm tra ảnh 4K cho thấy vùng phẳng gần tham chiếu, nhưng có chênh lệch cục bộ tập trung ở mép chi tiết. Chưa đủ dữ liệu để nghiệm thu chất lượng video hiển thị.

## 1. RAM — đúng EXE trong ZIP

`Feather.exe` SHA-256 `017e64ecd53c8a5941f0c0e0f4b4d63b12b47339a683918c4c82b3ff5253cc28`, giải nén từ ZIP phát hành trước. Không sửa hoặc thay executable. Mỗi profile chạy **5 lần riêng**, trên clip H.264 High SDR BT.709 có marker, dài 6 giây. Workload là `--preview-test` ẩn, paced, một process, có pause/resume test và một lượt loop. Tất cả 15 lượt exit 0; mỗi lượt có 192 lần gọi Present cho 720p30/4K30, hoặc 372 cho 4K60. Số gọi Present không phải số frame hiển thị.

Mẫu nominal **100 ms**. Khoảng cách thực tế P50/P95/max: 99,96/109,88/114,95 ms (720p30), 99,98/110,05/119,96 ms (4K30), 100,02/109,97/114,92 ms (4K60). Dùng tất cả mẫu hợp lệ, không trim working set và không chọn riêng lượt tốt. Các giá trị bên dưới là **P50 / P95 / max quan sát**, MB thập phân; không phải giới hạn peak tuyệt đối.

### Đoạn phát giữa lượt: [1,5 s, 5,5 s) từ khi launch

| Profile | Số mẫu | Private working set | Private commit | GPU dedicated | GPU shared |
|---|---:|---:|---:|---:|---:|
| 720p30 | 199 | 45,02 / 51,44 / 52,59 | 116,27 / 122,42 / 123,50 | 41,26 / 41,26 / 41,26 | 16,22 / 16,27 / 16,27 |
| 4K30 | 200 | 168,75 / 188,62 / 192,10 | 416,72 / 443,29 / 446,93 | 271,18 / 271,18 / 271,18 | 26,78 / 26,79 / 26,79 |
| 4K60 | 199 | 191,20 / 215,95 / 217,04 | 441,46 / 470,60 / 472,27 | 271,20 / 271,21 / 271,21 | 39,49 / 39,51 / 39,51 |

### Toàn lượt đo được: startup → pause/resume → loop → stop

| Profile | Số mẫu RAM | Private working set | Private commit | GPU dedicated | GPU shared |
|---|---:|---:|---:|---:|---:|
| 720p30 | 355 | 44,48 / 52,59 / 53,62 | 115,50 / 123,47 / 124,10 | 41,26 / 41,29 / 41,30 | 16,22 / 29,35 / 30,95 |
| 4K30 | 356 | 166,53 / 196,13 / 209,09 | 414,16 / 450,53 / 452,15 | 271,18 / 271,41 / 271,43 | 26,78 / 140,04 / 152,77 |
| 4K60 | 347 | 187,83 / 226,00 / 266,18 | 432,34 / 481,80 / 510,67 | 271,20 / 271,41 / 271,46 | 39,49 / 137,69 / 165,37 |

RAM từ `PROCESS_MEMORY_COUNTERS_EX2`; working set chỉ là phần trang RAM đang resident, commit là phần private đã cam kết. GPU từ WDDM/PDH theo PID, dùng 342/344/336 mẫu toàn lượt có counter theo thứ tự profile; không cộng các cột như các nhóm byte không trùng lặp. Không có số đo tài nguyên compositor hoặc độ trễ khi pause dài. `R10_PLAY` và `R10_LIFECYCLE` đúng định nghĩa sản phẩm vẫn `NOT_RUN` vì không có wallpaper render đã gắn desktop. Hidden preview là proxy và **fail 10 MB** ngay tại proxy. Một phần chi phí 4K có thể lý giải bằng 3 buffer BGRA × 33,18 MB ≈ 99,53 MB kích thước danh nghĩa (output và 2 swap buffers), nhưng chưa đo riêng allocation decoder/driver và không được quy con số này thành private working set.

## 2. Chất lượng — đối chiếu pixel BGRA với FFmpeg

Đọc lại **frame đầu** sau Video Processor bằng bản Blood gắn thêm dump readback, build riêng ngoài repo; không dùng binary đo RAM và không thay engine/thuật toán render. Tham chiếu: FFmpeg software decode chính clip đó, chuyển BT.709 limited → full-range BGRA. Ghép nội dung qua 5 frame đầu theo thứ tự hiển thị, cả 3 profile khớp gần nhất với frame 0. Đo trên ba kênh RGB, giá trị 8-bit. “Sai >8” là ít nhất một kênh của pixel sai hơn 8 mức.

| Profile | Kích thước readback | PSNR RGB | MAE RGB | Pixel sai >8 | MAE ngoài vùng mép |
|---|---:|---:|---:|---:|---:|
| 720p30 | 1280×720 | 27,26 dB | 2,23/255 | 5,36% | 0,54/255 |
| 4K30 | 3840×2160 | 29,16 dB | 1,74/255 | 4,00% | 0,52/255 |
| 4K60 | 3840×2160 | 29,16 dB | 1,74/255 | 4,00% | 0,52/255 |

99,12% (720p) và 99,52% (4K) pixel sai >8 nằm gần mép theo mask tham chiếu; 4K P95 sai lệch kênh lớn nhất của mỗi pixel là 3/255. Đổi tham chiếu chroma từ bilinear sang nearest làm MAE 4K giảm từ 1,74 xuống 1,61, cho thấy kết quả phụ thuộc bộ lọc so sánh; không quy hết chênh lệch cho decoder hoặc kết luận đạt chất lượng thị giác. Hai clip 4K có cùng pattern ban đầu, nên số frame đầu trùng nhau không chứng minh 4K60 bằng 4K30 qua cả clip. Không đo scan-out, độ mượt, drop/tear, loop gap, màu thực trên màn hình hoặc native 4K output (màn hình thử 1080p).

Dữ liệu gốc: `out/remeasure-ram-720p30.json`, `out/remeasure-ram-4K30.json`, `out/remeasure-ram-4K60.json`, `out/remeasure-quality.json`. Script: `scripts/Measure.py`, `scripts/Quality.py` (NumPy và FFmpeg chỉ dùng ngoài runtime).
