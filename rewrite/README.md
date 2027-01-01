# Feather Blood Rewrite

Windows x64 preview from 2027-01-01. The controller and the Web, Application, image, video and thumbnail paths use Blood. The Web UI uses WebView2. Scene and the optional Wallpaper Engine video worker use Rust.

## Run

Extract the Windows preview ZIP and start `Feather.exe`. Close any other Feather instance before selecting wallpaper. Web and the UI require Microsoft Edge WebView2 Runtime. Scene projects that reference Wallpaper Engine stock assets need a local Wallpaper Engine installation with those assets.

For the optional Wallpaper Engine video backend, place a compatible `libmpv-2.dll` next to `Feather.Mpv.exe`. The tested DLL has SHA-256 `CF0C240D16CB0C0761C700E9F1BA0A93F0722B77E2241B6521C1CD625665D069`.

## Build

Run `./Build.ps1 -Output <new-output-directory> -Toolchain <blood-tools-directory>` from this directory. The package build runs Blood check, test and release using Blood 0.0.24, Clang/LLD 21.1.8, Windows SDK 10.0.22000.0 and MSVC 14.36. Install Rust and make the locked dependencies available to Cargo for the offline Scene build.

Build the optional mpv worker from `mpv/worker/Cargo.toml` using `cargo build --manifest-path mpv/worker/Cargo.toml --locked --release`. Pass its executable to `Build.ps1` with `-MpvWorker` and pass the tested local DLL with `-MpvDll`. Choose an output directory on the DLL's volume because the script creates a hard link.

## Verification

The Blood build records report 28 app, 12 video and 2 thumbnail tests passed. Runtime checks covered local MP4, MKV and WebM video, Wallpaper Engine video with audio, Web settings and pause/resume, a confirmed Application launch, PNG and JPEG backgrounds, thumbnails, and a Scene with live settings and pause/resume. These are selected checks. Full Wallpaper Engine compatibility remains unverified.

The integrated Rust worker presented all 139 local Scene projects across the batch and targeted rerun. The three presets opened. See [Scene verification](verification/scene.md).
