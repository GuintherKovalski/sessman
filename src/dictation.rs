//! Dictation: records the microphone while the mic button is on, then transcribes the audio
//! with a local Whisper model (whisper.cpp, Metal-accelerated). macOS only for now.
use std::path::PathBuf;

/// Whether dictation works on this platform; the mic button is hidden where it doesn't.
pub const AVAILABLE: bool = cfg!(target_os = "macos");

/// The Whisper model: large-v3-turbo, 5-bit quantized. Far more accurate than base (which it
/// replaced: base misheard too much), still fast with Metal. It is not bundled: the app offers
/// to download it on first use.
pub const MODEL_FILE: &str = "ggml-large-v3-turbo-q5_0.bin";

/// Models earlier versions downloaded; deleted once the current one is installed.
const OLD_MODEL_FILES: &[&str] = &["ggml-base.bin"];

pub fn model_path() -> PathBuf {
    crate::settings::config_dir().join("models").join(MODEL_FILE)
}

/// Where the model goes while it downloads, so a cut-off download is never taken for the model.
pub fn model_part_path() -> PathBuf {
    model_path().with_extension("bin.part")
}

/// Where to get the model.
pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin";

/// Size of the model, for the download prompt and its progress.
pub const MODEL_BYTES: u64 = 574_041_195;

/// Starts downloading the model with curl into [`model_part_path`]; poll the child, then
/// call [`finish_model_download`] once it exits.
pub fn start_model_download() -> Result<std::process::Child, String> {
    let part = model_part_path();
    if let Some(dir) = part.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    }
    std::process::Command::new("curl")
        .args(["--location", "--fail", "--silent", "--show-error", "--output"])
        .arg(&part)
        .arg(MODEL_URL)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("can't start curl: {e}"))
}

/// After curl exits: moves the finished download into place, or cleans up and says why it failed.
pub fn finish_model_download(mut child: std::process::Child, status: std::process::ExitStatus) -> Result<(), String> {
    let part = model_part_path();
    if !status.success() {
        let mut stderr = String::new();
        if let Some(mut e) = child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut stderr);
        }
        let _ = std::fs::remove_file(&part);
        let reason = stderr.trim();
        return Err(if reason.is_empty() { format!("download failed ({status})") } else { format!("download failed: {reason}") });
    }
    std::fs::rename(&part, model_path()).map_err(|e| format!("can't install the model: {e}"))?;
    if let Some(dir) = model_path().parent() {
        for old in OLD_MODEL_FILES {
            let _ = std::fs::remove_file(dir.join(old));
        }
    }
    Ok(())
}

/// Puts dictated text into the input at a character index, with a space before it when the text
/// before it doesn't end in whitespace. Returns the new input and the cursor after the text.
pub fn insert_at(input: &str, cursor: usize, text: &str) -> (String, usize) {
    let text = text.trim();
    let byte = input.char_indices().nth(cursor).map_or(input.len(), |(b, _)| b);
    let before = &input[..byte];
    if text.is_empty() {
        return (input.to_owned(), before.chars().count());
    }
    let space = if !before.is_empty() && !before.ends_with(char::is_whitespace) { " " } else { "" };
    let out = format!("{before}{space}{text}{}", &input[byte..]);
    (out, before.chars().count() + space.chars().count() + text.chars().count())
}

