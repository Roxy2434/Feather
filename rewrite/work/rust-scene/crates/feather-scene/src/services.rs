use frame_audio::{
    AudioSpectrumSnapshot, SceneSoundPlayer, SmtcMediaMonitor, SoundLayerSpec,
    WasapiLoopbackCapture,
};
use frame_desktop_host::{CursorSnapshot, MonitorInfo, poll_left_mouse_button};
use frame_render::{GpuContext, SceneRenderer, ScriptSoundOp};

#[derive(Default)]
pub struct FrameServices {
    audio: Option<WasapiLoopbackCapture>,
    media: Option<SmtcMediaMonitor>,
    sound: Option<SceneSoundPlayer>,
    sound_specs: Vec<SoundLayerSpec>,
    media_revision: u64,
    cursor: Option<CursorSnapshot>,
    cursor_down: bool,
}

impl FrameServices {
    pub fn configure(&mut self, renderer: &mut SceneRenderer, held: bool) {
        if renderer.uses_audio() {
            self.audio
                .get_or_insert_with(WasapiLoopbackCapture::start)
                .set_paused(held);
        } else {
            self.audio = None;
        }
        if renderer.uses_media() {
            self.media.get_or_insert_with(|| {
                SmtcMediaMonitor::start_with_options(
                    frame_audio::MediaSourceFilter::All,
                    true,
                    false,
                )
            });
            self.media_revision = 0;
        } else {
            self.media = None;
        }

        let specs = renderer.take_sound_specs();
        let same = self.sound_specs.len() == specs.len()
            && self.sound_specs.iter().zip(&specs).all(|(old, new)| {
                old.name == new.name
                    && old.tracks == new.tracks
                    && old.start_silent == new.start_silent
                    && old.mode == new.mode
                    && old.delay_range == new.delay_range
            });
        if !same {
            if let Some(mut sound) = self.sound.take() {
                sound.stop();
            }
            self.sound =
                (!specs.is_empty()).then(|| SceneSoundPlayer::start(specs.clone(), 1.0, held));
        } else if let Some(sound) = self.sound.as_mut() {
            for (old, new) in self.sound_specs.iter().zip(&specs) {
                if old.volume != new.volume {
                    sound.set_layer_volume(&new.name, new.volume);
                }
            }
            renderer.adopt_sound_states(&sound.layer_states());
        }
        self.sound_specs = specs;
        self.after_frame(renderer);
    }

    pub fn set_paused(&mut self, held: bool, renderer: &SceneRenderer) {
        if let Some(audio) = self.audio.as_ref() {
            audio.set_paused(held);
        }
        if let Some(sound) = self.sound.as_mut() {
            sound.set_paused(held);
        }
        if held && self.cursor_down {
            renderer.release_cursor();
            self.cursor_down = false;
        }
    }

    pub fn before_frame(
        &mut self,
        renderer: &mut SceneRenderer,
        gpu: &GpuContext,
        monitor: &MonitorInfo,
        phase: f32,
        held: bool,
        candidate: bool,
    ) -> Option<(f32, f32)> {
        if let Some(audio) = self.audio.as_ref()
            && renderer.uses_audio()
        {
            renderer.set_audio_spectrum(if held {
                AudioSpectrumSnapshot::SILENT
            } else {
                audio.snapshot()
            });
        }
        if !held
            && let Some(media) = self.media.as_ref()
            && renderer.uses_media()
        {
            if candidate {
                renderer.dispatch_media(gpu, &media.latest());
            } else if let Some(snapshot) = media.snapshot_if_changed(&mut self.media_revision) {
                renderer.dispatch_media(gpu, &snapshot);
            }
        }
        renderer.fit_effect_targets(gpu, phase);
        if !renderer.needs_cursor_tracking() {
            return None;
        }
        let previous = self.cursor.as_ref().map(|cursor| cursor.screen_xy);
        if !held {
            frame_desktop_host::input::sample_cursor_snapshot_into(
                &mut self.cursor,
                std::slice::from_ref(monitor),
            );
        }
        let cursor = self.cursor.as_ref().filter(|cursor| cursor.over_desktop);
        let position = cursor.map(|cursor| cursor.normalized_xy);
        if !held {
            if let Some(cursor) = cursor
                && (previous != Some(cursor.screen_xy) || candidate)
            {
                renderer.dispatch_cursor_move(cursor.normalized_xy.0, cursor.normalized_xy.1);
            }
            if !candidate && renderer.needs_pointer_buttons() {
                let (down, clicked) = poll_left_mouse_button();
                if let Some((x, y)) = position {
                    if !self.cursor_down && (down || clicked) {
                        renderer.dispatch_cursor_down(x, y);
                    }
                    if !down && (self.cursor_down || clicked) {
                        renderer.dispatch_cursor_up(x, y);
                    }
                    renderer.set_pointer_buttons(down, clicked);
                    self.cursor_down = down;
                } else if self.cursor_down {
                    renderer.release_cursor();
                    self.cursor_down = false;
                }
            }
        }
        renderer.follow_cursor(position);
        position
    }

    pub fn after_frame(&mut self, renderer: &SceneRenderer) {
        let ops = renderer.take_sound_ops();
        let Some(sound) = self.sound.as_mut() else {
            return;
        };
        for op in ops {
            match op {
                ScriptSoundOp::Play(name) => sound.play(&name),
                ScriptSoundOp::Stop(name) => sound.stop_layer(&name),
                ScriptSoundOp::Pause(name) => sound.pause_layer(&name),
                ScriptSoundOp::Volume(name, volume) => sound.set_layer_volume(&name, volume),
            }
        }
        sound.tick();
        for (name, playing) in sound.playing_changes() {
            renderer.set_sound_playing(&name, playing);
        }
    }
}

impl Drop for FrameServices {
    fn drop(&mut self) {
        if let Some(sound) = self.sound.as_mut() {
            sound.stop();
        }
    }
}
