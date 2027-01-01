mod controls;
mod live;
mod services;

use controls::Controls;
use frame_desktop_host::{
    SurfaceCompositionHint, WallpaperWindow, enumerate_monitors, probe_and_prepare_desktop,
};
use frame_render::{
    Dx12PresentationMode, GpuContext, GpuContextConfig, GpuPowerProfile, GraphicsBackendPreference,
    LiveImageProperty, SceneAssetSource, SceneMonitorSurface, SceneRenderer, WallpaperTarget,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GW_HWNDPREV, GetParent, GetWindow, GetWindowThreadProcessId,
    IsWindow, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WM_QUIT,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const FRAME_INTERVAL: Duration = Duration::from_nanos(1_000_000_000 / 30);
const ARCHIVE_LIMIT: u64 = frame_scene::MAX_PACKAGE_BYTES;

fn gpu_config() -> GpuContextConfig {
    GpuContextConfig {
        backend: GraphicsBackendPreference::Vulkan,
        dx12_presentation: Dx12PresentationMode::DirectCompositionVisual,
        power_profile: GpuPowerProfile::LowPower,
        allow_software_fallback: false,
    }
}

fn relative_path(name: &str) -> bool {
    !name.is_empty()
        && name.split(['/', '\\']).all(|part| {
            !part.is_empty()
                && !part.ends_with(['.', ' '])
                && !part.bytes().any(|b| b < 32 || b == b':')
        })
}

fn open_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new().read(true).share_mode(1).open(path)?;
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err(format!("expected a regular local file: {}", path.display()).into());
    }
    Ok(file)
}

fn script_count(value: &Value) -> Result<usize> {
    let mut count = 0;
    let mut bytes = 0;
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        if let Some(object) = value.as_object() {
            if let Some(script) = object.get("script").filter(|script| !script.is_null()) {
                let length = script.as_str().map_or(usize::MAX, str::len);
                if length > 256 * 1024 {
                    return Err("SceneScript source exceeds per-binding budget".into());
                }
                count += 1;
                bytes += length;
                if count > 320 || bytes > 32 * 1024 * 1024 {
                    return Err("SceneScript exceeds project source budget".into());
                }
            }
            stack.extend(object.values());
        } else if let Some(items) = value.as_array() {
            stack.extend(items);
        }
    }
    Ok(count)
}

struct Source {
    assets: SceneAssetSource,
    live: live::Bindings,
    scripts: usize,
    transform_only: HashSet<usize>,
    _manifest: File,
    _package: Option<File>,
}

