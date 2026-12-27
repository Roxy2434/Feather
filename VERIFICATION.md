# Feather 0.1.0-dev — kiểm chứng trên Windows

**Verdict: preview development đã qua regression ẩn; chưa đạt phạm vi wallpaper/RC.**

- Artifact `out/Feather-0.1.0-dev-win-x64.zip`; SHA-256 `13d1ebb40ea70573f56121e67e2c2cce09ef65ac28c6f42f93c6b887c0084b22`.
- `Feather.exe` x64, 220.672 byte; SHA-256 `017e64ecd53c8a5941f0c0e0f4b4d63b12b47339a683918c4c82b3ff5253cc28`. Số đo dưới đây dùng đúng binary này.
- Máy thử: Windows 11 build `26300.10251`; một màn hình `1920×1080`; hệ thống nhận AMD Radeon 780M và NVIDIA RTX 4060 Laptop. Không xác nhận đầy đủ hành vi hybrid GPU hay target adapter mặc định.

## Những gì đã chạy

- `blood check`, `blood test`: 2/2 test layout/GUID Blood. `dumpbin`: PE AMD64; imports Windows, Media Foundation, D3D11, WTS, Common Dialog và hệ thống CRT. Không có engine media bên thứ ba trong runtime.
- ZIP giải nén sạch: 25 lượt Win32 message loop và native thread/COM; negative cases file thiếu, MP4 hỏng, tham số sai; media dùng đường dẫn có khoảng trắng và UTF-16.
- H.264 High, SDR BT.709, clip im lặng 6 s có marker chỉ số frame: `720p30` 180, `4K30` 180, `4K60` 360 sample tới EOF. Mỗi profile có 1 null sample và 1 type event. Đã nhận texture D3D11, xác nhận GPU event query, đọc BGRA có biến thiên, rồi gọi `Present` của hidden HWND (`S_OK`); output texture/swap buffer 4K là 3840×2160, không phải native 4K display output.
- 30 smoke async reader/Flush (10 mỗi profile): callback MF chạy khác thread owner, `OnFlush` xác nhận; không quan sát residual completion trong các lượt này. Không suy ra race với completion đến muộn đã được tái hiện.
- Hidden preview: 192/192/372 lượt gọi `Present` thành công tương ứng, mỗi profile qua 1 lần seek loop và thêm 12 frame; manual pause giữ qua lock/unlock **mô phỏng bằng message**, resume bằng timer test, sau đó dừng có một read credit đã cấp. Khoảng pause 156–172 ms là thời gian giữ chủ động của test, không phải resume latency. Thay `720p30 → 4K60` trong cùng process sau khi dọn player cũ, cả hai qua bài preview. `out/package-test.txt` chứa log. Test single-instance riêng trên ZIP giải nén: khi preview đầu còn sống, lần chạy thứ hai trả 65; player đầu tiếp tục và thoát 0.
- WDDM `GPU Engine` cho `engtype_VideoDecode` gắn đúng PID Feather hoạt động ở cả 4K30 và 4K60. Đây là bằng chứng hardware tham gia decode trên đúng máy/clip đã thử. `MFT_ENUM_HARDWARE_URL_Attribute` không có ở transform đã chọn, nên kết quả tự nhận diện của `--probe` vẫn `INCONCLUSIVE`; không tuyên bố mọi giai đoạn đều chạy trên GPU hoặc các codec khác được hỗ trợ.

## Pilot: hidden preview, không phải B1/B2 trên màn hình

3 process/lượt riêng mỗi profile, báo toàn bộ mẫu; nominal 100 ms. P50/P95/max quan sát theo nearest rank; CPU time tính theo lượt, không phải phần trăm CPU. MB thập phân. Không ép working set. `PROCESS_MEMORY_COUNTERS_EX2.PrivateWorkingSetSize` và `PrivateUsage` tách riêng; dedicated/shared lấy theo PID từ PDH (chỉ mẫu có instance, không cộng chồng để suy ra footprint toàn hệ thống).

