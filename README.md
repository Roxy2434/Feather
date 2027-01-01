# Feather 0.1.1-dev — Windows x64

The 2027-01-01 Windows preview and build instructions are in [Feather Blood Rewrite](rewrite/README.md).

## Kết quả mới nhất — Đợt 001: Audit và Atlas

**Kết luận: Atlas đạt mục tiêu giảm tài nguyên trên clip thử, nhưng FAIL tiêu chí giữ nguyên ảnh. Không đưa Atlas vào đường phát mặc định.** Đây là thí nghiệm sau 0.1.1-dev, không phải nội dung của bản ZIP phát hành cũ.

| Đo A/B clip Sparse 4K60 | Phát nguyên bản | Atlas |
|---|---:|---:|
| RAM riêng P50 | 69,98 MB | 47,45 MB |
| Private commit P50 | 274,12 MB | 136,30 MB |
| GPU dedicated P50 | 225,23 MB | 116,22 MB |

- **Chất lượng:** Atlas giữ đúng timestamp ở **372/372 khung**, nhưng **372/372 khung có SHA-256 BGRA khác bản gốc**. Hồi quy sau sửa lõi: đường phát nguyên bản khớp ảnh và timestamp **756/756 khung** với renderer cũ. Clip Pan không dùng Atlas vì vùng thay đổi phủ cả khung.
- **Bottleneck:** RAM riêng tăng từ **13,05 MB lên 119,95 MB** khi nhận frame decode 4K60 đầu tiên ở cấu hình low latency, trước khi tạo renderer. Đây là phép đo cô lập riêng, không phải hàng A/B Sparse ở trên.
- **Giới hạn:** Chưa đạt 10 MB. Chỉ đo preview ẩn trên Windows 11; chưa xác nhận desktop wallpaper, native 4K scan-out, hay số frame rớt trên màn hình.

