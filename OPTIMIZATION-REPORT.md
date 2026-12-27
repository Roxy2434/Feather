# Feather 0.1.1-dev — tối ưu bộ nhớ

- ZIP: `out/Feather-0.1.1-dev-win-x64.zip`, SHA-256 `89fcf6f9dfdff4b66e9c93562214514da51cbd2a064f5e7859871187e5be529f`.
- EXE trong ZIP và dùng cho A/B: SHA-256 `49680ad3d9e079312d151c1aa94199100703ac66a56b2d8fde0344083c12f29e` (gốc `017e64ecd53c8a5941f0c0e0f4b4d63b12b47339a683918c4c82b3ff5253cc28`).

## Nguyên nhân xác nhận

Môi trường: Windows 11 `26300.10251`; Ryzen 7 7840H, NVIDIA RTX 4060 Laptop (`32.0.16.2147`), AMD Radeon 780M (`32.0.32031.5009`); nguồn AC, power scheme `Valorant High Performance`; một màn hình 1920×1080 @ 200 Hz. DXGI xác nhận device mặc định NVIDIA (`VendorId=0x10de`, DeviceId `0x28e0`, LUID `0:96145` trong phiên đo). Ba clip 6 s có frame marker: H.264 High, YUV 4:2:0 8-bit, BT.709, 1280×720p30, 3840×2160p30 và p60. Hash clip có trong raw JSON. Blood 0.0.24 seed `#2f887fb2`, upstream `41b020de0f8213cccfbd1d538d937ca0eb4b9c1a`, Clang/LLD 21.1.8, SDK 10.0.22000.0; `blood build --release`. Bản gốc giữ ở `out/baseline-0.1.0/` và ZIP 0.1.0 không bị ghi đè.

**Bước tăng lớn nhất xuất hiện khi yêu cầu frame giải mã đầu tiên**, chưa tạo renderer. Dưới đây là P50 MB (thập phân), mode A — preview ẩn, đường renderer cũ; một process mới mỗi mốc, lấy mẫu nominal 100 ms. S0–S5/S8 có hold 2,4 s, lấy 1,35 s ở cuối nhưng bỏ 250 ms cuối; S6 lấy [1,5 s, 5,5 s); S7 lấy khoảng giữa pause 2,4 s theo `GetTickCount64`. S0/S1 không có worker media; S2 trở đi dùng worker của preview. Dấu `—` là không có counter hợp lệ, không phải số 0.

| Mốc | 720p30: RAM riêng / commit / GPU dedicated / shared | 4K60: RAM riêng / commit / GPU dedicated / shared | Tài nguyên app ở checkpoint |
|---|---:|---:|---|
| S0 runtime | 1,36 / 3,47 / — / — | 1,36 / 3,47 / — / — | Không media hoặc window |
| S1 cửa sổ ẩn | 1,43 / 3,53 / — / — | 1,41 / 3,52 / — / — | HWND + message pump |
| S2 COM, MF, D3D, manager | 10,25 / 55,67 / 8,15 / 0,76 | 10,35 / 55,71 / 8,15 / 0,76 | Chưa tạo reader |
| S3 reader, type negotiation | 12,04 / 56,27 / 8,15 / 0,76 | 12,98 / 71,52 / 58,48 / 0,76 | Chưa cấp read |
| S4 sample đầu | 42,96 / 119,78 / 29,47 / 21,67 | 219,84 / 448,94 / 171,11 / 132,87 | 1 sample, không app texture/swap/staging |
| S5 Present đầu | 43,64 / 123,74 / 37,35 / 22,17 | 220,17 / 482,82 / 237,98 / 133,37 | 1 BGRA trung gian, 2 swap buffers, 0 sample đã giữ |
| S6 phát | 49,31 / 120,81 / 41,26 / 16,26 | 193,89 / 438,91 / 271,20 / 39,37 | Như S5 giữa frame; tối đa 1 credit đọc, 1 completion, 1 frame GPU |
| S7 pause đã đứng | 50,33 / 124,69 / 41,26 / 16,26 | 221,64 / 477,31 / 271,18 / 26,79 | Giữ reader và renderer; 0 pending/ready/GPU in-flight |
| S8 media đã dọn, process còn sống | 38,36 / 80,57 / 0 / 0 | 170,25 / 384,86 / 0 / 0 | Reader/device/renderer đã release; không có sample sống do app sở hữu |

