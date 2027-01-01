Keep the accepted core, old candidate, installed Feather and original dirty source untouched.
This isolated tree implements one Blood controller and explicit backend descriptors.
Blood0.0.24 compiler SHA2b3fdfa7fca5c2e0a0e9cb160685f385d90509bcd801a13ba0c875792c9d0555; Clang/LLD21.1.8,SDK22000,MSVC14.36.
Changed Blood packages require check/test/release. Rust check/test/release locked/offline.
UI remains local WebView2. No capture/readback in performance/release workers.
Tests stay background/hidden UI; no foreground/Explorer/display/privilege changes.
Parent owns packages/UI/Build; sole agent owns worker/reference only. Coordinate native sampling.