[Báo cáo đầy đủ](https://raw.githubusercontent.com/Roxy2434/Feather/b88f5a006bf2da4432bef35081c42c2831fb4584/ATLAS-AUDIT.md) · [Dữ liệu benchmark JSON](https://raw.githubusercontent.com/Roxy2434/Feather/b88f5a006bf2da4432bef35081c42c2831fb4584/temp/001-atlas-audit/bench.json) · [Đợt làm việc và ZIP lab](https://github.com/Roxy2434/Feather/tree/temp/temp/001-atlas-audit)

**Bản development preview, chưa phải wallpaper.** Runtime Feather viết bằng Blood; dùng Windows Media Foundation, D3D11 và DXGI. ZIP mang `VCRUNTIME140.dll` app-local từ VC143 Redistributable; không chứa Python, FFmpeg hay browser runtime. Windows 11 x64 cần Media Foundation và driver hỗ trợ D3D11 Video Processor/fence.

[Tải bản preview Windows x64](https://github.com/Roxy2434/Feather/releases/tag/v0.1.1-dev) · [Báo cáo chi tiết](OPTIMIZATION-REPORT.md)

## Kết quả đo: 0.1.0 → 0.1.1

Đo A/B ở **preview ẩn** trên Windows 11, Ryzen 7 7840H + RTX 4060 Laptop. Cùng clip H.264 High, cùng độ phân giải và VC runtime; lấy mẫu mỗi 100 ms trong đoạn phát giữa lượt. Số dưới đây là **MB thập phân**; RAM riêng, private commit và bộ nhớ GPU là các chỉ số riêng, không cộng lại.

| Profile | RAM riêng P50 | RAM riêng P95 | Private commit P50 | GPU dedicated P50 |
|---|---:|---:|---:|---:|
| 720p30 | 48,29 → **40,77** (−15,6%) | 50,59 → 41,85 | 118,80 → 109,06 | 41,26 → 35,88 |
| 4K30 | 177,12 → **85,23** (−51,9%) | 188,73 → 96,76 | 432,00 → 283,19 | 271,18 → 225,23 |
| 4K60 | 168,82 → **97,74** (−42,1%) | 212,48 → 120,58 | 415,13 → 295,46 | 271,20 → 225,23 |

**Chất lượng:** 756/756 khung hình có cùng SHA-256 của ảnh BGRA và cùng timestamp nguồn (PTS) với đường render cũ, kể cả sau loop. Phép kiểm tra ảnh chạy riêng, không bật đọc lại khung hình trong bài đo RAM.

### Giới hạn

- **Chưa đạt mục tiêu 10 MB**, kể cả 720p30. Không thấy CPU cải thiện nhất quán; chưa đo điện năng.
- **Chưa phải wallpaper**: chưa gắn desktop. Bài thử xác nhận buffer 3840×2160, không xác nhận hình hiển thị native 4K, độ mượt hay số khung bị rớt trên màn hình.
- Phạm vi đã thử: Windows x64, clip local 16:9, SDR BT.709, H.264 High trên một máy. Chưa kiểm chứng HDR, nhiều màn hình hay độ ổn định dài hạn.

[Dữ liệu đo A/B (JSON)](https://github.com/Roxy2434/Feather/releases/download/v0.1.1-dev/opt-ab-packaged-crt.json) · [Đối chiếu khung hình và PTS (JSON)](https://github.com/Roxy2434/Feather/releases/download/v0.1.1-dev/opt-timeline-final.json)

## Chạy thử

Giải nén ZIP và chạy từ PowerShell:

```powershell
.\Feather.exe --open
.\Feather.exe --preview 'C:\Video\Feather 720p30.mp4'
```

Click cửa sổ preview để dùng bàn phím: **Space** pause/resume, **O** dừng và dọn player trước khi chọn nguồn mới, **Esc** hoặc **X** để dừng. Khi mở, ứng dụng yêu cầu hiển thị không kích hoạt cửa sổ. Preview im lặng, loop theo EOF, có một player mỗi Windows session. Phạm vi preview: một clip local 16:9, progressive SDR BT.709 và mẫu NV12 GPU. Trình chọn file không được mở tự động khi test nền. Không có Apply, tray, config hay desktop attach trong bản này.

Bản 0.1.1 ưu tiên D3D11 VP ghi thẳng vào backbuffer; khi driver từ chối view thì dùng lại đường texture trung gian. Với H.264 High thuộc ba profile đã thử, preview ưu tiên cấu hình Source Reader `MF_LOW_LATENCY`; `--preview-standard VIDEO` tắt cấu hình này. Chế độ phát thường không cấp staging/readback.

Lệnh chẩn đoán:

- `Feather.exe` kiểm tra cửa sổ ẩn, callback native thread và COM.
- `Feather.exe --probe VIDEO` chạy một frame tới Video Processor, xác nhận GPU completion, đọc BGRA và gọi Present vào cửa sổ ẩn. Nonuniform readback dành cho test pattern. Exit `24` nghĩa là MFT không tự báo nhận diện hardware; xem WDDM counter theo PID trong kết quả đo riêng.
- `Feather.exe --decode-probe VIDEO` đọc tối đa 8.192 lần tới EOF, không pacing/present.
- `Feather.exe --async-probe VIDEO` kiểm tra callback MF và Flush.
- `Feather.exe --stage N VIDEO` (`N=0..8`) cô lập từng mốc tài nguyên; `--stage-low-latency` dùng cấu hình thử nghiệm. Không dùng các lệnh này để xem video.
- `Feather.exe --preview-test VIDEO` chạy preview ẩn, pause/resume cưỡng bức trong test, tìm đầu clip khi EOF và dừng khi còn read credit. Không đại diện cho display scan-out.
- `Feather.exe --desktop-probe` chỉ đọc topology Explorer, không gửi yêu cầu tạo host hay thay hình nền. Exit `71` là thiếu host phù hợp hoặc không nhận diện được shell.

## Build, test, package

```powershell
.\scripts\Corpus.ps1 -Seconds 6
.\scripts\Build.ps1 -Toolchain D:\project\blood-tools
.\scripts\Package.ps1 -SmokeCycles 25 -AsyncCycles 10
$clip = Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus\Feather 4K60.mp4'
python scripts/Measure.py out/Feather.exe $clip --mode preview --runs 3 --out out/pilot-preview-4K60-gpu.json
```

Build ghim Blood 0.0.24 (`#2f887fb2`, SHA-256 trong `scripts/Build.ps1`; nguồn upstream `41b020de0f8213cccfbd1d538d937ca0eb4b9c1a`), Clang/LLD 21.1.8, MSVC 14.36.32532 và Windows SDK 10.0.22000.0 qua `Use-Blood.ps1`. FFmpeg/ffprobe chỉ dùng ngoài runtime để tạo/xác minh corpus; Python 3.11+ chỉ dùng để đo. Script đóng gói chạy regression trên EXE giải nén trong thư mục sạch trước khi phát hành ZIP vào `out/`.

Xem `OPTIMIZATION-REPORT.md` trong source để biết A/B của bản 0.1.1, nguyên nhân RAM cao và giới hạn còn lại. `VERIFICATION.md` và `RAM-QUALITY-REPORT.md` lưu kết quả của bản 0.1.0.