Ví dụ thread/handle 4K60: 4/167 (S0) → 21/569 (S3) → 26/612 (S4) → 29/640 (S6) → 9/338 (S8). Counter và các delta không cộng cơ học: phần commit/working set sau stop có thể là cache/pool nội bộ chưa trả, phép đo ngắn không quy được từng allocation hay chứng minh leak.

### Đường chạy thực tế

`media.blood`: Source Reader chọn video, native `H264`, negotiated `NV12`; dùng `MF_SOURCE_READER_D3D_MANAGER`, callback async và cho phép hardware MFT. Pipeline thường không bật hai cờ Source Reader video processing, không ép RGB32/ARGB32, không đặt `DISABLE_CONVERTERS` cùng hardware MFT. Một video decoder category được quan sát từ `IMFSourceReaderEx`, không thấy transform thứ hai, CLSID và hardware URL không được MFT trả. Sample cấp D3D11 texture NV12 (DXGI 103), không CPU access; 4K60 mặc định cũ là array 12 slice. VideoDecode WDDM dương theo PID ở đường NVIDIA. Chỉ tắt quyền chọn hardware MFT không tắt DXVA; thử nghiệm đó vẫn có engine VideoDecode. Không suy loại MFT từ GPU backing. Không làm `Lock`, `Map` hay GPU→CPU→GPU trong preview. Staging/Map chỉ trong `render.verify` hoặc binary quality instrument riêng, không ở lượt RAM. File picker chỉ mở sau khi worker cũ đã join; không chạy decoder thứ hai.

## Sửa và sàng lọc

1. `presenter.blood`: VP thử tạo output view trực tiếp lên backbuffer BGRA, giữ nguyên kích thước, màu và 2 swap buffers; driver từ chối capability thì fallback trung gian. Không giữ output view qua Present. Giữ sample gốc và các view đến khi fence đã đạt sequence (query completion là đường drain lỗi), không dùng Flush làm chứng cứ hoàn thành. Nhánh trực tiếp bỏ một texture full frame và `CopyResource` mỗi frame.
2. `media.blood`: chọn `MF_LOW_LATENCY` cho H.264 High thuộc ba kích thước/tốc độ đã kiểm và không mâu thuẫn metadata SDR. Nếu không đủ điều kiện hoặc không thương lượng được, thu dọn reader/device trước khi mở lại theo đường chuẩn; chưa phát frame nào trong phiên bị loại. `--preview-standard` tắt low-latency. Không cưỡng ép pool size. Microsoft cảnh báo cờ này có thể ảnh hưởng chất lượng, nên không bật cho codec/profile ngoài phạm vi đã kiểm. Các lần `--stage-low-latency`/`--preview-test-low-latency` là thử nghiệm có chủ đích, không phải đường kiểm tra native type của mặc định.
   Mốc low-latency 4K60: S3 vẫn 13,05 MB RAM riêng / 70,30 MB commit; S4 giảm còn **119,95 / 340,40 MB** so với 219,84 / 448,94 MB. Texture array quan sát chuyển 12 → 11 slice (không đồng nghĩa biết toàn bộ pool decoder). S7 còn 130,49 MB RAM riêng; S8 57,20 MB, GPU per-PID về 0 trong cửa sổ lấy mẫu. Chênh lệch S4 xuất hiện trước khi VP/swap chain được tạo, nên không thể do bỏ texture BGRA.
3. Pilot 4K60 hai lượt/variant, thứ tự đảo: legacy P50 RAM riêng ~194 MB / GPU dedicated ~271 MB; direct ~193–194 / 238 MB; giữ DXVA nhưng bỏ cho phép hardware MFT ~191–194 / 238 MB (không chọn); low-latency + direct ~97–98 / 225 MB (chọn sau kiểm tra pixel/PTS); ép AMD ~610–612 / 291 MB, không thấy VideoDecode dương với counter đã dùng (loại, không kết luận software decode). Số pilot không thay cho A/B artifact cuối.

