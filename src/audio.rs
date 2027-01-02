use crate::models::{AudioConfig, SoundProfile};
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::num::{NonZeroU16, NonZeroU32};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiSound {
    Hover,
    Select,
    Back,
    Tab,
    Toggle,
    Filter,
    Favorite,
    Launch,
    Notify,
    ModalOpen,
    ModalClose,
    Achievement,
    LevelUp,
    ScanComplete,
    Error,
    Cleanup,
    Streak,
    WheelTick,
    WheelWin,
}

impl UiSound {
    pub const ALL: &'static [UiSound] = &[
        UiSound::Hover,
        UiSound::Select,
        UiSound::Back,
        UiSound::Tab,
        UiSound::Toggle,
        UiSound::Filter,
        UiSound::Favorite,
        UiSound::Launch,
        UiSound::Notify,
        UiSound::ModalOpen,
        UiSound::ModalClose,
        UiSound::Achievement,
        UiSound::LevelUp,
        UiSound::ScanComplete,
        UiSound::Error,
        UiSound::Cleanup,
        UiSound::Streak,
        UiSound::WheelTick,
        UiSound::WheelWin,
    ];

    pub fn label(self) -> &'static str {
        match self {
            UiSound::Hover => "Hover",
            UiSound::Select => "Select",
            UiSound::Back => "Back",
            UiSound::Tab => "Tab",
            UiSound::Toggle => "Toggle",
            UiSound::Filter => "Filter",
            UiSound::Favorite => "Favorite",
            UiSound::Launch => "Launch",
            UiSound::Notify => "Notify",
            UiSound::ModalOpen => "Modal Open",
            UiSound::ModalClose => "Modal Close",
            UiSound::Achievement => "Achievement",
            UiSound::LevelUp => "Level Up",
            UiSound::ScanComplete => "Scan Done",
            UiSound::Error => "Error",
            UiSound::Cleanup => "Cleanup",
            UiSound::Streak => "Streak",
            UiSound::WheelTick => "Wheel Tick",
            UiSound::WheelWin => "Wheel Win",
        }
    }
}

const SAMPLE_RATE: u32 = 44100;

pub struct AudioEngine {
    sink_handle: Option<MixerDeviceSink>,
    last_hover: Option<std::time::Instant>,
    last_sink_retry: Option<std::time::Instant>,
    cached_profile: Option<SoundProfile>,
    cached_buffers: HashMap<UiSound, Vec<f32>>,
}

impl AudioEngine {
    pub fn new() -> Self {
        let sink_handle = DeviceSinkBuilder::open_default_sink().ok();
        Self {
            sink_handle,
            last_hover: None,
            last_sink_retry: None,
            cached_profile: None,
            cached_buffers: HashMap::new(),
        }
    }

    fn ensure_profile_cache(&mut self, profile: SoundProfile) {
        if self.cached_profile == Some(profile) && !self.cached_buffers.is_empty() {
            return;
        }
        self.cached_buffers.clear();
        for &kind in UiSound::ALL {
            self.cached_buffers
                .insert(kind, synthesize_unit(kind, profile, SAMPLE_RATE));
        }
        self.cached_profile = Some(profile);
    }

    pub fn play(&mut self, kind: UiSound, cfg: &AudioConfig) {
        if !cfg.enabled || cfg.volume <= 0.005 {
            return;
        }
        match kind {
            UiSound::Hover => {
                if !cfg.play_on_hover {
                    return;
                }
                if let Some(prev) = self.last_hover
                    && prev.elapsed().as_millis() < 48
                {
                    return;
                }
                self.last_hover = Some(std::time::Instant::now());
            }
            UiSound::WheelTick => {
                if !cfg.play_on_click {
                    return;
                }
                if let Some(prev) = self.last_hover
                    && prev.elapsed().as_millis() < 24
                {
                    return;
                }
                self.last_hover = Some(std::time::Instant::now());
            }
            UiSound::Select
            | UiSound::Back
            | UiSound::Tab
            | UiSound::Toggle
            | UiSound::Filter
            | UiSound::Favorite
            | UiSound::ModalOpen
            | UiSound::ModalClose => {
                if !cfg.play_on_click {
                    return;
                }
            }
            UiSound::Launch | UiSound::WheelWin => {
                if !cfg.play_on_launch {
                    return;
                }
            }
            UiSound::Achievement | UiSound::LevelUp | UiSound::Streak => {
                if !cfg.play_on_achievement {
                    return;
                }
            }
            UiSound::Notify | UiSound::ScanComplete | UiSound::Error | UiSound::Cleanup => {
                if !cfg.play_on_alerts {
                    return;
                }
            }
        }

        if self.sink_handle.is_none() {
            let can_retry = self
                .last_sink_retry
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(5));
            if can_retry {
                self.last_sink_retry = Some(std::time::Instant::now());
                self.sink_handle = DeviceSinkBuilder::open_default_sink().ok();
            }
        }
        if self.sink_handle.is_none() {
            return;
        }