impl Source {
    fn open(manifest: &Path) -> Result<Self> {
        let root = manifest.parent().ok_or("manifest has no parent")?;
        let mut bytes = Vec::new();
        let manifest_file = open_file(manifest)?;
        (&manifest_file).take(524_289).read_to_end(&mut bytes)?;
        if bytes.len() > 524_288 {
            return Err("manifest size limit exceeded".into());
        }
        let project: Value =
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?;
        if project["type"]
            .as_str()
            .is_none_or(|kind| !kind.eq_ignore_ascii_case("scene"))
        {
            return Err("expected Scene manifest".into());
        }
        let entry = project["file"]
            .as_str()
            .filter(|s| relative_path(s))
            .ok_or("invalid Scene entry")?
            .replace('\\', "/");
        let declared = root.join(&entry);
        let names_scene_json = declared
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
        let archive_path = declared.with_extension("pkg");
        let path = if names_scene_json && archive_path.exists() {
            archive_path
        } else {
            declared
        };
        let file = open_file(&path).map_err(|error| format!("open {}: {error}", path.display()))?;
        let we_assets = frame_scene::resolve_we_assets_dir(None);
        let (mut assets, lease) = match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("pkg") => {
                let pkg = frame_pkg::pkg::PkgFile::from_file(file, &path, ARCHIVE_LIMIT)?;
                let mut names = HashSet::new();
                for asset in pkg.entries() {
                    if !relative_path(&asset.raw_path)
                        || !names.insert(asset.normalized_path.to_lowercase())
                    {
                        return Err(format!(
                            "unsafe or duplicate package path: {}",
                            asset.raw_path
                        )
                        .into());
                    }
                }
                (
                    SceneAssetSource::from_package_file(pkg, root.into(), we_assets),
                    None,
                )
            }
            Some("json") => (
                SceneAssetSource::from_parts(None, Some(root.into()), we_assets),
                Some(file),
            ),
            _ => return Err("Scene entry must be PKG or JSON".into()),
        };
        let raw = if names_scene_json {
            assets.read_text(&entry)
        } else {
            assets.read_scene_json()
        }
        .ok_or("missing Scene JSON")?;
        let scene: Value = serde_json::from_str(&raw)?;
        let scripts = script_count(&scene)?;
        let objects = scene["objects"].as_array().ok_or("missing Scene objects")?;
        if objects.is_empty() || objects.len() > 256 {
            return Err("Scene object count outside 1–256".into());
        }
        let transform_only = objects
            .iter()
            .enumerate()
            .filter_map(|(index, object)| {
                let fields = object.as_object()?;
                fields
                    .keys()
                    .all(|key| {
                        matches!(
                            key.as_str(),
                            "id" | "name"
                                | "origin"
                                | "angles"
                                | "scale"
                                | "parallaxDepth"
                                | "visible"
                                | "parent"
                                | "attachment"
                        )
                    })
                    .then_some(index)
            })
            .collect();
        for object in objects {
            for (feature, missing) in [
                (
                    "particle",
                    object["particle"]
                        .as_str()
                        .is_some_and(|path| assets.read_text(path).is_none()),
                ),
                (
                    "model",
                    object["model"].as_str().is_some_and(|path| {
                        !path.to_ascii_lowercase().ends_with(".mdl")
                            && assets.read_text(path).is_none()
                    }),
                ),
                (
                    "sound",
                    object["sound"].as_array().is_some_and(|tracks| {
                        tracks.is_empty()
                            || tracks.iter().any(|track| {
                                track
                                    .as_str()
                                    .is_none_or(|path| assets.read_bytes(path).is_none())
                            })
                    }),
                ),
            ] {
                if missing {
                    return Err(format!("missing asset for Scene {feature}").into());
                }
            }
        }
        let mut material_documents = Vec::new();
        for object in objects {
            let referenced_material = if let Some(path) = object["image"].as_str() {
                let raw = assets
                    .read_text(path)
                    .ok_or_else(|| format!("missing model: {path}"))?;
                frame_scene::ModelDefinition::parse_str(&raw)?.material
            } else {
                object["sprite"].as_str().map(str::to_owned)
            };
            if let Some(material) = referenced_material {
                let raw = assets
                    .read_text(&material)
                    .ok_or_else(|| format!("missing material: {material}"))?;
                if let Ok(document) = serde_json::from_str::<Value>(&raw) {
                    material_documents.push(document);
                }
                if frame_scene::MaterialDefinition::parse_str(&raw)?
                    .passes
                    .is_empty()
                {
                    return Err(format!("missing material passes: {material}").into());
                }
            }
        }
        let live = if scripts == 0 {
            live::Bindings::from_scene(&scene, &material_documents)
        } else {
            live::Bindings::default()
        };
        assets.retain_live_layers(live.layers());
        Ok(Self {
            assets,
            live,
            scripts,
            transform_only,
            _manifest: manifest_file,
            _package: lease,
        })
    }
}

fn properties(bytes: &[u8]) -> Result<BTreeMap<String, Value>> {
    let wrapped: BTreeMap<String, Value> = serde_json::from_slice(bytes)?;
    wrapped
        .into_iter()
        .map(|(key, value)| {
            let inner = value.get("value").ok_or("missing property value")?;
            Ok((key, inner.clone()))
        })
        .collect()
}

fn check_report(renderer: SceneRenderer, source: &Source) -> Result<SceneRenderer> {
    let report = renderer.report();
    println!("{report:?}");
    let has_failure = report.skipped_layers.iter().any(|reason| {
        let index = reason
            .strip_prefix('[')
            .and_then(|entry| entry.split_once(']'))
            .and_then(|(index, _)| index.parse::<usize>().ok());
        let anchor = reason.ends_with("(kind=Other)")
            && index.is_some_and(|index| source.transform_only.contains(&index));
        !reason.ends_with("(visible=false)")
            && !reason.ends_with("(empty composition layer with no active effects)")
            && !anchor
    });
    if has_failure
        || !report.effects_skipped.is_empty()
        || !report.missing_textures.is_empty()
        || report.fallback_shaders_used != 0
        || report.scripts_loaded + report.scripts_with_reference_error.len() < source.scripts
    {
        return Err("Scene requires features or assets outside the qualified path".into());
    }
    Ok(renderer)
}

fn validate(manifest: &Path, payload: &[u8]) -> Result<()> {
    let mut source = Source::open(manifest)?;
    source
        .assets
        .set_user_property_overrides(properties(payload)?);
    let config = gpu_config();
    let gpu = GpuContext::new(GpuContext::create_instance(config), None, config)?;
    let renderer =
        SceneRenderer::load_offscreen_for_viewport(&gpu, &source.assets, Some((1280, 720)))?;
    check_report(renderer, &source)?;
    Ok(())
}