/// Maps a sample peak (0..1) to a meter level (0..1) on a decibel scale, -50 dB to 0 dB.
pub fn level_from_peak(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 50.0) / 50.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::{insert_at, level_from_peak};

    #[test]
    fn levels_are_on_a_decibel_scale() {
        assert_eq!(level_from_peak(0.0), 0.0);
        assert_eq!(level_from_peak(0.001), 0.0);
        assert!((level_from_peak(0.1) - 0.6).abs() < 1e-5);
        assert_eq!(level_from_peak(1.0), 1.0);
        assert_eq!(level_from_peak(4.0), 1.0);
    }

    #[test]
    fn inserts_into_empty_input_without_a_space() {
        assert_eq!(insert_at("", 0, "fix the test"), ("fix the test".to_owned(), 12));
    }

    #[test]
    fn adds_one_space_after_a_word_and_none_after_whitespace() {
        assert_eq!(insert_at("Please", 6, "refactor"), ("Please refactor".to_owned(), 15));
        assert_eq!(insert_at("Please ", 7, "refactor"), ("Please refactor".to_owned(), 15));
    }

    #[test]
    fn inserts_at_the_cursor_in_the_middle() {
        assert_eq!(insert_at("fix  now", 4, "it"), ("fix it now".to_owned(), 6));
        assert_eq!(insert_at("fix it", 6, "now"), ("fix it now".to_owned(), 10));
    }

    #[test]
    fn trims_text_and_ignores_empty_text() {
        assert_eq!(insert_at("a", 1, "  hello \n"), ("a hello".to_owned(), 7));
        assert_eq!(insert_at("a", 1, "   "), ("a".to_owned(), 1));
    }

    #[test]
    fn counts_characters_not_bytes() {
        // "ção" is 3 characters but 5 bytes; the cursor is after the 3rd character.
        assert_eq!(insert_at("ção", 3, "✨ x"), ("ção ✨ x".to_owned(), 7));
        assert_eq!(insert_at("ção", 1, "ok"), ("ç okão".to_owned(), 4));
    }

    #[test]
    fn cursor_past_the_end_appends() {
        assert_eq!(insert_at("ab", 99, "cd"), ("ab cd".to_owned(), 5));
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::model_path;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Whisper expects 16 kHz mono samples.
    const WHISPER_RATE: u32 = 16_000;

    /// An open microphone stream that collects mono samples until it is finished.
    pub struct Recorder {
        stream: cpal::Stream,
        samples: Arc<Mutex<Vec<f32>>>,
        rate: u32,
        /// Loudest sample since the last [`Recorder::take_level`], as f32 bits. Non-negative
        /// floats order like their bits, so the callback can `fetch_max` it.
        peak: Arc<AtomicU32>,
        started: Instant,
    }

    impl Recorder {
        pub fn start() -> Result<Self, String> {
            let device = cpal::default_host().default_input_device().ok_or("no microphone found")?;
            let supported = device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
            let (rate, channels) = (supported.sample_rate(), supported.channels() as usize);
            let config = supported.config();
            let samples = Arc::new(Mutex::new(Vec::new()));
            let peak = Arc::new(AtomicU32::new(0));
            let stream = match supported.sample_format() {
                SampleFormat::F32 => input_stream::<f32>(&device, &config, channels, &samples, &peak),
                SampleFormat::I16 => input_stream::<i16>(&device, &config, channels, &samples, &peak),
                SampleFormat::U16 => input_stream::<u16>(&device, &config, channels, &samples, &peak),
                other => Err(format!("unsupported microphone format {other:?}")),
            }?;
            stream.play().map_err(|e| format!("microphone: {e}"))?;
            Ok(Self { stream, samples, rate: rate.0, peak, started: Instant::now() })
        }

        /// How loud the microphone has been since the last call, 0..1 on a decibel scale
        /// (-50 dB and below is 0), and resets it.
        pub fn take_level(&self) -> f32 {
            let peak = f32::from_bits(self.peak.swap(0, Ordering::Relaxed));
            super::level_from_peak(peak)
        }

        pub fn elapsed(&self) -> Duration {
            self.started.elapsed()
        }

        /// Stops recording and returns the audio as 16 kHz mono.
        pub fn finish(self) -> Vec<f32> {
            drop(self.stream);
            let raw = std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner()));
            resample(&raw, self.rate, WHISPER_RATE)
        }
    }

    /// Builds an input stream that averages the channels of each frame into one mono sample.
    fn input_stream<T: SizedSample>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        channels: usize,
        samples: &Arc<Mutex<Vec<f32>>>,
        peak: &Arc<AtomicU32>,
    ) -> Result<cpal::Stream, String>
    where
        f32: FromSample<T>,
    {
        let (samples, peak) = (samples.clone(), peak.clone());
        device
            .build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    let mut loudest = 0.0f32;
                    if let Ok(mut out) = samples.lock() {
                        for frame in data.chunks(channels) {
                            let sum: f32 = frame.iter().map(|&s| f32::from_sample_(s)).sum();
                            let sample = sum / channels as f32;
                            loudest = loudest.max(sample.abs());
                            out.push(sample);
                        }
                    }
                    peak.fetch_max(loudest.to_bits(), Ordering::Relaxed);
                },
                |e| eprintln!("microphone error: {e}"),
                None,
            )
            .map_err(|e| format!("microphone: {e}"))
    }

    /// Linear resampling; plenty for speech.
    fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
        if from == to {
            return input.to_vec();
        }
        let step = from as f64 / to as f64;
        let len = (input.len() as f64 / step) as usize;
        (0..len)
            .map(|i| {
                let pos = i as f64 * step;
                let at = pos as usize;
                let a = input[at];
                let b = input.get(at + 1).copied().unwrap_or(a);
                a + (b - a) * (pos - at as f64) as f32
            })
            .collect()
    }

    /// Transcribes 16 kHz mono audio. Loads the model each time, so it runs on a worker thread.
    pub fn transcribe(samples: &[f32]) -> Result<String, String> {
        use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
        let path = model_path();
        let ctx = WhisperContext::new_with_params(&path.to_string_lossy(), WhisperContextParameters::default())
            .map_err(|e| format!("whisper: {e}"))?;
        let mut state = ctx.create_state().map_err(|e| format!("whisper: {e}"))?;
        // Beam search: slower than greedy but misses fewer words, and dictation clips are short.
        let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
        // Auto-detects the language, so Portuguese and English both work.
        params.set_language(None);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        state.full(params, samples).map_err(|e| format!("whisper: {e}"))?;
        let mut text = String::new();
        for segment in state.as_iter() {
            text.push_str(&segment.to_str_lossy().map_err(|e| format!("whisper: {e}"))?);
        }
        Ok(text.trim().to_owned())
    }

    #[cfg(test)]
    mod tests {
        use super::resample;

        #[test]
        fn resamples_to_the_target_length() {
            assert_eq!(resample(&[0.0; 48_000], 48_000, 16_000).len(), 16_000);
            assert_eq!(resample(&[0.5; 100], 16_000, 16_000), vec![0.5; 100]);
        }
    }
}

#[cfg(target_os = "macos")]
pub use imp::{Recorder, transcribe};

#[cfg(not(target_os = "macos"))]
pub struct Recorder;

#[cfg(not(target_os = "macos"))]
impl Recorder {
    pub fn start() -> Result<Self, String> {
        Err("dictation is only available on macOS for now".into())
    }

    pub fn finish(self) -> Vec<f32> {
        Vec::new()
    }

    pub fn take_level(&self) -> f32 {
        0.0
    }

    pub fn elapsed(&self) -> std::time::Duration {
        std::time::Duration::ZERO
    }
}

#[cfg(not(target_os = "macos"))]
pub fn transcribe(_samples: &[f32]) -> Result<String, String> {
    Err("dictation is only available on macOS for now".into())
}
