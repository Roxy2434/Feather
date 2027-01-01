# Frame-Rust integration

The separate Feather.Scene worker uses Frame-Rust v3.5.0, commit
f06192b2e2bab2151b9cd30eada92bef61f6a443, under GPL-3.0-only.
This source tree includes Frame-Rust and the Feather worker adapter under
crates/feather-scene, the Cargo lockfile, the GPL license, and the upstream
third-party notices. The Feather build script builds the worker from these
sources. The installed Frame-Rust executable is independent and is used for
comparison only.

Feather changed the Frame workspace membership and added APIs for retained
asset overrides and reporting texture failures. Runtime stock assets are
resolved from the local Wallpaper Engine installation.
