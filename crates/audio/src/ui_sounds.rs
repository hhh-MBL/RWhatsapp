//! Official WhatsApp Desktop UI & call sounds.
//!
//! Embedded 24 kHz 16-bit mono PCM WAVs extracted from WhatsApp Desktop
//! (`whatsapp_windows_ringtone_02.m4a`, `whatsapp_windows_hangup_01_705kbps.wav`,
//! `whatsapp_windows_pn_02.m4a`) plus crisp synthesized feedback tones for
//! message send and voice-note recording start/stop.
//!
//! Playback runs on a detached background thread with a short debounce so
//! bursts of messages never block the UI thread or spawn overlapping streams.

/// Discrete one-shot UI and call sound effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSound {
    /// Official WhatsApp Desktop incoming message / notification chime (`whatsapp_windows_pn_02`).
    IncomingMessage,
    /// Subtle pop when sending a message.
    MessageSent,
    /// Official WhatsApp Desktop call hangup / decline tone (`whatsapp_windows_hangup_01`).
    CallHangup,
    /// Crisp rising chime when voice-note recording starts.
    VoiceRecordStart,
    /// Crisp falling chime when voice-note recording stops.
    VoiceRecordStop,
}

#[cfg(not(target_family = "wasm"))]
const RINGTONE_WAV: &[u8] = include_bytes!("../assets/sounds/ringtone.wav");
#[cfg(not(target_family = "wasm"))]
const HANGUP_WAV: &[u8] = include_bytes!("../assets/sounds/hangup.wav");
#[cfg(not(target_family = "wasm"))]
const NOTIFICATION_WAV: &[u8] = include_bytes!("../assets/sounds/notification.wav");

/// Decode a 16-bit mono PCM WAV buffer into `(sample_rate, samples)`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn decode_pcm16_wav(bytes: &[u8]) -> Option<(u32, Vec<i16>)> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut offset = 12usize;
    let mut sample_rate = 0u32;
    let mut pcm: Option<Vec<i16>> = None;

    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        offset += 8;
        if offset + size > bytes.len() {
            break;
        }
        let chunk = &bytes[offset..offset + size];
        if id == b"fmt " && chunk.len() >= 16 {
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        } else if id == b"data" {
            let mut out = Vec::with_capacity(chunk.len() / 2);
            for pair in chunk.chunks_exact(2) {
                out.push(i16::from_le_bytes([pair[0], pair[1]]));
            }
            pcm = Some(out);
        }
        offset += size + (size & 1);
    }

    let samples = pcm?;
    if sample_rate == 0 || samples.is_empty() {
        return None;
    }
    Some((sample_rate, samples))
}

/// Linearly resample mono `i16` PCM from `src_rate` to `dst_rate`, with an optional gain.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn resample_pcm16(src: &[i16], src_rate: u32, dst_rate: u32, gain: f32) -> Box<[i16]> {
    if src.is_empty() || src_rate == 0 || dst_rate == 0 {
        return Box::new([]);
    }
    let out_len = ((src.len() as u64) * u64::from(dst_rate) / u64::from(src_rate)).max(1) as usize;
    let ratio = f64::from(src_rate) / f64::from(dst_rate);
    let mut out = Vec::with_capacity(out_len);
    let last = src.len() - 1;
    for i in 0..out_len {
        let pos = (i as f64) * ratio;
        let idx = (pos as usize).min(last);
        let next = (idx + 1).min(last);
        let frac = (pos - idx as f64) as f32;
        let v = f32::from(src[idx]) * (1.0 - frac) + f32::from(src[next]) * frac;
        out.push((v * gain).clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16);
    }
    out.into_boxed_slice()
}

/// Official WhatsApp Desktop incoming call ringtone resampled to `dst_rate`,
/// with a brief 0.6s silence pad at the end for clean looping.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn official_ringtone_samples(dst_rate: u32) -> Option<Box<[i16]>> {
    let (src_rate, src) = decode_pcm16_wav(RINGTONE_WAV)?;
    let resampled = resample_pcm16(&src, src_rate, dst_rate, 0.72);
    let pad = (dst_rate as usize) * 6 / 10;
    let mut out = Vec::with_capacity(resampled.len() + pad);
    out.extend_from_slice(&resampled);
    out.resize(out.len() + pad, 0);
    Some(out.into_boxed_slice())
}

#[cfg(not(target_family = "wasm"))]
fn synthesize_pop(dst_rate: u32, f_start: f64, f_end: f64, duration_ms: u32, gain: f64) -> Box<[i16]> {
    let len = ((u64::from(dst_rate) * u64::from(duration_ms)) / 1000).max(1) as usize;
    let mut out = Vec::with_capacity(len);
    let mut phase = 0.0f64;
    for i in 0..len {
        let t = i as f64 / len as f64;
        // Smooth exponential attack + decay envelope so there is never a click.
        let env = (t * 14.0).min(1.0) * (1.0 - t).powf(1.8);
        let freq = f_start + (f_end - f_start) * t;
        phase += std::f64::consts::TAU * freq / f64::from(dst_rate);
        let sample = (phase.sin() * env * gain * 32767.0).clamp(-32767.0, 32767.0) as i16;
        out.push(sample);
    }
    out.into_boxed_slice()
}

