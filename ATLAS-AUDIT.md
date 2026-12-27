# Feather — audit đường phát và thử nghiệm Atlas

**Quyết định: giữ đường phát nguyên bản. Atlas một patch chỉ giữ làm thí nghiệm**, không tự chọn, không dùng trong `--preview`/`--open`. Bản dùng để đo là Windows x64, runtime Blood 0.0.24 `#2f887fb2`; Python, NumPy và FFmpeg chỉ dùng để tạo corpus, kiểm tra và đo.

## 1. Lõi hiện tại: chi phí ở đâu?

Đường thường: một async Media Foundation Source Reader, một D3D11 device, H.264 → mẫu NV12 (`IMFDXGIBuffer`) → D3D11 Video Processor → hai backbuffer BGRA8 DXGI. Không đọc khung hình về CPU. Driver không tạo được output view trực tiếp thì dùng một texture BGRA trung gian. Chỉ một read credit/khung đang xử lý; giữ mẫu qua fence/query hoàn tất, rồi mới trả mẫu. GPU source-read completion không phải scan-out.

Bảng dưới trích P50 từ **phép đo S0–S8 4K60 trước Atlas**, không dùng kết quả mới để gán hồi tố. MB thập phân.

| Mốc | Đường chuẩn: RAM riêng / commit | Low latency: RAM riêng / commit |
|---|---:|---:|
| S2: device + MF manager | 10,35 / 55,71 | 10,42 / 55,71 |
| S3: reader đã thương lượng | 12,98 / 71,52 | 13,05 / 70,30 |
| S4: nhận NV12 đầu tiên, **chưa có renderer** | **219,84 / 448,94** | **119,95 / 340,40** |
| S6: đang phát | 193,89 / 438,91 | 97,40 / 295,28 |
| S8: đã teardown, process còn sống | 170,25 / 384,86 | 57,20 / 225,91 |

S3→S4 là bước nhảy lớn nhất; ở low latency tăng **106,90 MB private working set** và **270,10 MB private commit**. GPU theo PID về 0 ở S8, RAM/commit chưa về S2. Chưa có trace allocation để phân bổ chính xác giữa MF, decoder, driver và heaps giữ lại, hoặc kết luận leak. Không có bằng chứng cho việc đổi ngôn ngữ để xử lý bước nhảy này. Nguồn: `out/opt-stages.json`, `out/opt-stages-low-latency.json`; [báo cáo 0.1.1](OPTIMIZATION-REPORT.md).

**Sửa trực tiếp:** trả sớm ba đối tượng chỉ dùng khi khởi tạo (`ID3D10Multithread`, attributes và requested media type); reader và app vẫn giữ các tham chiếu cần dùng. Fence đợi theo chặng 250 ms để kiểm tra device removal nếu event không tới; **timeout không bao giờ cho phép trả mẫu trên device còn sống**. Playback bình thường vẫn giữ cấu hình decoder và direct-backbuffer cũ. Thử cache output view tách riêng (`--preview-test-cached`): bỏ `GetBuffer` và tạo/hủy output view mỗi khung ở đường direct, nhưng chưa có lợi ích CPU đáng tin để đổi mặc định.

## 2. Prototype và đối chứng

- **Sparse**: video tổng hợp 3840×2160 @ 60 fps, 360 khung gồm một nền tĩnh và một vùng chuyển động. Planner quét toàn bộ Y/U/V đã giải mã, bao cả chroma và guard; vùng bao khác biệt `(1120,608)–(1600,832)` (tọa độ pixel x,y; không gồm cạnh phải/dưới). Patch encode **640×384**, chiếm **2,96%** diện tích gốc, guard 32 px. Chỉ phần trong guard được chép vào tọa độ đích.
- **Pan**: 360 khung cùng profile, camera pan trên test pattern; vùng bao thay đổi phủ hết 3840×2160, bị loại trước encode Atlas. Đối chứng vẫn phát nguyên bản.
- Runtime lab có đúng một decoder Atlas, một poster BGRA upload một lần, một target patch BGRA và hai backbuffer **3840×2160**. Để có đối chứng đơn giản, mỗi khung chép poster 4K rồi chép patch; bản này **không** giả vờ là sparse allocation của DWM. Một lần chép poster mang 33,18 MB dữ liệu BGRA logic, không phải số đo traffic vật lý.
- Run chất lượng tách riêng: đối chiếu SHA-256 toàn BGRA pre-Present và PTS, kể cả 12 khung sau loop. Khác checksum chỉ chứng minh không exact, không tự suy suy giảm cảm nhận. Run hiệu năng không bật staging/readback.

## 3. Kết quả và phạm vi

Windows 11 build 26300.10251, Ryzen 7 7840H, RTX 4060 Laptop. So hai đường trong **cùng EXE** và cùng CRT; bốn block ghép cặp, đảo thứ tự, tổng 20 lượt. Preview ẩn, mỗi lượt một process, cửa sổ mẫu 1,5–5,5 giây, 100 ms danh nghĩa (P95 khoảng giữa hai mẫu: 107–115 ms tùy lượt). Bảng là trung vị của P50 từng lượt; RAM P95 cũng là trung vị P95 từng lượt. Max là lớn nhất quan sát trên toàn các lượt. MB = 1.000.000 byte, không cộng các counter RAM/GPU.