fn above(mut below: HWND, above: HWND) -> bool {
    for _ in 0..512 {
        // SAFETY: GetWindow checks the passed HWND and returns null at the top.
        below = unsafe { GetWindow(below, GW_HWNDPREV) };
        if below.is_null() {
            break;
        }
        if below == above {
            return true;
        }
    }
    false
}

struct Owner {
    hwnd: HWND,
    parent: HWND,
    icon: HWND,
    icon_host: HWND,
    shell_pid: u32,
}

impl Owner {
    fn check(&self) -> bool {
        // SAFETY: These APIs read HWND state and accept null/invalid handles.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(self.parent, &mut pid);
            pid == self.shell_pid
                && pid != 0
                && IsWindow(self.hwnd) != 0
                && IsWindow(self.parent) != 0
                && IsWindow(self.icon) != 0
                && GetParent(self.hwnd) == self.parent
                && GetParent(self.icon) == self.icon_host
                && if self.parent == self.icon_host {
                    above(self.hwnd, self.icon)
                } else {
                    above(self.parent, self.icon_host)
                }
        }
    }
}

fn pump_messages() -> bool {
    // SAFETY: Pump runs on the owning UI thread and MSG is initialized by PeekMessageW.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
            if msg.message == WM_QUIT {
                return false;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    true
}

enum SettingsFrame {
    Graph(Box<SceneRenderer>),
    Live { undo: Vec<(u64, LiveImageProperty)> },
}

fn desktop(manifest: &Path, controls: &Controls) -> Result<()> {
    let mut source = Source::open(manifest)?;
    let Some((revision, bytes)) = controls.properties(0)? else {
        return Err("missing initial settings".into());
    };
    let mut effective = properties(&bytes)?;
    source.assets.set_user_property_overrides(effective.clone());

    let _ = frame_desktop_host::enable_per_monitor_dpi_awareness();
    let target = probe_and_prepare_desktop()?;
    let mon = enumerate_monitors()?
        .into_iter()
        .find(|m| m.is_primary)
        .ok_or("missing primary monitor")?;
    let size = (mon.bounds.width(), mon.bounds.height());
    let (monitor, dpi) = (mon.handle, mon.dpi_x);
    let window = WallpaperWindow::create_embedded_with_visibility(
        mon.clone(),
        &target,
        SurfaceCompositionHint::LayeredChild,
        false,
    )?;
    let hwnd = window.hwnd_isize() as HWND;
    let parent = target.parent_hwnd.0 as HWND;
    let icon_host = target
        .snapshot
        .top_level_defview_owner
        .as_ref()
        .ok_or("icon host unavailable")?
        .0 as HWND;
    let mut shell_pid = 0;
    // SAFETY: target describes the shell HWNDs; APIs check HWNDs and write to a valid PID pointer.
    let icon = unsafe {
        GetWindowThreadProcessId(parent, &mut shell_pid);
        FindWindowExW(
            icon_host,
            null_mut(),
            windows_sys::w!("SHELLDLL_DefView"),
            null_mut(),
        )
    };
    let owner = Owner {
        hwnd,
        parent,
        icon,
        icon_host,
        shell_pid,
    };
    if !owner.check() {
        return Err("desktop ownership check failed".into());
    }
    let config = gpu_config();
    let instance = GpuContext::create_instance(config);
    // SAFETY: Both the surface and GPU are dropped before the wallpaper window.
    let target_surface = unsafe { GpuContext::create_surface_for_window(&instance, &window)? };
    let gpu = GpuContext::new(instance, Some(&target_surface), config)?;
    let surface = SceneMonitorSurface::new(
        &gpu,
        WallpaperTarget::Native(target_surface),
        size.0,
        size.1,
    )?;
    let build = |source: &Source| {
        check_report(
            SceneRenderer::load_for_viewport(&gpu, &source.assets, surface.format(), Some(size))?,
            source,
        )
    };
    let mut renderer = build(&source)?;
    let mut services = services::FrameServices::default();
    controls.write(0, 1);
    controls.write(17, 5);
    controls.write(1, renderer.report().ortho_size.0.into());
    controls.write(2, renderer.report().ortho_size.1.into());
    for (slot, value) in [
        (5, size.0.into()),
        (6, size.1.into()),
        (7, hwnd as u64),
        (8, parent as u64),
        (9, icon as u64),
        (34, size.0.into()),
        (35, size.1.into()),
        (43, monitor as u64),
        (44, dpi.into()),
        (46, icon_host as u64),
        (58, shell_pid.into()),
    ] {
        controls.write(slot, value);
    }

    let mut attempted = revision;
    let mut next = Instant::now();
    let mut last = next;
    let mut phase = Duration::ZERO;
    let mut presented_phase = Duration::ZERO;
    let mut held = false;
    let mut pending = None;
    let mut first = true;
    let mut count = 0;
    let mut graph_builds = 1;
    let mut live_applies = 0;
    controls.write(66, graph_builds);
    while !controls.wait_stop(0) && pump_messages() {
        if !owner.check() {
            return Err("desktop host changed".into());
        }
        // SAFETY: GetTickCount64 has no arguments and no caller preconditions.
        controls.write(28, unsafe { GetTickCount64() });
        let now = Instant::now();
        if !held {
            phase += now - last;
        }
        last = now;
        let pause = controls.requested_pause();
        if pause != held {
            held = pause;
            if held {
                phase = presented_phase;
            }
            services.set_paused(held, &renderer);
            controls.paused(held);
        }

        if let Some((revision, bytes)) = controls.properties(attempted)? {
            attempted = revision;
            let result = properties(&bytes).and_then(|settings| {
                if let (Some(edits), Some(undo)) = (
                    source.live.changes(&effective, &settings),
                    source.live.changes(&settings, &effective),
                ) && renderer.apply_live_image_properties(&edits)
                {
                    return Ok((settings, SettingsFrame::Live { undo }));
                }
                source.assets.set_user_property_overrides(settings.clone());
                let replacement = build(&source);
                source.assets.set_user_property_overrides(effective.clone());
                Ok((settings, SettingsFrame::Graph(Box::new(replacement?))))
            });
            match result {
                Ok(replacement) => pending = Some(replacement),
                Err(error) => {
                    eprintln!("settings revision {attempted} rejected: {error}");
                    controls.write(64, attempted);
                }
            }
            last = Instant::now();
        }

        if first || pending.is_some() || (!held && !renderer.is_strictly_static() && now >= next) {
            let candidate = matches!(pending.as_ref(), Some((_, SettingsFrame::Graph(_))));
            let frame = match pending.as_mut() {
                Some((_, SettingsFrame::Graph(frame))) => frame.as_mut(),
                _ => &mut renderer,
            };
            let cursor =
                services.before_frame(frame, &gpu, &mon, phase.as_secs_f32(), held, candidate);
            if let Err(error) = surface.render_scene_frame(&gpu, frame, phase.as_secs_f32(), cursor)
            {
                match pending.take() {
                    Some((_, SettingsFrame::Live { undo })) => {
                        assert!(renderer.apply_live_image_properties(&undo));
                    }
                    Some((_, SettingsFrame::Graph(_))) if !first => {}
                    _ => return Err(error.into()),
                }
                eprintln!("settings revision {attempted} failed to present: {error}");
                controls.write(64, attempted);
                continue;
            }
            presented_phase = phase;
            count += 1;
            controls.write(10, count);
            controls.write(11, (phase.as_nanos() / 100) as u64);
            if first {
                if !owner.check() {
                    return Err("desktop owner lost before reveal".into());
                }
                window.show(&target);
                if !owner.check() {
                    return Err("desktop owner lost on reveal".into());
                }
                services.configure(&mut renderer, held);
                controls.write(62, revision);
                controls.ready();
                first = false;
            }
            if let Some((settings, replacement)) = pending.take() {
                effective = settings;
                source.assets.set_user_property_overrides(effective.clone());
                match replacement {
                    SettingsFrame::Graph(frame) => {
                        renderer = *frame;
                        services.configure(&mut renderer, held);
                        graph_builds += 1;
                        controls.write(66, graph_builds);
                    }
                    SettingsFrame::Live { .. } => {
                        live_applies += 1;
                        controls.write(65, live_applies);
                    }
                }
                controls.write(62, attempted);
                controls.write(64, 0);
            }
            services.after_frame(&renderer);
            next = Instant::now() + FRAME_INTERVAL;
        }
        let timeout = if held || renderer.is_strictly_static() {
            40
        } else {
            next.saturating_duration_since(Instant::now())
                .as_millis()
                .clamp(1, 34) as u32
        };
        if controls.wait_stop(timeout) {
            break;
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let [mode, path, data] = args.as_slice() else {
        eprintln!(
            "usage: Feather.Scene.exe validate PROJECT PAYLOAD | desktop PROJECT CONTROL_BASE"
        );
        return 2.into();
    };
    let path = PathBuf::from(path);
    let data = data.to_string_lossy();
    let result = if mode == "validate" {
        validate(&path, data.as_bytes()).map_err(|error| (79, error))
    } else if mode == "desktop" {
        Controls::open(&data)
            .map_err(|error| (81, error.into()))
            .and_then(|controls| desktop(&path, &controls).map_err(|error| (76, error)))
    } else {
        return 2.into();
    };
    match result {
        Ok(()) => 0.into(),
        Err((code, error)) => {
            eprintln!("Scene: {error}");
            code.into()
        }
    }
}

#[cfg(test)]
mod tests;
