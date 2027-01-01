use super::*;

#[test]
fn property_payload_and_asset_paths() {
    assert!(relative_path("materials\\sample.tex"));
    assert!(!relative_path("../sample.tex"));
    assert!(!relative_path("C:/sample.tex"));
    assert!(properties(br#"{"a":3}"#).is_err());
    assert_eq!(properties(br#"{"a":{"value":0.5}}"#).unwrap()["a"], 0.5);
}

#[test]
#[ignore = "requires a Vulkan adapter, the generated M4 fixtures, and installed WE stock assets"]
fn compare_scene_pixels() -> Result<()> {
    let fixtures =
        PathBuf::from(std::env::var_os("FEATHER_SCENE_FIXTURES").ok_or("expected fixture root")?);
    let config = gpu_config();
    let gpu = GpuContext::new(GpuContext::create_instance(config), None, config)?;
    let sample = |source: &mut Source, payload: &[u8], time: f32| -> Result<([u8; 4], [u8; 4])> {
        source
            .assets
            .set_user_property_overrides(properties(payload)?);
        let renderer = check_report(
            SceneRenderer::load_offscreen_for_viewport(&gpu, &source.assets, Some((128, 96)))?,
            source.scripts,
        )?;
        let image = renderer.render_to_rgba(&gpu, 128, 96, time, None)?;
        let pixel = |x: usize, y: usize| {
            image[(y * 128 + x) * 4..(y * 128 + x + 1) * 4]
                .try_into()
                .unwrap()
        };
        Ok((pixel(42, 40), pixel(83, 54)))
    };
    let mut orbit = Source::open(&fixtures.join("orbit/project.json"))?;
    assert_eq!(
        sample(&mut orbit, b"{}", 0.0)?,
        ([168, 62, 91, 255], [40, 122, 124, 255])
    );
    assert_eq!(
        sample(&mut orbit, br#"{"planetvisible":{"value":false}}"#, 0.0)?,
        ([18, 39, 75, 255], [40, 122, 124, 255])
    );
    assert_eq!(
        sample(&mut orbit, br#"{"moonopacity":{"value":1}}"#, 0.0)?,
        ([168, 62, 91, 255], [62, 205, 174, 255])
    );
    assert_eq!(
        sample(&mut orbit, br#"{"moontint":{"value":true}}"#, 0.0)?,
        ([168, 62, 91, 255], [112, 19, 37, 255])
    );

    let mut pulse = Source::open(&fixtures.join("pulse/project.json"))?;
    let time_zero = sample(&mut pulse, b"{}", 0.0)?;
    let time_one = sample(&mut pulse, b"{}", 1.0)?;
    let green = sample(&mut pulse, br#"{"pulsecolor":{"value":"0 1 0"}}"#, 1.0)?;
    let reverse = sample(&mut pulse, br#"{"mode":{"value":1}}"#, 0.0)?;
    assert_ne!(time_zero.1, time_one.1);
    assert_ne!(time_one.1, green.1);
    assert_eq!(time_one, reverse);
    assert!(sample(&mut pulse, br#"{"mode":{"value":2}}"#, 0.0).is_err());
    Ok(())
}

#[test]
#[ignore = "requires Vulkan, Windows Media Foundation, and generated continuation fixtures"]
fn continuation_features() -> Result<()> {
    let fixtures =
        PathBuf::from(std::env::var_os("FEATHER_SCENE_FEATURES").ok_or("expected fixture root")?);
    let config = gpu_config();
    let gpu = GpuContext::new(GpuContext::create_instance(config), None, config)?;
    let load = |feature: &str| -> Result<(Source, SceneRenderer)> {
        let source = Source::open(&fixtures.join(feature).join("project.json"))?;
        let renderer = check_report(
            SceneRenderer::load_offscreen_for_viewport(&gpu, &source.assets, Some((128, 96)))?,
            source.scripts,
        )?;
        Ok((source, renderer))
    };
    let draw = |r: &SceneRenderer, at| r.render_to_rgba(&gpu, 128, 96, at, None);
    let pixel = |data: &[u8], x: usize, y: usize| -> [u8; 4] {
        data[(y * 128 + x) * 4..(y * 128 + x + 1) * 4]
            .try_into()
            .unwrap()
    };

    let (source, live) = load("library/1001")?;
    let previous = source.assets.load_user_property_defaults();
    let mut changed = previous.clone();
    changed.insert("planetvisible".into(), Value::Bool(true));
    changed.insert("moonopacity".into(), Value::from(1.0));
    changed.insert("mooncolor".into(), Value::from("0 1 0"));
    let edits = source
        .live
        .changes(&previous, &changed)
        .ok_or("expected live image bindings")?;
    let before = draw(&live, 0.0)?;
    assert!(live.apply_live_image_properties(&edits));
    let after = draw(&live, 0.0)?;
    assert_eq!(pixel(&before, 42, 40), [18, 39, 75, 255]);
    assert_eq!(pixel(&after, 42, 40), [168, 62, 91, 255]);
    assert_eq!(pixel(&after, 83, 54), [0, 205, 0, 255]);
    let undo = source
        .live
        .changes(&changed, &previous)
        .ok_or("expected undo")?;
    assert!(live.apply_live_image_properties(&undo));
    assert_eq!(draw(&live, 0.0)?, before);

    let (_, multi) = load("multi")?;
    assert_eq!(multi.report().effect_passes_compiled, 2);
    assert_ne!(
        pixel(&draw(&multi, 0.0)?, 83, 54),
        pixel(&draw(&multi, 1.0)?, 83, 54)
    );

    let (_, composition) = load("composition")?;
    assert_eq!(composition.report().effect_passes_compiled, 1);
    let composed = draw(&composition, 0.0)?;
    let background = pixel(&composed, 0, 0);
    let planet = pixel(&composed, 42, 40);
    assert_eq!(background, [237, 216, 180, 255]);
    assert_eq!(planet, [87, 193, 164, 255]);

    let (_, stock) = load("composition-stock")?;
    assert_eq!(draw(&stock, 0.0)?, composed);
    let (_, reveal) = load("composition-script")?;
    assert_eq!(pixel(&draw(&reveal, 0.0)?, 0, 0), [18, 39, 75, 255]);
    assert_eq!(draw(&reveal, 1.0)?, composed);

    let (_, script) = load("particle-script")?;
    let (_, literal) = load("particle-green")?;
    let (_, fallback) = load("particle-fallback")?;
    assert_eq!(script.report().scripts_loaded, 1);
    assert_eq!(draw(&script, 0.5)?, draw(&literal, 0.5)?);
    assert_ne!(draw(&script, 0.5)?, draw(&fallback, 0.5)?);

    let (_, timeline) = load("timeline")?;
    assert_ne!(
        pixel(&draw(&timeline, 0.0)?, 83, 54),
        pixel(&draw(&timeline, 0.95)?, 83, 54)
    );

    let (_, features) = load("features")?;
    assert_eq!(features.report().particles_loaded, 1);
    assert_eq!(features.report().texts_loaded, 1);
    assert_eq!(features.report().scripts_loaded, 1);
    assert_eq!(features.report().sounds_loaded, 1);
    assert_eq!(features.report().lights_loaded, 1);
    assert!(features.uses_media());
    assert_ne!(draw(&features, 0.0)?, draw(&features, 1.0)?);
    let (_, mut media) = load("media")?;
    let before = draw(&media, 0.1)?;
    media.dispatch_media(
        &gpu,
        &frame_audio::MediaMetadataSnapshot {
            title: "Test snapshot".into(),
            ..Default::default()
        },
    );
    assert_ne!(draw(&media, 0.1)?, before);
    assert!(load("invalid-script").is_err());
    let (_, depth) = load("depth")?;
    assert_eq!(depth.report().models_3d_loaded, 2);
    let foreground = pixel(&draw(&depth, 0.0)?, 64, 48);
    assert!(foreground[0] > 150 && foreground[2] < 60, "{foreground:?}");

    let (_, sprite) = load("sprite")?;
    let red = pixel(&draw(&sprite, 0.0)?, 64, 48);
    let green = pixel(&draw(&sprite, 0.3)?, 64, 48);
    assert!(red[0] > red[1] && green[1] > green[0], "{red:?} {green:?}");

    let (_, spectrum) = load("spectrum")?;
    assert!(spectrum.uses_audio());
    spectrum.set_audio_spectrum(frame_audio::AudioSpectrumSnapshot::SILENT);
    let silent = pixel(&draw(&spectrum, 0.0)?, 64, 48);
    spectrum.set_audio_spectrum(frame_audio::AudioSpectrumSnapshot {
        left_64: [0.8; 64],
        right_64: [0.0; 64],
        peak: 0.8,
    });
    let reacting = pixel(&draw(&spectrum, 0.0)?, 64, 48);
    assert!(
        silent[0] == 0 && reacting[0] > 150,
        "{silent:?} {reacting:?}"
    );

    let (_, video) = load("video")?;
    assert_eq!(video.report().video_textures_loaded, 1);
    let start = draw(&video, 0.0)?;
    let mut moved = false;
    for frame in 1..20 {
        std::thread::sleep(Duration::from_millis(35));
        if draw(&video, frame as f32 / 24.0)? != start {
            moved = true;
            break;
        }
    }
    assert!(moved, "video texture never advanced");
    Ok(())
}
