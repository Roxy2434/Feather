use base64::{Engine, engine::general_purpose::STANDARD};
use frame_audio::{
    AudioSpectrumSnapshot, MediaMetadataSnapshot, MediaSourceFilter, SmtcMediaMonitor,
    WasapiLoopbackCapture,
};
use serde_json::{Value, json};

const AUDIO: u32 = 1;
const MEDIA: u32 = 2;
const MAX_COVER_BYTES: usize = 320 * 1024;

pub struct Inputs {
    audio: Option<WasapiLoopbackCapture>,
    media: Option<SmtcMediaMonitor>,
    cover_revision: Option<u64>,
}

#[unsafe(no_mangle)]
pub extern "C" fn feather_web_inputs_open(mask: u32) -> *mut Inputs {
    Box::into_raw(Box::new(Inputs {
        audio: (mask & AUDIO != 0).then(WasapiLoopbackCapture::start),
        media: (mask & MEDIA != 0)
            .then(|| SmtcMediaMonitor::start_with_options(MediaSourceFilter::All, true, false)),
        cover_revision: None,
    }))
}

/// # Safety
/// The caller passes a live handle from `feather_web_inputs_open` exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn feather_web_inputs_close(handle: *mut Inputs) {
    if !handle.is_null() {
        // SAFETY: open allocated this handle and the caller owns it exclusively.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// # Safety
/// The caller owns the live handle throughout this call and provides a writable output buffer of capacity bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn feather_web_inputs_read(handle: *mut Inputs, mask: u32, output: *mut u8, capacity: usize) -> usize {
    if handle.is_null() || output.is_null() {
        return 0;
    }
    // SAFETY: The worker reads and closes the handle from its window thread only.
    let inputs = unsafe { &mut *handle };
    let mut data = json!({});
    if mask & AUDIO != 0 {
        if let Some(audio) = &inputs.audio {
            data["audio"] = audio_json(audio.snapshot());
        }
    }
    let mut new_revision = None;
    if mask & MEDIA != 0 {
        if let Some(media) = &inputs.media {
            let snapshot = media.latest();
            let cover_changed = inputs.cover_revision != Some(snapshot.thumbnail_rev);
            if cover_changed {
                new_revision = Some(snapshot.thumbnail_rev);
            }
            data["media"] = media_json(&snapshot, cover_changed);
        }
    }
    let Ok(bytes) = serde_json::to_vec(&data) else { return 0; };
    if bytes.len() > capacity {
        return 0;
    }
    // SAFETY: length is within the caller's writable, independent buffer.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), output, bytes.len()); }
    if new_revision.is_some() {
        inputs.cover_revision = new_revision;
    }
    bytes.len()
}

fn audio_json(audio: AudioSpectrumSnapshot) -> Value {
    json!(audio.to_we_web_128().as_slice())
}

fn hex_color(rgb: [f32; 3]) -> String {
    let [r, g, b] = rgb.map(|c| (255.0 * c.clamp(0.0, 1.0)).round() as u8);
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn cover_uri(bytes: &[u8]) -> String {
    if bytes.len() > MAX_COVER_BYTES { return String::new(); }
    let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { "image/png" }
        else if bytes.starts_with(b"\xff\xd8\xff") { "image/jpeg" }
        else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { "image/gif" }
        else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") { "image/webp" }
        else if bytes.starts_with(b"BM") { "image/bmp" }
        else { return String::new(); };
    format!("data:{mime};base64,{}", STANDARD.encode(bytes))
}

fn media_json(media: &MediaMetadataSnapshot, cover_changed: bool) -> Value {
    let bounded = |value: &str| value.chars().take(256).collect::<String>();
    let mut data = json!({
        "status": {"enabled": true},
        "properties": {
            "title": bounded(&media.title), "artist": bounded(&media.artist), "subTitle": bounded(&media.sub_title),
            "albumTitle": bounded(&media.album_title), "albumArtist": bounded(&media.album_artist),
            "genres": "", "contentType": ""
        },
        "playback": {"state": media.state.as_we_u32()},
        "timeline": {"position": media.position_sec, "duration": media.duration_sec}
    });
    if cover_changed {
        let colors = media.cover.as_ref().map(|cover| cover.colors).unwrap_or_default();
        let art = media.thumbnail_bytes.as_deref().map(cover_uri).unwrap_or_default();
        data["thumbnail"] = json!({
            "thumbnail": art, "primaryColor": hex_color(colors.primary), "secondaryColor": hex_color(colors.secondary),
            "tertiaryColor": hex_color(colors.tertiary), "textColor": hex_color(colors.text),
            "highContrastColor": hex_color(colors.high_contrast)
        });
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use frame_audio::MediaPlaybackState;

    #[test]
    fn wallpaper_event_shapes() {
        let mut audio = AudioSpectrumSnapshot::default();
        audio.left_64[7] = 0.5;
        audio.right_64[4] = 0.25;
        let payload = audio_json(audio);
        assert_eq!(payload.as_array().unwrap().len(), 128);
        assert_eq!(payload[7], 0.5);
        assert_eq!(payload[68], 0.25);

        let snapshot = MediaMetadataSnapshot {
            title: String::from("Feather <test>"), state: MediaPlaybackState::Paused,
            position_sec: 2.0, duration_sec: 5.0, ..Default::default()
        };
        let first = media_json(&snapshot, true);
        assert_eq!(first["status"]["enabled"], true);
        assert_eq!(first["properties"]["title"], "Feather <test>");
        assert_eq!(first["playback"]["state"], 2);
        assert_eq!(first["timeline"]["position"], 2.0);
        assert_eq!(first["thumbnail"]["thumbnail"], "");
        assert!(media_json(&snapshot, false).get("thumbnail").is_none());
    }
}
