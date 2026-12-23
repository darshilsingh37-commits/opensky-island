use crate::agent_loop;
use crate::fast_lane::RoomVad;
use crate::providers::transcribe_audio_wav;
use crate::state::AppState;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::{
    atomic::Ordering,
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

const TARGET_RATE: u32 = 16_000;
const PRE_ROLL_SAMPLES: usize = 4_800; // 300ms @ 16kHz
const MIN_VOICE_SAMPLES: usize = 5_120; // 320ms @ 16kHz
const MAX_VOICE_SAMPLES: usize = 128_000; // 8s @ 16kHz (snappy, prevents long hangs)
const END_SILENCE_MS: u64 = 550;

pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.input_devices() else {
        return Vec::new();
    };
    devs.filter_map(|d| d.name().ok()).collect()
}

fn is_virtual_cable(name: &str) -> bool {
    let low = name.to_lowercase();
    low.contains("vb-audio") || low.contains("cable output") || low.contains("virtual audio")
}

fn pick_input_device(preferred: &str) -> Option<(cpal::Device, String)> {
    let host = cpal::default_host();
    let pref = preferred.trim();
    if !pref.is_empty() {
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if let Ok(n) = d.name() {
                    if n.eq_ignore_ascii_case(pref) {
                        return Some((d, n));
                    }
                }
            }
        }
    }

    // Prefer Windows default unless it's a virtual cable and a real microphone exists.
    let default_dev = host.default_input_device();
    let default_name = default_dev.as_ref().and_then(|d| d.name().ok()).unwrap_or_default();
    if let Some(d) = default_dev {
        if !default_name.is_empty() && !is_virtual_cable(&default_name) {
            return Some((d, default_name));
        }
        if let Ok(devs) = host.input_devices() {
            for real in devs {
                if let Ok(n) = real.name() {
                    if !is_virtual_cable(&n) {
                        return Some((real, n));
                    }
                }
            }
        }
        return Some((d, default_name));
    }
    None
}

/// Encodes mono 16kHz `i16` PCM samples directly into an in-memory WAV buffer.
pub fn encode_wav_pcm16(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // PCM chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM format
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

/// Linearly resamples mono `f32` audio from `src_rate` to `16 kHz` PCM16.
fn resample_to_16k_i16(mono: &[f32], src_rate: u32, out: &mut Vec<i16>) {
    if mono.is_empty() || src_rate == 0 {
        return;
    }
    if src_rate == TARGET_RATE {
        out.extend(mono.iter().map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16));
        return;
    }
    let ratio = src_rate as f64 / TARGET_RATE as f64;
    let out_len = ((mono.len() as f64) / ratio).floor() as usize;
    out.reserve(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = mono.get(idx).copied().unwrap_or(0.0);
        let b = mono.get(idx + 1).copied().unwrap_or(a);
        let s = (a + (b - a) * frac).clamp(-1.0, 1.0);
        out.push((s * 32767.0) as i16);
    }
}

struct UtteranceState {
    vad: RoomVad,
    pre_roll: VecDeque<i16>,
    buffer: Vec<i16>,
    recording: bool,
    onset_hits: u8,
    last_loud_at: Instant,
    last_emit: Instant,
    last_transcribe_done: Instant,
    transcribing: bool,
    resample_tmp: Vec<i16>,
}

impl UtteranceState {
    fn new() -> Self {
        Self {
            vad: RoomVad::new(),
            pre_roll: VecDeque::with_capacity(PRE_ROLL_SAMPLES + 256),
            buffer: Vec::with_capacity(TARGET_RATE as usize * 6),
            recording: false,
            onset_hits: 0,
            last_loud_at: Instant::now(),
            last_emit: Instant::now(),
            last_transcribe_done: Instant::now() - Duration::from_secs(5),
            transcribing: false,
            resample_tmp: Vec::with_capacity(1024),
        }
    }

    fn reset(&mut self) {
        self.buffer.clear();
        self.recording = false;
        self.onset_hits = 0;
    }

    fn push_pre_roll(&mut self, samples: &[i16]) {
        for &s in samples {
            if self.pre_roll.len() >= PRE_ROLL_SAMPLES {
                self.pre_roll.pop_front();
            }
            self.pre_roll.push_back(s);
        }
    }
}

fn append_voice_trace(line: &str) {
    if let Some(base) = dirs::config_dir() {
        let dir = base.join("opensky-island");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join("agent.log"))
        {
            use std::io::Write;
            let _ = writeln!(f, "[{}] {}", crate::state::now_ms(), line);
        }
    }
}