        self.ensure_profile_cache(cfg.profile);
        let Some(base) = self.cached_buffers.get(&kind) else {
            return;
        };
        let vol = cfg.volume.clamp(0.0, 1.0);
        let scaled: Vec<f32> = base.iter().map(|&s| (s * vol).clamp(-0.92, 0.92)).collect();
        let buf = SamplesBuffer::new(
            NonZeroU16::new(1).unwrap(),
            NonZeroU32::new(SAMPLE_RATE).unwrap(),
            scaled,
        );
        if let Some(ref handle) = self.sink_handle {
            let player = Player::connect_new(handle.mixer());
            player.append(buf);
            player.detach();
        }
    }
}

/// Deterministic white noise helper so UI clicks sound identical across runs.
struct NoiseGen(u64);
impl NoiseGen {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let bits = (self.0 >> 32) as u32;
        (bits as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Mix a subtle damped sine body into `buf` starting at `offset_s`.
/// Flat UI audio uses pure, dry, short envelopes with zero harsh sweeps or synth harmonics.
fn add_flat_tone(
    buf: &mut [f32],
    sr: u32,
    offset_s: f32,
    dur_s: f32,
    freq: f32,
    gain: f32,
    decay: f32,
) {
    let start = (offset_s * sr as f32) as usize;
    let len = (dur_s * sr as f32) as usize;
    let end = (start + len).min(buf.len());
    if start >= end {
        return;
    }
    let mut phase = 0.0f32;
    let fade_in = (0.0028 * sr as f32).max(1.0);
    for (i, sample) in buf[start..end].iter_mut().enumerate() {
        let t = i as f32 / len.max(1) as f32;
        phase += TAU * freq / sr as f32;
        let atk = (i as f32 / fade_in).min(1.0);
        let env = atk * (1.0 - t).powf(decay);
        *sample += phase.sin() * env * gain;
    }
}

/// Mix a short band-limited filtered noise tap for tactile matte clicks (zero tonal buzz).
#[allow(clippy::too_many_arguments)]
fn add_noise_tap(
    buf: &mut [f32],
    sr: u32,
    offset_s: f32,
    dur_s: f32,
    cutoff_hz: f32,
    hp_mix: f32,
    gain: f32,
    seed: u64,
) {
    let start = (offset_s * sr as f32) as usize;
    let len = (dur_s * sr as f32) as usize;
    let end = (start + len).min(buf.len());
    if start >= end {
        return;
    }
    let mut rng = NoiseGen(seed);
    let dt = 1.0 / sr as f32;
    let rc = 1.0 / (TAU * cutoff_hz.max(80.0));
    let alpha = dt / (rc + dt);
    let mut lp = 0.0f32;
    let mut prev_lp = 0.0f32;

    for (i, sample) in buf[start..end].iter_mut().enumerate() {
        let t = i as f32 / len.max(1) as f32;
        let raw = rng.next();
        lp += alpha * (raw - lp);
        let hp = lp - prev_lp;
        prev_lp = lp;
        let shaped = lp * (1.0 - hp_mix) + hp * hp_mix;
        let atk = (t / 0.08).min(1.0);
        let env = atk * (1.0 - t).powf(2.6);
        *sample += shaped * env * gain;
    }
}

pub fn synthesize_unit(kind: UiSound, profile: SoundProfile, sr: u32) -> Vec<f32> {
    // Profile character controls pitch center, click brightness, and noise ratio (all flat & understated!)
    let (pitch_scale, tap_cutoff, noise_gain, tone_gain) = match profile {
        SoundProfile::Flat => (1.00f32, 2200.0f32, 0.24f32, 0.14f32),
        SoundProfile::SoftMatte => (0.82f32, 1150.0f32, 0.20f32, 0.13f32),
        SoundProfile::Tactile => (1.08f32, 3400.0f32, 0.34f32, 0.11f32),
        SoundProfile::Crisp => (1.28f32, 4200.0f32, 0.18f32, 0.15f32),
    };

    let dur_s = match kind {
        UiSound::Hover => 0.022,
        UiSound::Select => 0.036,
        UiSound::Back => 0.044,
        UiSound::Tab => 0.030,
        UiSound::Toggle => 0.048,
        UiSound::Filter => 0.032,
        UiSound::Favorite => 0.16,
        UiSound::Launch => 0.34,
        UiSound::Notify => 0.19,
        UiSound::ModalOpen => 0.068,
        UiSound::ModalClose => 0.056,
        UiSound::Achievement => 0.44,
        UiSound::LevelUp => 0.62,
        UiSound::ScanComplete => 0.30,
        UiSound::Error => 0.18,
        UiSound::Cleanup => 0.26,
        UiSound::Streak => 0.36,
        UiSound::WheelTick => 0.028,
        UiSound::WheelWin => 0.56,
    };

    let total = (dur_s * sr as f32).ceil() as usize;
    let mut buf = vec![0.0f32; total];

    match kind {
        // Ultra-subtle flat matte tick
        UiSound::Hover => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.016,
                tap_cutoff * 0.9,
                0.65,
                noise_gain * 0.46,
                0x1101,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.018,
                420.0 * pitch_scale,
                tone_gain * 0.25,
                3.2,
            );
        }
        // Clean tactile UI click
        UiSound::Select => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.018,
                tap_cutoff,
                0.55,
                noise_gain * 0.95,
                0x2202,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.030,
                310.0 * pitch_scale,
                tone_gain * 0.95,
                2.8,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.018,
                620.0 * pitch_scale,
                tone_gain * 0.32,
                3.4,
            );
        }
        // Slightly lower muted tap for back/dismiss
        UiSound::Back => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.020,
                tap_cutoff * 0.65,
                0.4,
                noise_gain * 0.78,
                0x3303,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.038,
                225.0 * pitch_scale,
                tone_gain * 0.92,
                2.4,
            );
        }
        // Neutral soft detent for switching tabs
        UiSound::Tab => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.014,
                tap_cutoff * 1.1,
                0.7,
                noise_gain * 0.72,
                0x4404,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.024,
                510.0 * pitch_scale,
                tone_gain * 0.55,
                3.0,
            );
        }
        // Crisp two-stage micro switch click
        UiSound::Toggle => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.012,
                tap_cutoff * 1.05,
                0.6,
                noise_gain * 0.78,
                0x5505,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.016,
                440.0 * pitch_scale,
                tone_gain * 0.55,
                3.0,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.022,
                0.022,
                660.0 * pitch_scale,
                tone_gain * 0.62,
                2.8,
            );
        }
        // Featherlight dry filter tick
        UiSound::Filter => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.015,
                tap_cutoff * 1.25,
                0.8,
                noise_gain * 0.65,
                0x6606,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.022,
                580.0 * pitch_scale,
                tone_gain * 0.44,
                3.2,
            );
        }
        // Warm understated two-note chime
        UiSound::Favorite => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.012,
                tap_cutoff,
                0.5,
                noise_gain * 0.42,
                0x7707,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.09,
                440.0 * pitch_scale,
                tone_gain * 0.9,
                2.1,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.055,
                0.10,
                659.25 * pitch_scale,
                tone_gain * 0.95,
                2.0,
            );
        }
        // Grounded flat UI launch confirmation (soft thud + neutral fifth)
        UiSound::Launch => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.028,
                tap_cutoff * 0.6,
                0.3,
                noise_gain * 0.85,
                0x8808,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.16,
                165.0 * pitch_scale,
                tone_gain * 1.15,
                2.2,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.035,
                0.22,
                329.63 * pitch_scale,
                tone_gain * 0.95,
                1.9,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.105,
                0.22,
                493.88 * pitch_scale,
                tone_gain * 0.85,
                1.8,
            );
        }
        // Clean understated notification ping
        UiSound::Notify => {
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.085,
                523.25 * pitch_scale,
                tone_gain * 0.82,
                2.2,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.065,
                0.115,
                659.25 * pitch_scale,
                tone_gain * 0.78,
                2.1,
            );
        }
        // Soft rising card pop
        UiSound::ModalOpen => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.020,
                tap_cutoff * 0.85,
                0.45,
                noise_gain * 0.55,
                0x9909,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.038,
                290.0 * pitch_scale,
                tone_gain * 0.65,
                2.5,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.018,
                0.044,
                410.0 * pitch_scale,
                tone_gain * 0.60,
                2.4,
            );
        }
        // Soft falling card tuck
        UiSound::ModalClose => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.018,
                tap_cutoff * 0.6,
                0.4,
                noise_gain * 0.50,
                0xaa0a,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.032,
                360.0 * pitch_scale,
                tone_gain * 0.58,
                2.6,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.014,
                0.038,
                250.0 * pitch_scale,
                tone_gain * 0.58,
                2.5,
            );
        }
        // Clean dry flat triad for Achievement unlock
        UiSound::Achievement => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.014,
                tap_cutoff,
                0.5,
                noise_gain * 0.36,
                0xbb0b,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.14,
                523.25 * pitch_scale,
                tone_gain * 0.95,
                2.0,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.075,
                0.16,
                659.25 * pitch_scale,
                tone_gain * 0.95,
                1.9,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.155,
                0.27,
                783.99 * pitch_scale,
                tone_gain * 1.05,
                1.8,
            );
        }
        // Refined ascending 4-note UI cadence for Level Up
        UiSound::LevelUp => {
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.16,
                392.00 * pitch_scale,
                tone_gain * 0.95,
                2.0,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.085,
                0.18,
                493.88 * pitch_scale,
                tone_gain * 0.95,
                1.9,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.17,
                0.20,
                587.33 * pitch_scale,
                tone_gain * 0.95,
                1.9,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.255,
                0.35,
                783.99 * pitch_scale,
                tone_gain * 1.15,
                1.65,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.255,
                0.30,
                392.00 * pitch_scale,
                tone_gain * 0.55,
                1.9,
            );
        }
        // Crisp 2-beat check-done pulse
        UiSound::ScanComplete => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.012,
                tap_cutoff,
                0.5,
                noise_gain * 0.42,
                0xcc0c,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.10,
                440.0 * pitch_scale,
                tone_gain * 0.85,
                2.1,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.085,
                0.19,
                587.33 * pitch_scale,
                tone_gain * 0.95,
                1.9,
            );
        }
        // Soft muted double low knock for error (never harsh!)
        UiSound::Error => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.018,
                tap_cutoff * 0.42,
                0.25,
                noise_gain * 0.65,
                0xdd0d,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.075,
                210.0 * pitch_scale,
                tone_gain * 0.95,
                2.4,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.078,
                0.095,
                165.0 * pitch_scale,
                tone_gain * 0.92,
                2.3,
            );
        }
        // Subtle sweep-tap representing clean removal
        UiSound::Cleanup => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.095,
                tap_cutoff * 0.72,
                0.62,
                noise_gain * 0.68,
                0xee0e,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.09,
                0.15,
                349.23 * pitch_scale,
                tone_gain * 0.72,
                2.2,
            );
        }
        // Warm minimal 3-step ping for daily streak
        UiSound::Streak => {
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.11,
                440.0 * pitch_scale,
                tone_gain * 0.82,
                2.1,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.06,
                0.12,
                554.37 * pitch_scale,
                tone_gain * 0.82,
                2.0,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.12,
                0.22,
                659.25 * pitch_scale,
                tone_gain * 0.92,
                1.8,
            );
        }
        // Crisp roulette peg-click tick (tactile wooden/brass flapper)
        UiSound::WheelTick => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.011,
                tap_cutoff * 1.45,
                0.78,
                noise_gain * 0.95,
                0xff11,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.018,
                820.0 * pitch_scale,
                tone_gain * 0.82,
                3.6,
            );
            add_flat_tone(
                &mut buf,
                sr,
                0.0,
                0.012,
                1480.0 * pitch_scale,
                tone_gain * 0.35,
                4.2,
            );
        }
        // Bright celebratory chord when roulette wheel lands on winner
        UiSound::WheelWin => {
            add_noise_tap(
                &mut buf,
                sr,
                0.0,
                0.015,
                tap_cutoff * 1.2,
                0.55,
                noise_gain * 0.40,
                0xff22,
            );
            add_flat_tone(&mut buf, sr, 0.0, 0.22, 523.25 * pitch_scale, tone_gain * 0.95, 2.0);
            add_flat_tone(&mut buf, sr, 0.06, 0.24, 659.25 * pitch_scale, tone_gain * 0.92, 1.9);
            add_flat_tone(&mut buf, sr, 0.12, 0.28, 783.99 * pitch_scale, tone_gain * 0.95, 1.8);
            add_flat_tone(&mut buf, sr, 0.18, 0.36, 1046.50 * pitch_scale, tone_gain * 1.05, 1.7);
        }
    }

    // Soft limiter clamp
    for s in &mut buf {
        *s = s.clamp(-0.90, 0.90);
    }
    buf
}
