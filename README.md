# Feather 0.1.1-dev — Windows x64

**Bản development preview, chưa phải wallpaper.** Runtime Feather viết bằng Blood; dùng Windows Media Foundation, D3D11 và DXGI. ZIP mang `VCRUNTIME140.dll` app-local từ VC143 Redistributable; không chứa Python, FFmpeg hay browser runtime. Windows 11 x64 cần Media Foundation và driver hỗ trợ D3D11 Video Processor/fence.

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