Tham chiếu: [D3D manager và DXVA](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-source-reader-d3d-manager), [hardware MFT khác DXVA](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-readwrite-enable-hardware-transforms), [MF_LOW_LATENCY](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-low-latency).

## A/B cuối — 0.1.0 gốc và 0.1.1 mặc định

Cả hai EXE chạy kèm **cùng** `vcruntime140.dll` 14.36.32532 (`69320f278d90efaaeb67e2a1b55e5b0543883125834c812c8d9c39676e0494fc`). Mode A, process mới, hai cặp mỗi profile theo thứ tự **A–B–B–A**. Không capture/readback/validation/debug layer; D3D flags 0x820 là BGRA + video support. Các lượt đều qua đúng 192/192/372 lần gọi Present theo profile, PTS tiến, có loop, pause/resume và stop. 80 mẫu giữa lượt mỗi ô, nominal 100 ms; P50 khoảng lấy mẫu 99,88–100,00 ms, P95 109,99–114,88 ms, max quan sát 120,03 ms. Dùng nearest rank trên các mẫu của từng nhóm, không tính percentile bằng cách cộng các percentile khác. MB là 1.000.000 byte.

| Profile | Private working set: gốc → mới (P50/P95/max) | Private commit: gốc → mới (P50/P95/max) | GPU dedicated: gốc → mới (P50/P95/max) | GPU shared: gốc → mới (P50/P95/max) |
|---|---:|---:|---:|---:|
| 720p30 | 48,29/50,59/50,59 → **40,77/41,85/41,85** | 118,80/121,75/121,75 → 109,06/110,39/110,39 | 41,26/41,26/41,26 → 35,88/35,88/35,88 | 16,24/16,26/16,26 → 16,18/16,18/16,18 |
| 4K30 | 177,12/188,73/191,92 → **85,23/96,76/99,46** | 432,00/444,09/447,22 → 283,19/307,25/310,44 | 271,18/271,18/271,18 → 225,23/225,23/225,23 | 26,79/26,79/26,79 → 26,66/26,66/26,66 |
| 4K60 | 168,82/212,48/216,91 → **97,74/120,58/123,19** | 415,13/465,80/470,04 → 295,46/331,61/331,98 | 271,20/271,21/271,21 → 225,23/225,26/225,26 | 39,44/39,51/39,51 → 26,66/39,24/39,24 |

- **Private working set P50 giữa lượt:** giảm 15,6% / 51,9% / 42,1%. Hai median từng lượt của gốc 4K60 dao động 143,30–193,45 MB; mới 96,85–97,74 MB. Không dùng kết quả lịch sử 191,20 MB thay baseline đồng thời.
- **Toàn lượt đo được** (gồm startup, pause/resume, loop, stop): private working set P50/P95/max gốc → mới: 720p30 `47,43/55,52/55,58 → 39,70/41,83/41,85`; 4K30 `177,12/208,83/208,97 → 84,14/99,87/104,43`; 4K60 `166,51/221,73/266,17 → 96,33/128,65/132,58`. Commit max quan sát 4K60 `507,98 → 342,70 MB`, dedicated GPU max `271,45 → 225,28 MB`. Không trim working set hay thêm process media.
- **Đổi nguồn trong cùng process** (mỗi bản một lượt, 720p30 → 4K60 sau teardown đầy đủ): P50 private working set ở phiên 4K60 `189,15 → 101,22 MB`, max toàn lượt `243,87 → 137,69 MB`. Cả hai phiên đều phát, loop và stop đúng số frame test.
- **CPU time toàn process theo lượt**, khoảng min–max gốc → mới: 720p30 625–656 → 641–734 ms; 4K30 625–750 → 688–938 ms; 4K60 984–1094 → 938–1031 ms. Ít lượt và khoảng đo chồng lấp; không kết luận CPU tốt hơn. CPU ở 720p30/4K30 có xu hướng tăng trong lần kiểm này. VideoDecode dương trong 40/40 mẫu giữa lượt của cả hai bản và cả ba profile.
- **Cadence / drops:** không mất mẫu hay lần gọi Present so với số kỳ vọng của clip test. Telemetry mới là khoảng cách giữa **hai lần Present trả về**; đây không phải frame-time scan-out. 4K60 có 37–41/369 khoảng vượt 1,5× cadence nguồn, max quan sát ~34,87 ms; loop gap proxy 26,49–31,73 ms. 720p30 có 3–4/189 và 4K30 0–3/189 khoảng vượt 1,5×. Gốc không có telemetry này, nên không suy cải thiện cadence hay bỏ frame hiển thị; dữ liệu pilot renderer legacy cùng telemetry có trong raw.