| Clip / đường phát | RAM riêng P50 | RAM riêng P95 | RAM riêng max | Private commit P50 | GPU dedicated P50 | GPU shared P50 |
|---|---:|---:|---:|---:|---:|---:|
| Sparse nguyên bản | 69,98 | 70,04 | 70,31 | 274,12 | 225,23 | 26,66 |
| Sparse Atlas | **47,45** | **47,52** | **47,76** | **136,30** | **116,22** | **16,37** |
| Pan nguyên bản | 116,94 | 155,59 | 178,36 | 314,40 | 225,23 | 26,66 |

- **Giảm tài nguyên với Sparse:** trung bình hiệu ứng ghép cặp −32,19% RAM riêng, −50,18% commit, −48,40% GPU dedicated. Cận dưới một phía 95% cho mức tiết kiệm RAM riêng 32,07% và GPU dedicated 48,40% (t-bound trên bốn block, chỉ cho máy/fixture này). CI CPU cắt qua 0; không kết luận giảm CPU. Cache output view cũng không cho thấy cải thiện CPU nhất quán trên Sparse/Pan; RAM Sparse gần như không đổi và GPU dedicated bằng nhau. Cache chỉ giữ trong lab.
- **Chất lượng: FAIL**. Atlas khớp PTS **372/372** nhưng khác hash BGRA **372/372**; cache và đường nguyên bản khớp **744/744** trên hai fixture. Phép so riêng patch decode bằng FFmpeg với crop từ video gốc cho PSNR YUV trung bình **83,31 dB**, tức có khác biệt từ bước codec, trước presentation. Không đủ để quy toàn bộ lỗi hash BGRA cho codec hay để xếp chất lượng cảm nhận. Không dùng ảnh đã re-encode thay cho video gốc trong chế độ exact.
- **Cadence: chưa đủ để thông qua.** Tất cả lượt có 372 lần `Present` thành công, một vòng seek, và WDDM VideoDecode hoạt động theo PID. Sparse nguyên bản có 33–43/369 khoảng Present-return >1,5× cadence nguồn; Atlas có 40–48/369. Đây là chỉ báo pacing trước scan-out chứ không phải số frame thực sự rớt. Không đo native 4K scan-out, DWM desktop, điện năng, hoặc soak. RAM Atlas vẫn trên 10 MB.
- **Kết luận:** không đưa biến thể Atlas này vào runtime mặc định, dù giảm rõ RAM/VRAM. Nếu tiếp tục, trước hết cần candidate qua kiểm tra ảnh và thử composition giữ poster tĩnh thay vì chép cả frame; chỉ đo E4 sau khi chất lượng và timeline đã đạt. `Pan` giữ nguyên bản mà không tạo patch.

**Hồi quy sau sửa:** Blood 2/2 test; 10 smoke Win32/COM, 15 async read/Flush, loop/pause/resume/stop và đổi nguồn sau drain; đường nguyên bản khớp **756/756** hash BGRA + PTS với renderer legacy trên corpus 720p30/4K30/4K60. Ba ca lỗi Atlas (poster thiếu, poster sai size, media sai hình học) đều bị từ chối. `out/atlas-final/` có `build.txt`, `regression.txt`, `quality-regression.json`, `negative-tests.txt` và `codec-psnr.txt`.

EXE đã đo: `out/atlas-final/Feather.exe`, SHA-256 `f85e0a36150b0d546063d479a3884122b8d56c86b9cfa20f892e2e2ae1e78037`. CRT: `69320f278d90efaaeb67e2a1b55e5b0543883125834c812c8d9c39676e0494fc`. Dữ liệu: `out/atlas-final/{atlas-plan,quality,bench}.json`; `bench.json` có sample gốc, khoảng thời gian thực, per-run P50/P95/max, fingerprint và quyết định `REJECT_KEEP_ORIGINAL`. Build đo chất lượng có SHA riêng, ghi trong `quality.json`.

## Tái hiện

```powershell
$lab = Join-Path $env:LOCALAPPDATA 'FeatherDev\atlas-lab'
$corpus = Join-Path $env:LOCALAPPDATA 'FeatherDev\corpus'
$run = 'out/atlas-final'
python -B scripts/AtlasLab.py $lab
.\scripts\Build.ps1
# Dùng cùng vcruntime140.dll app-local đã xác minh từ ZIP v0.1.1-dev.
New-Item -ItemType Directory -Force $run | Out-Null
Copy-Item out/Feather.exe, out/optimized-0.1.1/vcruntime140.dll $run
python -B scripts/OptimizeTimeline.py --corpus $corpus --atlas-lab $lab --out "$run/quality.json"
# Exit 1 của phép so sánh kèm quality.json: có mismatch, vẫn đo tài nguyên của ứng viên.
python -B scripts/AtlasBench.py $lab --exe "$run/Feather.exe" --quality "$run/quality.json" --out "$run/bench.json"
.\scripts\Test.ps1 -Exe "$run/Feather.exe" -SmokeCycles 10 -AsyncCycles 5
```

Dùng FFmpeg 9.1, Python 3.11+ có NumPy, đúng toolchain ghim trong `scripts/Build.ps1`. `--atlas-test <atlas.mp4> <poster.bgra>` chỉ chạy ẩn và yêu cầu ABI lab 640×384 @ 60 fps với poster BGRA 4K đúng kích thước; không phải định dạng gói nội dung tổng quát. Planner không tự chuyển bất kỳ video người dùng nào; kết luận chỉ áp dụng cho hai fixture tổng hợp và topology chép poster đầy đủ này.