fn spawn_transcription(app: AppHandle, state: Arc<AppState>, samples: Vec<i16>, ustate: Arc<Mutex<UtteranceState>>) {
    let dur_ms = (samples.len() as u64 * 1000) / TARGET_RATE as u64;
    let wav = encode_wav_pcm16(&samples, TARGET_RATE);
    let b64 = BASE64.encode(wav);
    let _ = app.emit("voice-status", serde_json::json!({ "status": "transcribing", "ms": dur_ms }));

    tauri::async_runtime::spawn(async move {
        let settings = state.settings.lock().unwrap().clone();
        let t0 = Instant::now();
        let res = transcribe_audio_wav(&state, &settings, &b64).await;
        let stt_ms = t0.elapsed().as_millis();
        {
            let mut u = ustate.lock().unwrap();
            u.transcribing = false;
            u.last_transcribe_done = Instant::now();
        }
        match res {
            Ok(Some(transcript)) => {
                append_voice_trace(&format!("stt audio={}ms stt={}ms ok=\"{}\"", dur_ms, stt_ms, transcript));
                let _ = app.emit("voice-status", serde_json::json!({ "status": "idle", "text": transcript }));
                let _ = app.emit("voice-command", transcript.clone());
                agent_loop::run_task_session(app, state, transcript).await;
            }
            Ok(None) => {
                append_voice_trace(&format!("stt audio={}ms stt={}ms ok=NONE", dur_ms, stt_ms));
                let _ = app.emit("voice-status", serde_json::json!({ "status": "idle", "text": "" }));
            }
            Err(e) => {
                append_voice_trace(&format!("stt audio={}ms stt={}ms err={}", dur_ms, stt_ms, e));
                let _ = app.emit("voice-status", serde_json::json!({ "status": "error", "error": e.to_string() }));
            }
        }
    });
}

fn handle_mono_block(
    mono: &[f32],
    src_rate: u32,
    app: &AppHandle,
    state: &Arc<AppState>,
    ustate: &Arc<Mutex<UtteranceState>>,
) {
    if state.mic_paused.load(Ordering::Relaxed) {
        return;
    }

    let forced_flush = state.voice_force_flush.swap(false, Ordering::SeqCst);
    let explicit_listen = state.voice_listening.load(Ordering::Relaxed);
    let continuous = state.settings.lock().unwrap().continuous_voice;
    let agent_busy = state.running.load(Ordering::Relaxed);

    let mut ready_samples: Option<Vec<i16>> = None;
    let mut emit_level: Option<(f32, bool)> = None;
    let mut started_now = false;

    {
        let mut u = ustate.lock().unwrap();
        let limit_peaks = !u.recording;
        let (loud, level) = u.vad.process_pcm_f32(mono, limit_peaks);

        if u.last_emit.elapsed() >= Duration::from_millis(50) {
            u.last_emit = Instant::now();
            emit_level = Some((level, loud || u.recording));
        }

        // Ignore audio while busy (unless user explicitly opened listening mode) or transcribing
        let can_capture = !u.transcribing
            && u.last_transcribe_done.elapsed() >= Duration::from_millis(350)
            && ((explicit_listen) || (continuous && !agent_busy));

        if !can_capture {
            if u.recording {
                u.reset();
            }
            // Still update pre-roll gently when idle
            u.resample_tmp.clear();
            resample_to_16k_i16(mono, src_rate, &mut u.resample_tmp);
            let tmp = std::mem::take(&mut u.resample_tmp);
            u.push_pre_roll(&tmp);
            u.resample_tmp = tmp;
        } else {
            u.resample_tmp.clear();
            resample_to_16k_i16(mono, src_rate, &mut u.resample_tmp);
            let tmp = std::mem::take(&mut u.resample_tmp);

            if !u.recording {
                u.push_pre_roll(&tmp);
                if loud {
                    u.onset_hits = u.onset_hits.saturating_add(1);
                    if u.onset_hits >= 2 {
                        u.recording = true;
                        u.last_loud_at = Instant::now();
                        let u_ref = &mut *u;
                        u_ref.buffer.clear();
                        u_ref.buffer.extend(u_ref.pre_roll.iter().copied());
                        started_now = true;
                    }
                } else {
                    u.onset_hits = 0;
                }
            } else {
                u.buffer.extend_from_slice(&tmp);
                if loud {
                    u.last_loud_at = Instant::now();
                }
                let silence_done = u.last_loud_at.elapsed() >= Duration::from_millis(END_SILENCE_MS);
                let max_hit = u.buffer.len() >= MAX_VOICE_SAMPLES;
                if forced_flush || silence_done || max_hit {
                    if u.buffer.len() >= MIN_VOICE_SAMPLES {
                        ready_samples = Some(std::mem::take(&mut u.buffer));
                        u.transcribing = true;
                    }
                    u.reset();
                }
            }
            u.resample_tmp = tmp;
        }
    }

    if let Some((level, speech)) = emit_level {
        let _ = app.emit("audio-level", serde_json::json!({ "level": level, "speech": speech }));
    }
    if started_now {
        let _ = app.emit("voice-status", serde_json::json!({ "status": "listening" }));
    }
    if let Some(samples) = ready_samples {
        spawn_transcription(app.clone(), state.clone(), samples, ustate.clone());
    }
}

