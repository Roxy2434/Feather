# 001 — Audit và Atlas

Source nằm ở thư mục gốc của cùng commit. Xem [báo cáo audit](../../ATLAS-AUDIT.md) để biết số đo, cách tái hiện và giới hạn. Atlas giảm RAM/VRAM trên clip Sparse, nhưng không đạt đối chiếu pixel; Feather vẫn mặc định phát nguyên bản.

- [Kế hoạch Atlas và đối chứng Pan](atlas-plan.json)
- [20 lượt benchmark tài nguyên](bench.json)
- [Đối chiếu ảnh và PTS của Atlas](quality.json) · [Hồi quy đường phát nguyên bản](quality-regression.json)
- [Log build](build.txt) · [Log hồi quy](regression.txt) · [Ca đầu vào lỗi](negative-tests.txt) · [PSNR qua codec](codec-psnr-summary.txt)
- [ZIP lab Windows x64](Feather-atlas-lab-win-x64.zip) · [SHA-256](Feather-atlas-lab-win-x64.zip.sha256) · [Smoke test từ ZIP](zip-smoke.txt)

ZIP này chỉ là build lab; không thay thế bản phát hành v0.1.1-dev.
