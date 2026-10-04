//! Microphone capture with a small energy-based voice activity detector.
//! Produces 16 kHz mono f32 samples, which is what whisper expects.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use thiserror::Error;

use crate::config::WHISPER_SAMPLE_RATE;

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("no input device found; check microphone permissions and connections")]
    NoDevice,
    #[error("could not open the microphone: {0}")]
    Open(String),
    #[error("unsupported sample format {0:?}")]
    Format(cpal::SampleFormat),
}

#[derive(Debug, Clone)]
pub struct ListenOptions {
    /// Give up if nobody starts talking within this many seconds.
    pub wait_for_speech_secs: f32,
    /// Stop after this much silence once speech has started.
    pub pause_secs: f32,
    /// Hard limit on the recording length.
    pub max_secs: f32,
    /// RMS level that counts as speech (0–1). Raised automatically above the noise floor.
    pub level: f32,
}

impl Default for ListenOptions {
    fn default() -> Self {
        Self {
            wait_for_speech_secs: 8.0,
            pause_secs: 1.5,
            max_secs: 20.0,
            level: 0.02,
        }
    }
}

#[derive(Debug)]
pub struct Captured {
    /// 16 kHz mono.
    pub samples: Vec<f32>,
    pub seconds: f32,
    /// False when the wait timed out before anyone spoke.
    pub heard_speech: bool,
}

/// Record from the default microphone until the speaker pauses. Blocking;
/// call it from a blocking thread.
pub fn record(opts: &ListenOptions) -> Result<Captured, AudioError> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or(AudioError::NoDevice)?;
    let supported = device
        .default_input_config()
        .map_err(|e| AudioError::Open(e.to_string()))?;
    let channels = supported.channels() as usize;
    let rate = supported.sample_rate();
    let config: cpal::StreamConfig = supported.config();
    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let err_fn = |e: cpal::Error| tracing::warn!(error = %e, "input stream error");

    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _| {
                let _ = tx.send(downmix(data, channels));
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _| {
                let f: Vec<f32> = data.iter().map(|s| *s as f32 / i16::MAX as f32).collect();
                let _ = tx.send(downmix(&f, channels));
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _| {
                let f: Vec<f32> = data
                    .iter()
                    .map(|s| (*s as f32 - 32768.0) / 32768.0)
                    .collect();
                let _ = tx.send(downmix(&f, channels));
            },
            err_fn,
            None,
        ),
        other => return Err(AudioError::Format(other)),
    }
    .map_err(|e| AudioError::Open(e.to_string()))?;
    stream.play().map_err(|e| AudioError::Open(e.to_string()))?;

    let captured = run_vad(&rx, rate, opts);
    drop(stream);
    Ok(captured)
}

fn downmix(data: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return data.to_vec();
    }
    data.chunks(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Consume microphone chunks until the speaker pauses or a limit is hit.
fn run_vad(rx: &mpsc::Receiver<Vec<f32>>, rate: u32, opts: &ListenOptions) -> Captured {
    let started = Instant::now();
    let pre_roll_len = (rate as f32 * 0.4) as usize;
    let mut pre_roll: Vec<f32> = Vec::with_capacity(pre_roll_len);
    let mut recording: Vec<f32> = Vec::new();
    let mut speaking = false;
    let mut last_voice = Instant::now();
    let mut noise_floor = f32::MAX;
    let mut hp = HighPass::new(rate as f32, 100.0);

    loop {
        let chunk = match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => Vec::new(),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let chunk: Vec<f32> = chunk.into_iter().map(|s| hp.next(s)).collect();
        let level = rms(&chunk);
        if !chunk.is_empty() {
            noise_floor = noise_floor.min(level.max(0.001));
        }
        let threshold = opts.level.max(noise_floor * 3.0);
        let elapsed = started.elapsed().as_secs_f32();

        if !speaking {
            pre_roll.extend_from_slice(&chunk);
            if pre_roll.len() > pre_roll_len {
                let drop = pre_roll.len() - pre_roll_len;
                pre_roll.drain(..drop);
            }
            if level > threshold && !chunk.is_empty() {
                speaking = true;
                last_voice = Instant::now();
                recording.extend_from_slice(&pre_roll);
            } else if elapsed >= opts.wait_for_speech_secs {
                return Captured {
                    samples: Vec::new(),
                    seconds: 0.0,
                    heard_speech: false,
                };
            }
            continue;
        }

        recording.extend_from_slice(&chunk);
        if level > threshold {
            last_voice = Instant::now();
        }
        let recorded_secs = recording.len() as f32 / rate as f32;
        if last_voice.elapsed().as_secs_f32() >= opts.pause_secs || recorded_secs >= opts.max_secs {
            break;
        }
    }

    let samples = resample(&recording, rate, WHISPER_SAMPLE_RATE);
    let seconds = samples.len() as f32 / WHISPER_SAMPLE_RATE as f32;
    Captured {
        samples,
        seconds,
        heard_speech: true,
    }
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// One-pole high-pass filter: removes rumble and hum below `cutoff` Hz.
struct HighPass {
    alpha: f32,
    prev_in: f32,
    prev_out: f32,
}

impl HighPass {
    fn new(rate: f32, cutoff: f32) -> Self {
        let rc = 1.0 / (2.0 * std::f32::consts::PI * cutoff);
        let dt = 1.0 / rate;
        Self {
            alpha: rc / (rc + dt),
            prev_in: 0.0,
            prev_out: 0.0,
        }
    }

    fn next(&mut self, x: f32) -> f32 {
        let y = self.alpha * (self.prev_out + x - self.prev_in);
        self.prev_in = x;
        self.prev_out = y;
        y
    }
}

/// Linear-interpolation resampler. Plenty for speech going into whisper.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos.floor() as usize;
            let frac = (pos - idx as f64) as f32;
            let a = input[idx];
            let b = input.get(idx + 1).copied().unwrap_or(a);
            a + (b - a) * frac
        })
        .collect()
}

/// Write 16 kHz mono samples as a WAV file (for playback and debugging).
pub fn write_wav(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: WHISPER_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec).map_err(std::io::Error::other)?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16)
            .map_err(std::io::Error::other)?;
    }
    w.finalize().map_err(std::io::Error::other)
}

/// Read any WAV file into 16 kHz mono f32 samples.
pub fn read_wav(path: &std::path::Path) -> std::io::Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).map_err(std::io::Error::other)?;
    let spec = reader.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().filter_map(Result::ok).collect(),
        hound::SampleFormat::Int => {
            let max = (1u32 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .filter_map(Result::ok)
                .map(|s| s as f32 / max)
                .collect()
        }
    };
    let mono = downmix(&raw, spec.channels as usize);
    Ok(resample(&mono, spec.sample_rate, WHISPER_SAMPLE_RATE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_halves_length_from_32k_to_16k() {
        let input: Vec<f32> = (0..3200).map(|i| (i as f32 * 0.01).sin()).collect();
        let out = resample(&input, 32_000, 16_000);
        assert_eq!(out.len(), 1600);
    }

    #[test]
    fn rms_of_silence_is_zero() {
        assert_eq!(rms(&[0.0; 100]), 0.0);
    }

    #[test]
    fn downmix_averages_stereo_frames() {
        assert_eq!(downmix(&[1.0, 0.0, 0.5, 0.5], 2), vec![0.5, 0.5]);
    }
}