| Metric | 4K30: P50 / P95 / max | 4K60: P50 / P95 / max |
|---|---:|---:|
| Khoảng lấy mẫu thực tế, ms | 100.00 / 110.16 / 114.85 | 99.99 / 110.57 / 114.75 |
| Private working set, MB | 172.44 / 194.36 / 209.20 | 182.02 / 221.67 / 253.50 |
| Private commit, MB | 417.44 / 450.81 / 452.73 | 424.42 / 475.82 / 496.48 |
| GPU dedicated, MB | 271.18 / 271.43 / 271.43 | 271.20 / 271.38 / 271.43 |
| GPU shared, MB | 26.79 / 152.64 / 152.77 | 39.49 / 133.07 / 152.77 |
| CPU time process, ms | 859.38 / 859.38 / 859.38 | 1,250.00 / 1,281.25 / 1,281.25 |
| Engine VideoDecode (%), max theo engine mỗi mẫu | 19.77 / 30.82 / 98.96 | 38.55 / 53.54 / 100.00 |

Raw JSON: `out/pilot-preview-*-gpu.json`. Tắt PDH chạy thêm 3 lượt 4K60 (`out/pilot-preview-4K60-no-gpu.json`): wall P50 6.947 s ở cả hai điều kiện; CPU P50 1.188 s tắt và 1.250 s bật. Pilot tuần tự nhỏ, chưa khóa protocol; tác động dụng cụ `INCONCLUSIVE`. Decode-only không pacing (`out/pilot-4K*-gpu.json`) có private working set max quan sát 288,72/324,03 MB, private commit 515,42/549,98 MB và GPU dedicated/shared 171,32/237,01 MB ở cả hai profile. Đây là workload khác, không dùng để suy ra chi phí riêng của từng allocation hay lợi ích tối ưu.

**Ngân sách 10 MB:** pilot preview vượt rõ. `R10_PLAY` và `R10_LIFECYCLE` đúng định nghĩa: `NOT_RUN`; B0/B1/B2 chính thức, native 4K output, compositor attribution, wakeups, cadence/drop rate, loop gap/black frame, resume display latency, paired foreground CI, năng lượng, soak và recovery qualification: `NOT_RUN`.

## Giới hạn và điều kiện tiếp tục

- `out\Feather.exe --desktop-probe` trả `71`; log máy thử: `shell_pid=10036 icon_host=66288 worker_behind_icons=0`. Một số WorkerW hiện có không phải host nằm sau icon host. Không attach nhầm, không gửi undocumented message, không đặt lại wallpaper, không restart Explorer trên máy đang dùng. Cần Windows test session/VM cho phép kiểm chứng desktop host, DPI/Z-order/input/detach, mất host và fallback; native 4K cần đầu ra 3840×2160 và phép đo display cadence. Không kết luận rằng Desktop attach không thể thực hiện trên các Windows build khác.
- `--open`, UI hiển thị, thao tác bàn phím thực và Win32 session/power notifications thật chưa được test tương tác. Có policy pause manual, minimize, lock, suspend và display-off khi đăng ký được thông báo. Fullscreen governor, Apply, tray và config chưa triển khai. Chưa có cơ chế recover device/media tự động.
- Preview dùng một credit async và một frame GPU; worker riêng tách message loop. Sau GPU completion mới trả sample. Nếu device chưa báo removed và GPU hoặc Flush không xác nhận, worker có thể chờ vô hạn để không free tài nguyên đang dùng; chưa có quarantine/khôi phục production. Đổi nguồn đợi thread cũ kết thúc trước khi tạo reader mới. Loop seek tại EOF chưa có bảo đảm gap/cadence.
- Bước tối ưu tiếp theo: trên cùng clip/chất lượng, quy thuộc chi phí decoder/pool và ba buffer BGRA (output riêng + hai swap buffers), rồi so sánh giữ decoder qua pause với teardown/reopen; không bật freeze-release trước khi xác nhận ownership và resume cost. Chưa có phép A/B đủ chặt để nhận bất kỳ tối ưu RAM nào là đạt.
