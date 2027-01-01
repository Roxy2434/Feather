// Local Wallpaper Engine videos use libmpv's shared audio/video clock.
use crate::{Control, desktop::Desktop, proxy_hns, verify_dll};
use frame_video::{MpvEventKind, MpvHandle, MpvLibrary};
use std::{path::Path, thread, time::{Duration, Instant}};

const POLL: Duration = Duration::from_millis(20);
const START_TIMEOUT: Duration = Duration::from_secs(8);

fn options(player: &MpvHandle, path: &Path, probe: bool) -> Result<(), Box<dyn std::error::Error>> {
    if !path.is_absolute() || !path.is_file() {
        return Err("WE Video expects a local file with an absolute path".into());
    }
    let format = match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("mp4") => "mov",
        Some("webm" | "mkv") => "matroska",
        _ => return Err("Unsupported WE Video container".into()),
    };
    for (key, value) in [
        ("config", "no"), ("load-scripts", "no"), ("autoload-files", "no"),
        ("access-references", "no"), ("demuxer", "lavf"), ("demuxer-lavf-format", format),
        ("demuxer-lavf-o", "protocol_whitelist=file"), ("sid", "no"), ("osc", "no"), ("osd-level", "0"),
        ("input-default-bindings", "no"), ("input-vo-keyboard", "no"), ("stop-screensaver", "no"),
        ("terminal", "no"), ("keep-open", "yes"), ("volume", "25"),
    ] {
        player.set_option_string(key, value)?;
    }
    if probe {
        player.set_option_string("vo", "null")?;
        player.set_option_string("ao", "null")?;
    } else {
        for (key, value) in [
            ("vo", "gpu"), ("gpu-api", "d3d11"), ("hwdec", "auto-safe"),
            ("ao", "wasapi"), ("loop-file", "inf"), ("mute", "yes"),
        ] {
            player.set_option_string(key, value)?;
        }
    }
    Ok(())
}

fn decoded(player: &MpvHandle) -> Option<(u64, u64, u64)> {
    let width = player.get_property_i64("video-out-params/w").filter(|size| *size > 0)?;
    let height = player.get_property_i64("video-out-params/h").filter(|size| *size > 0)?;
    let position = player.get_property_f64("time-pos").and_then(proxy_hns)?;
    (player.get_property_flag("vo-configured") == Some(true))
        .then_some((width as u64, height as u64, position))
}

fn audio_ready(player: &MpvHandle) -> bool {
    let tracks = player.get_property_i64("track-list/count").unwrap_or(0);
    let has_audio = (0..tracks.clamp(0, 256)).any(|index|
        player.get_property_string(&format!("track-list/{index}/type")).as_deref() == Some("audio"));
    !has_audio || player.get_property_string("current-ao").is_some_and(|driver| !driver.is_empty())
}

pub fn run(input: &str, base: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let control = base.map(|base| Control::open_marker(base, 6)).transpose()?;
    let dll = std::env::current_exe()?.with_file_name("libmpv-2.dll");
    verify_dll(&dll)?;
    let library = MpvLibrary::load(Some(&dll))?;
    let mut desktop = base.map(|_| Desktop::create()).transpose()?;
    let player = library.create_handle()?;
    options(&player, Path::new(input), base.is_none())?;
    if let Some(desktop) = &desktop {
        player.set_option_i64("wid", desktop.hwnd as i64)?;
    }
    player.initialize()?;
    player.command(&["loadfile", input, "replace"])?;
    let start = Instant::now();
    let mut ready = false;
    let mut paused = false;
    let mut last_owner_check = start;
    let mut last_volume = None;
    loop {
        if let (Some(control), Some(desktop)) = (&control, &mut desktop) {
            desktop.pump();
            if control.signalled(0) {
                return Ok(());
            }
            control.set(28, unsafe { crate::GetTickCount64() });
            if !ready || last_owner_check.elapsed() >= Duration::from_millis(250) {
                desktop.verify()?;
                last_owner_check = Instant::now();
                let (icon_host, shell_pid) = desktop.icon_owner();
                for (slot, value) in [
                    (5, desktop.width as u64), (6, desktop.height as u64),
                    (7, desktop.hwnd as u64), (8, desktop.parent as u64),
                    (9, desktop.icon as u64), (14, desktop.reattachments),
                    (46, icon_host), (58, shell_pid),
                ] {
                    control.set(slot, value);
                }
            }
            if ready {
                let volume = control.get(67).min(100);
                if last_volume != Some(volume) {
                    player.set_property_f64("volume", volume as f64)?;
                    player.set_property_flag("mute", volume == 0)?;
                    last_volume = Some(volume);
                }
                let pause = control.signalled(1);
                if pause != paused {
                    player.set_property_flag("pause", pause)?;
                    paused = pause;
                }
                if player.get_property_flag("pause") == Some(paused) {
                    if paused { control.signal(3); } else { control.reset(3); }
                }
            }
        }
        for event in player.drain_events_detailed() {
            match event {
                MpvEventKind::Shutdown => return Err("libmpv shut down".into()),
                MpvEventKind::EndFile { reason: 4, error } =>
                    return Err(format!("libmpv decoder or output failed ({error})").into()),
                _ => {}
            }
        }
        if let Some((width, height, position)) = decoded(&player) {
            if !ready && audio_ready(&player) {
                let audio = player.get_property_string("current-ao").unwrap_or_else(|| "none".into());
                println!("we-video width={width} height={height} audio={audio}");
                if let (Some(control), Some(desktop)) = (&control, &desktop) {
                    control.set(1, width);
                    control.set(2, height);
                    control.set(16, 1);
                    control.set(68, u64::from(audio == "wasapi"));
                    desktop.show();
                    control.signal(2);
                    ready = true;
                } else {
                    return Ok(());
                }
            }
            if let Some(control) = &control {
                control.set(11, position);
                control.set(18, 1);
            }
        }
        if !ready && start.elapsed() >= START_TIMEOUT {
            return Err("WE Video ready-timeout-78".into());
        }
        thread::sleep(POLL);
    }
}