## Chất lượng và giới hạn

- Công cụ chất lượng chạy **riêng**: build Blood tạm sao từ source, copy backbuffer sang staging sau khi fence hoàn thành, lấy SHA-256 toàn BGRA trước Present và ghi PTS theo frame. Cả **756/756 frame** (192 + 192 + 372, gồm đoạn sau loop) của cấu hình mặc định 0.1.1 khớp SHA-256 và PTS của cấu hình legacy; không dùng EXE instrument cho bảng A/B. Kích thước render và backbuffer đúng 1280×720 hoặc 3840×2160; không hạ bit depth, FPS, crop hoặc resolution để thắng benchmark.
- ZIP giải nén sạch qua 25 smoke Win32/COM, 30 lượt async read/Flush, 3 profile preview, manual pause + lock/unlock mô phỏng, loop, replace sau drain, stop khi đã cấp read credit và lỗi input. Clip H.264 Main tách riêng chạy đúng fallback chuẩn (`variant=0`, 72 Present qua loop). Không phát sinh cảnh báo decoder thứ hai; bài này không mô phỏng driver treo.
- Chưa đạt 10 MB. S2 đã quanh 10 MB private working set trước reader; chi phí lớn còn lại phát sinh khi reader/driver giải mã frame đầu, cộng với hai buffer 4K cần cho flip. Cần ETW/GPUView hoặc trace allocation driver để chia phần commit còn giữ sau cleanup; không thể quy nó thành leak chỉ từ số RSS. Có thể thử tối ưu worker/pool theo decoder hoặc đường native format output khác, với kiểm tra driver, màu và cadence; không ép sample pool hoặc thu working set. Cần đo lại CPU và pacing trước khi khẳng định tối ưu năng lượng.
- Tất cả số ở đây là **A preview ẩn**. Không đo **B cửa sổ hiển thị** để tránh giành màn hình, hoặc **C wallpaper desktop**: Explorer chỉ thấy icon host, không có `WorkerW` phù hợp. Không nhận native 4K scan-out, độ mượt thực, tài nguyên compositor, năng lượng, soak dài, crash recovery hay mục tiêu RAM wallpaper.

## Tái hiện

```powershell
.\scripts\Build.ps1
.\scripts\Package.ps1 -SmokeCycles 25 -AsyncCycles 10
$corpus = Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus'
# Giải nén hai ZIP vào out/baseline-0.1.0 và out/optimized-0.1.1 trước A/B.
python -B scripts/OptimizeBench.py --exe out/optimized-0.1.1/Feather.exe --corpus $corpus --pairs 2 --out out/opt-ab-packaged-crt.json
python -B scripts/OptimizeTimeline.py --corpus $corpus --out out/opt-timeline-final.json
```

Raw logs: `out/opt-stages.json`, `out/opt-stages-low-latency.json`, `out/opt-candidates.json`, `out/opt-ab-packaged-crt.json`, `out/opt-replace.json`, `out/opt-timeline-final.json`, `out/opt-package-test.txt`, `out/opt-profile-fallback.txt`. `out/opt-ab-exploratory-system-crt.json` là lượt thăm dò, không dùng trong bảng vì 0.1.1 chạy với CRT hệ thống.