/// Starts native Rust `cpal` microphone capture + adaptive `RoomVad` utterance detection
/// + Gemini audio transcription (zero reliance on flaky WebView2 `webkitSpeechRecognition`).
/// Automatically rebinds if the user selects a different microphone in Settings -> Voice.
pub fn start_audio_monitor(app: AppHandle, state: Arc<AppState>) {
    std::thread::spawn(move || {
        loop {
            let preferred = state.settings.lock().unwrap().mic_device.clone();
            let Some((device, dev_name)) = pick_input_device(&preferred) else {
                *state.active_mic_name.lock().unwrap() = "No microphone found".to_string();
                let _ = app.emit("voice-status", serde_json::json!({ "status": "error", "error": "No microphone found" }));
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            let Ok(config) = device.default_input_config() else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            *state.active_mic_name.lock().unwrap() = dev_name.clone();
            tracing::info!("Mic stream active: {} ({}Hz, {}ch, {:?})", dev_name, config.sample_rate().0, config.channels(), config.sample_format());

            let channels = config.channels().max(1) as usize;
            let src_rate = config.sample_rate().0;
            let ustate = Arc::new(Mutex::new(UtteranceState::new()));
            let err_fn = |err| tracing::warn!("cpal input stream error: {}", err);

            let stream = match config.sample_format() {
                cpal::SampleFormat::F32 => {
                    let app_c = app.clone();
                    let st_c = state.clone();
                    let u_c = ustate.clone();
                    device.build_input_stream(
                        &config.into(),
                        move |data: &[f32], _| {
                            let mono: Vec<f32> = data.chunks(channels).map(|c| {
                                let sum: f32 = c.iter().copied().sum();
                                sum / c.len().max(1) as f32
                            }).collect();
                            handle_mono_block(&mono, src_rate, &app_c, &st_c, &u_c);
                        },
                        err_fn,
                        None,
                    )
                }
                cpal::SampleFormat::I16 => {
                    let app_c = app.clone();
                    let st_c = state.clone();
                    let u_c = ustate.clone();
                    device.build_input_stream(
                        &config.into(),
                        move |data: &[i16], _| {
                            let mono: Vec<f32> = data.chunks(channels).map(|c| {
                                let sum: f32 = c.iter().map(|&s| s as f32 / 32768.0).sum();
                                sum / c.len().max(1) as f32
                            }).collect();
                            handle_mono_block(&mono, src_rate, &app_c, &st_c, &u_c);
                        },
                        err_fn,
                        None,
                    )
                }
                cpal::SampleFormat::U16 => {
                    let app_c = app.clone();
                    let st_c = state.clone();
                    let u_c = ustate.clone();
                    device.build_input_stream(
                        &config.into(),
                        move |data: &[u16], _| {
                            let mono: Vec<f32> = data.chunks(channels).map(|c| {
                                let sum: f32 = c.iter().map(|&s| (s as f32 - 32768.0) / 32768.0).sum();
                                sum / c.len().max(1) as f32
                            }).collect();
                            handle_mono_block(&mono, src_rate, &app_c, &st_c, &u_c);
                        },
                        err_fn,
                        None,
                    )
                }
                _ => {
                    std::thread::sleep(Duration::from_secs(3));
                    continue;
                }
            };

            let Ok(stream) = stream else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            if stream.play().is_err() {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }

            // Watch for mic_device changes in Settings -> Voice and rebuild stream live.
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let cur_pref = state.settings.lock().unwrap().mic_device.clone();
                if cur_pref != preferred {
                    drop(stream);
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_and_resample_valid() {
        let mono: Vec<f32> = (0..4800).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let mut out = Vec::new();
        resample_to_16k_i16(&mono, 48_000, &mut out);
        assert_eq!(out.len(), 1600);
        let wav = encode_wav_pcm16(&out, 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 1600 * 2);
    }

    #[tokio::test]
    #[ignore]
    async fn live_mic_and_stt_check() {
        let devs = list_input_devices();
        println!("MIC_DEVICES={:?}", devs);
        let picked = pick_input_device("").map(|(_, n)| n);
        println!("PICKED_MIC={:?}", picked);
        assert!(picked.is_some(), "No input microphone found");

        // Send 0.6s silence WAV -> strict JSON STT MUST return Ok(None) (no "00:00" hallucination)
        let silence = vec![0i16; 9600];
        let wav = encode_wav_pcm16(&silence, 16_000);
        let b64 = BASE64.encode(wav);
        let state = AppState::new();
        let settings = crate::state::AppSettings::load();
        let stt = transcribe_audio_wav(&state, &settings, &b64).await;
        println!("SILENCE_STT={:?}", stt);
        assert!(matches!(stt, Ok(None)), "Expected Ok(None) for silence, got {:?}", stt);
    }
}