#[cfg(not(target_family = "wasm"))]
fn samples_for_ui_sound(sound: UiSound, dst_rate: u32) -> Box<[i16]> {
    match sound {
        UiSound::IncomingMessage => decode_pcm16_wav(NOTIFICATION_WAV)
            .map(|(r, s)| resample_pcm16(&s, r, dst_rate, 0.55))
            .unwrap_or_default(),
        UiSound::CallHangup => decode_pcm16_wav(HANGUP_WAV)
            .map(|(r, s)| resample_pcm16(&s, r, dst_rate, 0.70))
            .unwrap_or_default(),
        UiSound::MessageSent => synthesize_pop(dst_rate, 520.0, 780.0, 58, 0.16),
        UiSound::VoiceRecordStart => synthesize_pop(dst_rate, 587.3, 880.0, 75, 0.18),
        UiSound::VoiceRecordStop => synthesize_pop(dst_rate, 784.0, 523.2, 75, 0.18),
    }
}

/// Play a one-shot WhatsApp UI sound asynchronously without blocking the caller.
///
/// Silently ignored in tests or when no audio output device is available.
pub fn play_ui_sound(sound: UiSound) {
    #[cfg(all(not(target_family = "wasm"), not(test)))]
    {
        use cpal::traits::StreamTrait as _;
        use std::sync::{
            Arc,
            atomic::{AtomicBool, AtomicU64, Ordering},
        };
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        // Debounce rapid bursts (e.g., history sync or multiple messages in <220ms).
        static LAST_PLAY_MS: AtomicU64 = AtomicU64::new(0);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let prev = LAST_PLAY_MS.load(Ordering::Relaxed);
        if sound == UiSound::IncomingMessage && now_ms.saturating_sub(prev) < 250 {
            return;
        }
        LAST_PLAY_MS.store(now_ms, Ordering::Relaxed);

        let _ = std::thread::Builder::new()
            .name("rwhatsapp-ui-sound".into())
            .spawn(move || {
                let Ok(device) = crate::devices::select(None, false) else {
                    return;
                };
                let Ok((config, format)) = crate::call_device::default_config(&device, false) else {
                    return;
                };
                let rate = config.sample_rate;
                if rate == 0 {
                    return;
                }
                let samples = samples_for_ui_sound(sound, rate);
                if samples.is_empty() {
                    return;
                }
                let duration_ms = ((samples.len() as u64) * 1000 / u64::from(rate)) + 80;
                let done = Arc::new(AtomicBool::new(false));
                let done_cb = done.clone();
                let done_err = done.clone();
                let mut cursor = 0usize;

                let Ok(stream) = crate::call_device::build_output_stream(
                    &device,
                    &config,
                    format,
                    config.channels as usize,
                    move || {
                        if cursor < samples.len() {
                            let s = samples[cursor];
                            cursor += 1;
                            Some(s)
                        } else {
                            done_cb.store(true, Ordering::Release);
                            Some(0)
                        }
                    },
                    crate::call_device::SpeakerCounters {
                        pops: Arc::new(portable_atomic::AtomicU64::new(0)),
                        underruns: Arc::new(portable_atomic::AtomicU64::new(0)),
                    },
                    Arc::new(move || done_err.store(true, Ordering::Release)),
                ) else {
                    return;
                };

                if stream.play().is_err() {
                    return;
                }
                let deadline = std::time::Instant::now() + Duration::from_millis(duration_ms.min(3000));
                while !done.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(15));
                }
                // Let the last hardware buffer drain cleanly before dropping the stream.
                std::thread::sleep(Duration::from_millis(25));
                drop(stream);
            });
    }
    #[cfg(any(target_family = "wasm", test))]
    {
        let _ = sound;
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn official_whatsapp_sounds_decode_cleanly() {
        let (r1, s1) = decode_pcm16_wav(RINGTONE_WAV).expect("ringtone.wav must decode");
        assert_eq!(r1, 24_000);
        assert!(s1.len() > 24_000 * 5);

        let (r2, s2) = decode_pcm16_wav(HANGUP_WAV).expect("hangup.wav must decode");
        assert_eq!(r2, 24_000);
        assert!(s2.len() > 1000);

        let (r3, s3) = decode_pcm16_wav(NOTIFICATION_WAV).expect("notification.wav must decode");
        assert_eq!(r3, 24_000);
        assert!(s3.len() > 10_000);
    }
}
