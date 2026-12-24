//! Bass processing and analysis for VI Ultimate Radio audio (our captured station only).
//!
//! The 256-frame output blocks built by inject.rs are processed here on the audio thread:
//! - optional low-shelf bass boost (`bass_boost_db`, 0..12 dB): one low-pass copy per channel is added back
//!   scaled by (10^(dB/20) - 1), followed by a block peak limiter so the boosted block stays under 0 dBFS;
//! - multi-band fast analysis (A + D + B + C):
//!   * four band-pass filters per sample: sub 20-60 Hz, kick 60-120 Hz, low-mid 120-250 Hz and click
//!     1-6 kHz; each band has its own fast envelope follower (3-15 ms attack, 45-180 ms release) mapped on a
//!     dBFS scale (sub -44..-15, kick/low-mid -44..-14, click -42..-14 dBFS);
//!   * click transient (D): the click band's fast envelope minus its 0.25 s average -> kick/hat "click"
//!     trigger that still fires when the bass itself is a continuous wall; gated by low-end presence so
//!     cymbals in bass-less passages do not trigger;
//!   * short STFT (B): 1024-point Hann FFT every 128 samples (~375 hops/s, 21 ms window, 47 Hz bins) with a
//!     light HPSS step (subtract the 5-bin frequency median, keep percussive energy) and two-hop SuperFlux
//!     log-magnitude flux over bins 47..234 Hz; trailing 64-hop (171 ms) median/mean threshold, ratio
//!     1.8..5.0 -> `punch` envelope (8 ms attack / 60 ms release);
//!   * sustained `energy`: the sub/kick/low-mid RMS levels blended with a running-mean (~6 s) relative term,
//!     25 ms attack / 250 ms release (drives slow swells and the shake amount);
//!   * tempo / beat phase (C): the onset signal (max of punch and click) is kept for 4.1 s; every 64 blocks
//!     an autocorrelation over lags of 200..110 BPM gives the tempo and confidence; a beat clock fires a
//!     decaying `beat` pulse, re-synced by strong onsets;
//!   * `level` = 0.70 * energy + 0.40 * punch (clamped 0..1); the Snapshot also carries sub, kick, lowmid,
//!     click, beat, bpm and conf for the shake and the body-deformation groups.
//! - settings live in atomics: `bass_shake`, `bass_motion_blur`, `bass_shake_threshold`,
//!   `bass_shake_strength`, `bass_shake_buzz` (0..100%) and `bass_boost_db` (0..12 dB), loaded from
//!   vi_ultimate_radio.toml by `init()` / changed from the F8 menu and hotkeys. `bass_susp_strength`
//!   (25..125%, default 100) is validated here for the F8 state; the suspension pump itself lives in
//!   the Lua script. Non-finite input samples are
//!   sanitised so a bad block can never poison the filter/limiter state. Nothing here touches the game's
//!   audio engine or its radio volume setting.

use std::cell::UnsafeCell;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Once;

use crate::inject::FRAMES;

const SR: f32 = 48000.0;
const BOOST_CUTOFF_HZ: f32 = 90.0;
const FILTER_Q: f32 = 0.707_106_77;
pub const BOOST_MAX_DB: f32 = 12.0;
/// F8 Suspension slider range. The minimum is non-zero: the physical pump also keeps a parked car
/// awake so the game keeps calling the bass deformation update (0x52A5E00).
pub const SUSP_MIN_PCT: f32 = 25.0;
pub const SUSP_MAX_PCT: f32 = 125.0;
const LIMIT_CEIL: f32 = 0.99;
const LIMIT_RELEASE: f32 = 0.05;

// Analysis geometry. One audio block is 256 frames = 5.333 ms at 48 kHz (187.5 blocks/s).
const FFT_N: usize = 1024;
const HOP: usize = 128; // short STFT hop: 375 hops/s (2.667 ms)
const HOP_DT: f32 = HOP as f32 / SR;
const BLOCK_DT: f32 = FRAMES as f32 / SR;
const FLUX_BINS: usize = 5; // 1024-point FFT: bins 1..=5 = 47..234 Hz
const FLUX_LM_BINS: usize = FLUX_BINS + 2;
const FLUX_WIN: usize = 64; // trailing threshold window: 64 hops = 171 ms
const FLUX_WARMUP: u32 = 24;

// Envelope time constants (seconds).
const ENERGY_AGC_S: f32 = 6.0;
const ENERGY_ATTACK_S: f32 = 0.025;
const ENERGY_RELEASE_S: f32 = 0.25;
const PUNCH_ATTACK_S: f32 = 0.008;
const PUNCH_RELEASE_S: f32 = 0.060;

// Final blend: sustained low-end energy + transient punch.
const LEVEL_ENERGY_WEIGHT: f32 = 0.70;
const LEVEL_PUNCH_WEIGHT: f32 = 0.40;

// Onset mapping: ratio = flux / threshold; ratio 1.8 -> 0, 5.0 -> 1.
const FLUX_RATIO_LO: f32 = 1.8;
const FLUX_RATIO_HI: f32 = 5.0;
const FLUX_THRESHOLD_MIX: f32 = 0.25; // threshold = median + 0.25 * (mean - median)
const REL_GATE_ABS: f32 = 0.22; // absolute low-end level at which the relative term is fully open

// Tempo tracking.
const TEMPO_WIN: usize = 768; // 4.1 s of onset history
const TEMPO_MIN_LAG: usize = 56; // 200 BPM at 187.5 blocks/s
const TEMPO_MAX_LAG: usize = 102; // 110 BPM
const TEMPO_PERIOD: u32 = 64; // recompute every 64 blocks (~0.34 s)

static SHAKE_ON: AtomicBool = AtomicBool::new(true);
static MOTION_BLUR: AtomicBool = AtomicBool::new(true);
static THRESHOLD: AtomicU8 = AtomicU8::new(20);
static STRENGTH: AtomicU8 = AtomicU8::new(85);
static BUZZ: AtomicU8 = AtomicU8::new(60);
static BOOST_DB: AtomicU32 = AtomicU32::new(0); // f32 bits, 0.0 dB
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static RMS_BITS: AtomicU32 = AtomicU32::new(0);
static PUNCH_BITS: AtomicU32 = AtomicU32::new(0);
static SUB_BITS: AtomicU32 = AtomicU32::new(0);
static KICK_BITS: AtomicU32 = AtomicU32::new(0);
static LOWMID_BITS: AtomicU32 = AtomicU32::new(0);
static CLICK_BITS: AtomicU32 = AtomicU32::new(0);
static BEAT_BITS: AtomicU32 = AtomicU32::new(0);
static BPM_BITS: AtomicU32 = AtomicU32::new(0);
static CONF_BITS: AtomicU32 = AtomicU32::new(0);
static SEQ: AtomicU32 = AtomicU32::new(0);
// analyzer timing (diagnostics): total ns and block count since the last log line
static BASS_NS: AtomicU64 = AtomicU64::new(0);
static BASS_BLOCKS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn lowpass(freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * freq / SR;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Biquad {
            b0: (1.0 - cos) * 0.5 / a0,
            b1: (1.0 - cos) / a0,
            b2: (1.0 - cos) * 0.5 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }
    fn highpass(freq: f32, q: f32) -> Self {
        let w0 = 2.0 * PI * freq / SR;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        Biquad {
            b0: (1.0 + cos) * 0.5 / a0,
            b1: -(1.0 + cos) / a0,
            b2: (1.0 + cos) * 0.5 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }
    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// A band-pass made of a 2nd-order Butterworth high-pass followed by a 2nd-order low-pass.
#[derive(Clone, Copy)]
struct Band {
    hp: Biquad,
    lp: Biquad,
}
impl Band {
    fn new(lo: f32, hi: f32) -> Self {
        Band { hp: Biquad::highpass(lo, FILTER_Q), lp: Biquad::lowpass(hi, FILTER_Q) }
    }
    fn reset(&mut self) {
        self.hp.reset();
        self.lp.reset();
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.lp.process(self.hp.process(x))
    }
}

/// One-pole envelope follower on the block RMS of a band (per-block smoothing coefficients).
#[derive(Clone, Copy)]
struct Follower {
    env: f32,
    atk: f32,
    rel: f32,
}
impl Follower {
    fn new(atk_s: f32, rel_s: f32) -> Self {
        Follower { env: 0.0, atk: 1.0 - (-BLOCK_DT / atk_s).exp(), rel: 1.0 - (-BLOCK_DT / rel_s).exp() }
    }
    fn reset(&mut self) {
        self.env = 0.0;
    }
    #[inline]
    fn step(&mut self, x: f32) -> f32 {
        let c = if x > self.env { self.atk } else { self.rel };
        self.env += (x - self.env) * c;
        self.env
    }
}

struct Fft {
    cos: Vec<f32>,
    sin: Vec<f32>,
    rev: Vec<usize>,
}
impl Fft {
    fn new(n: usize) -> Fft {
        let bits = n.trailing_zeros();
        let rev = (0..n).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let cos = (0..n / 2).map(|i| (-2.0 * std::f64::consts::PI * i as f64 / n as f64).cos() as f32).collect();
        let sin = (0..n / 2).map(|i| (-2.0 * std::f64::consts::PI * i as f64 / n as f64).sin() as f32).collect();
        Fft { cos, sin, rev }
    }
    fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = re.len();
        for i in 0..n {
            let j = self.rev[i];
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = (self.cos[k * step], self.sin[k * step]);
                    let (a, b) = (start + k, start + k + len / 2);
                    let tr = re[b] * wr - im[b] * wi;
                    let ti = re[b] * wi + im[b] * wr;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            len <<= 1;
        }
    }
}

struct Dsp {
    boost_l: Biquad,
    boost_r: Biquad,
    sub: Band,
    kick: Band,
    lowmid: Band,
    click: Band,
    fol_sub: Follower,
    fol_kick: Follower,
    fol_lowmid: Follower,
    fol_click: Follower,
    click_slow: f32,
    click_slow_coef: f32,
    click_env: f32,
    click_atk: f32,
    click_rel: f32,
    // short STFT (1024 / hop 128)
    fft: Fft,
    win: Vec<f32>,
    ring: Vec<f32>,
    ring_pos: usize,
    hop_count: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    lm_prev1: [f32; FLUX_LM_BINS],
    lm_prev2: [f32; FLUX_LM_BINS],
    flux_hist: [f32; FLUX_WIN],
    flux_pos: usize,
    flux_sum: f32,
    flux_w: [f32; FLUX_BINS],
    hops: u32,
    punch_raw: f32,
    punch: f32,
    p_atk: f32,
    p_rel: f32,
    onset_max: f32,
    prev_onset: f32,
    // tempo
    onset_ring: [f32; TEMPO_WIN],
    onset_pos: usize,
    blocks: u32,
    bpm: f32,
    conf: f32,
    beat_phase: f32,
    beat_pulse: f32,
    // sustained energy
    mean_comb: f32,
    energy: f32,
    agc_coef: f32,
    e_atk: f32,
    e_rel: f32,
    limiter: f32,
    // outputs
    out_sub: f32,
    out_kick: f32,
    out_lowmid: f32,
    out_click: f32,
    out_punch: f32,
    out_beat: f32,
    out_bpm: f32,
    out_conf: f32,
}

/// Beat-clock re-sync gate: only a rising edge of the transient envelope counts as an onset.
/// A sustained high level (bass-heavy tracks keep punch above 0.35 for long stretches) must not
/// re-trigger the beat clock every block.
#[inline]
fn onset_resync(onset_now: f32, prev_onset: f32) -> bool {
    onset_now > 0.35 && onset_now > prev_onset + 0.06
}

/// Analyzer beat clock: a pulse fired once per beat at the measured tempo (`bpm`, when `conf` is
/// meaningful), with a soft phase lock to onset edges. A real beat onset near the predicted beat
/// nudges the phase toward it (and fires the pulse when it lands within 0.12 cycle); syncopated
/// hits outside the 0.28-cycle capture window (8th/16th-note 808 notes) are ignored so they cannot
/// double the pulse rate. Pure, unit-tested.
fn beat_clock_step(phase: &mut f32, pulse: &mut f32, dt: f32, bpm: f32, conf: f32, onset_edge: bool) -> f32 {
    if conf > 0.2 && bpm > 80.0 {
        let period = 60.0 / bpm;
        *phase += dt / period;
        if *phase >= 1.0 { *phase -= 1.0; *pulse = 1.0; }
        if onset_edge {
            let err = if *phase > 0.5 { *phase - 1.0 } else { *phase };
            if err.abs() < 0.28 {
                *phase -= 0.35 * err;
                if *phase < 0.0 { *phase += 1.0; }
                if err.abs() < 0.12 { *phase = 0.0; *pulse = 1.0; }
            }
        }
        *pulse *= (-dt / 0.09).exp();
    } else {
        *phase = 0.0;
        *pulse *= (-dt / 0.03).exp();
    }
    pulse.clamp(0.0, 1.0)
}

impl Dsp {
    fn ready() -> Self {
        let win = (0..FFT_N).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / FFT_N as f64).cos()) as f32).collect();
        let mut flux_w = [0.0f32; FLUX_BINS];
        for (i, w) in flux_w.iter_mut().enumerate() {
            let k = (i + 1) as f32;
            let f = k * SR / FFT_N as f32;
            *w = ((280.0 - f) / 90.0).clamp(0.0, 1.0);
        }
        Dsp {
            boost_l: Biquad::lowpass(BOOST_CUTOFF_HZ, FILTER_Q),
            boost_r: Biquad::lowpass(BOOST_CUTOFF_HZ, FILTER_Q),
            sub: Band::new(20.0, 60.0),
            kick: Band::new(60.0, 120.0),
            lowmid: Band::new(120.0, 250.0),
            click: Band::new(1000.0, 6000.0),
            fol_sub: Follower::new(0.015, 0.180),
            fol_kick: Follower::new(0.006, 0.090),
            fol_lowmid: Follower::new(0.006, 0.090),
            fol_click: Follower::new(0.003, 0.045),
            click_slow: 0.0,
            click_slow_coef: 1.0 - (-BLOCK_DT / 0.25).exp(),
            click_env: 0.0,
            click_atk: 1.0 - (-BLOCK_DT / 0.004).exp(),
            click_rel: 1.0 - (-BLOCK_DT / 0.045).exp(),
            fft: Fft::new(FFT_N),
            win,
            ring: vec![0.0; FFT_N],
            ring_pos: 0,
            hop_count: 0,
            re: vec![0.0; FFT_N],
            im: vec![0.0; FFT_N],
            lm_prev1: [0.0; FLUX_LM_BINS],
            lm_prev2: [0.0; FLUX_LM_BINS],
            flux_hist: [0.0; FLUX_WIN],
            flux_pos: 0,
            flux_sum: 0.0,
            flux_w,
            hops: 0,
            punch_raw: 0.0,
            punch: 0.0,
            p_atk: 1.0 - (-HOP_DT / PUNCH_ATTACK_S).exp(),
            p_rel: 1.0 - (-HOP_DT / PUNCH_RELEASE_S).exp(),
            onset_max: 0.0,
            prev_onset: 0.0,
            onset_ring: [0.0; TEMPO_WIN],
            onset_pos: 0,
            blocks: 0,
            bpm: 0.0,
            conf: 0.0,
            beat_phase: 0.0,
            beat_pulse: 0.0,
            mean_comb: 0.0,
            energy: 0.0,
            agc_coef: 1.0 - (-BLOCK_DT / ENERGY_AGC_S).exp(),
            e_atk: 1.0 - (-BLOCK_DT / ENERGY_ATTACK_S).exp(),
            e_rel: 1.0 - (-BLOCK_DT / ENERGY_RELEASE_S).exp(),
            limiter: 1.0,
            out_sub: 0.0,
            out_kick: 0.0,
            out_lowmid: 0.0,
            out_click: 0.0,
            out_punch: 0.0,
            out_beat: 0.0,
            out_bpm: 0.0,
            out_conf: 0.0,
        }
    }
    fn reset(&mut self) {
        self.boost_l.reset();
        self.boost_r.reset();
        self.sub.reset();
        self.kick.reset();
        self.lowmid.reset();
        self.click.reset();
        self.fol_sub.reset();
        self.fol_kick.reset();
        self.fol_lowmid.reset();
        self.fol_click.reset();
        self.click_slow = 0.0;
        self.click_env = 0.0;
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.hop_count = 0;
        self.lm_prev1 = [0.0; FLUX_LM_BINS];
        self.lm_prev2 = [0.0; FLUX_LM_BINS];
        self.flux_hist = [0.0; FLUX_WIN];
        self.flux_pos = 0;
        self.flux_sum = 0.0;
        self.hops = 0;
        self.punch_raw = 0.0;
        self.punch = 0.0;
        self.onset_max = 0.0;
        self.prev_onset = 0.0;
        self.onset_ring = [0.0; TEMPO_WIN];
        self.onset_pos = 0;
        self.blocks = 0;
        self.bpm = 0.0;
        self.conf = 0.0;
        self.beat_phase = 0.0;
        self.beat_pulse = 0.0;
        self.mean_comb = 0.0;
        self.energy = 0.0;
        self.limiter = 1.0;
        self.out_sub = 0.0;
        self.out_kick = 0.0;
        self.out_lowmid = 0.0;
        self.out_click = 0.0;
        self.out_punch = 0.0;
        self.out_beat = 0.0;
        self.out_bpm = 0.0;
        self.out_conf = 0.0;
    }
    fn flux_threshold(&self) -> f32 {
        let mut sorted = self.flux_hist;
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = sorted[FLUX_WIN / 2];
        let mean = self.flux_sum / FLUX_WIN as f32;
        med + FLUX_THRESHOLD_MIX * (mean - med)
    }

    /// One 128-sample hop of the short STFT: HPSS-lite percussive flux on the low bins -> punch envelope.
    fn run_hop(&mut self) {
        for i in 0..FFT_N {
            let idx = (self.ring_pos + i) % FFT_N;
            self.re[i] = self.ring[idx] * self.win[i];
            self.im[i] = 0.0;
        }
        self.fft.run(&mut self.re, &mut self.im);
        let mut mag = [0.0f32; FLUX_LM_BINS + 2];
        for (k, m) in mag.iter_mut().enumerate() {
            *m = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt();
        }
        let mut cur_lm = [0.0f32; FLUX_LM_BINS];
        for (k, slot) in cur_lm.iter_mut().enumerate() {
            let mut nb = [0.0f32; 5];
            for (j, n) in nb.iter_mut().enumerate() {
                let idx = (k + j).saturating_sub(2).min(FLUX_LM_BINS + 1);
                *n = mag[idx];
            }
            nb.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let perc = (mag[k] - nb[2]).max(0.0);
            *slot = (1.0 + 100.0 * perc).ln();
        }
        let mut flux = 0f32;
        for k in 1..=FLUX_BINS {
            let reference = self.lm_prev2[k - 1].max(self.lm_prev2[k]).max(self.lm_prev2[k + 1]);
            let diff = cur_lm[k] - reference;
            if diff > 0.0 {
                flux += diff * self.flux_w[k - 1];
            }
        }
        self.lm_prev2 = self.lm_prev1;
        self.lm_prev1 = cur_lm;
        self.flux_sum -= self.flux_hist[self.flux_pos];
        self.flux_hist[self.flux_pos] = flux;
        self.flux_sum += flux;
        self.flux_pos = (self.flux_pos + 1) % FLUX_WIN;
        self.flux_sum = self.flux_sum.max(0.0);
        let threshold = self.flux_threshold().max(1e-6);
        let ratio = flux / threshold;
        let first = self.hops == 0;
        self.hops = self.hops.saturating_add(1);
        let raw = ((ratio - FLUX_RATIO_LO) / (FLUX_RATIO_HI - FLUX_RATIO_LO)).clamp(0.0, 1.0);
        self.punch_raw = if first || self.hops <= FLUX_WARMUP { 0.0 } else { raw };
        let c = if self.punch_raw > self.punch { self.p_atk } else { self.p_rel };
        self.punch += (self.punch_raw - self.punch) * c;
        if self.punch > self.onset_max { self.onset_max = self.punch; }
    }

    /// Tempo from the autocorrelation of the onset history (lags of 200..110 BPM).
    fn update_tempo(&mut self) {
        let mut x = [0.0f32; TEMPO_WIN];
        for (i, v) in x.iter_mut().enumerate() {
            *v = self.onset_ring[(self.onset_pos + i) % TEMPO_WIN];
        }
        let mean = x.iter().sum::<f32>() / TEMPO_WIN as f32;
        for v in x.iter_mut() { *v -= mean; }
        let mut e0 = 0.0f32;
        for v in &x { e0 += v * v; }
        if e0 < 1e-6 {
            self.conf *= 0.5;
            return;
        }
        let ac = |lag: usize| -> f32 {
            let mut s = 0.0f32;
            let mut ea = 0.0f32;
            let mut eb = 0.0f32;
            for i in 0..(TEMPO_WIN - lag) {
                let a = x[i];
                let b = x[i + lag];
                s += a * b;
                ea += a * a;
                eb += b * b;
            }
            s / (ea * eb).sqrt().max(1e-9)
        };
        let mut best_lag = 0usize;
        let mut best = 0.0f32;
        for lag in TEMPO_MIN_LAG..=TEMPO_MAX_LAG {
            let r = ac(lag);
            if r > best {
                best = r;
                best_lag = lag;
            }
        }
        if best_lag > 0 && best > 0.18 {
            let mut lag = best_lag as f32;
            if best_lag > TEMPO_MIN_LAG && best_lag < TEMPO_MAX_LAG {
                let r0 = ac(best_lag - 1);
                let r2 = ac(best_lag + 1);
                let den = r0 - 2.0 * best + r2;
                if den.abs() > 1e-6 {
                    lag += 0.5 * (r0 - r2) / den;
                }
            }
            let bpm = 60.0 / (lag * BLOCK_DT);
            if bpm.is_finite() && bpm > 100.0 && bpm < 210.0 {
                if self.bpm <= 0.0 {
                    self.bpm = bpm;
                } else {
                    self.bpm += (bpm - self.bpm) * 0.35;
                }
                self.conf = best.min(1.0);
            }
        } else {
            self.conf *= 0.6;
            if self.conf < 0.05 {
                self.bpm = 0.0;
                self.conf = 0.0;
            }
        }
    }

    fn process(&mut self, blk: &mut [f32; FRAMES * 3], ok: bool, db: f32) -> (f32, f32, f32) {
        if !ok {
            self.reset();
            return (0.0, 0.0, 0.0);
        }
        let db = if db.is_finite() { db.clamp(0.0, BOOST_MAX_DB) } else { 0.0 };
        let boost_active = db > 0.01;
        let km1 = if boost_active { 10f32.powf(db / 20.0) - 1.0 } else { 0.0 };
        let mut peak = 0f32;
        for k in 0..FRAMES {
            // Never let NaN/Inf or absurdly hot samples poison the filter bank or the limiter state.
            let l = sanitize_sample(blk[k]);
            let r = sanitize_sample(blk[FRAMES + k]);
            let lp_l = self.boost_l.process(l);
            let lp_r = self.boost_r.process(r);
            let nl = l + km1 * lp_l;
            let nr = r + km1 * lp_r;
            blk[k] = nl;
            blk[FRAMES + k] = nr;
            if boost_active {
                peak = peak.max(nl.abs()).max(nr.abs());
            }
        }
        if boost_active {
            let target = if peak > LIMIT_CEIL { LIMIT_CEIL / peak } else { 1.0 };
            if target < self.limiter {
                self.limiter = target;
            } else {
                self.limiter += (target - self.limiter) * LIMIT_RELEASE;
            }
            if self.limiter < 0.9999 {
                for k in 0..FRAMES {
                    blk[k] *= self.limiter;
                    blk[FRAMES + k] *= self.limiter;
                }
            }
        } else {
            self.limiter = 1.0;
        }

        // Time-domain filter bank + short-STFT ring on the final mono block.
        let mut sum_s = 0f32;
        let mut sum_k = 0f32;
        let mut sum_m = 0f32;
        let mut sum_c = 0f32;
        for k in 0..FRAMES {
            let mono = (blk[k] + blk[FRAMES + k]) * 0.5;
            blk[2 * FRAMES + k] = mono;
            let sv = self.sub.process(mono);
            let kv = self.kick.process(mono);
            let mv = self.lowmid.process(mono);
            let cv = self.click.process(mono);
            sum_s += sv * sv;
            sum_k += kv * kv;
            sum_m += mv * mv;
            sum_c += cv * cv;
            self.ring[self.ring_pos] = mono;
            self.ring_pos = (self.ring_pos + 1) % FFT_N;
            self.hop_count += 1;
            if self.hop_count >= HOP {
                self.hop_count = 0;
                self.run_hop();
            }
        }
        let inv = 1.0 / FRAMES as f32;
        let sr_rms = (sum_s * inv).sqrt();
        let kr_rms = (sum_k * inv).sqrt();
        let mr_rms = (sum_m * inv).sqrt();
        let cr_rms = (sum_c * inv).sqrt();
        let br = (0.5 * (kr_rms * kr_rms + mr_rms * mr_rms)).sqrt();

        // Fast band envelopes -> 0..1 levels.
        let env_s = self.fol_sub.step(sr_rms);
        let env_k = self.fol_kick.step(kr_rms);
        let env_m = self.fol_lowmid.step(mr_rms);
        let env_c = self.fol_click.step(cr_rms);
        let lvl_sub = level_db(env_s, -44.0, -15.0);
        let lvl_kick = level_db(env_k, -44.0, -14.0);
        let lvl_lowmid = level_db(env_m, -44.0, -14.0);

        // Click transient: fast click band minus its slow average, gated by low-end presence.
        let c_fast = level_db(env_c, -42.0, -14.0);
        self.click_slow += (c_fast - self.click_slow) * self.click_slow_coef;
        let click_tr = ((c_fast - self.click_slow) * 3.0).clamp(0.0, 1.0);
        let cc = if click_tr > self.click_env { self.click_atk } else { self.click_rel };
        self.click_env += (click_tr - self.click_env) * cc;
        let low_presence = lvl_sub.max(lvl_kick);
        let g0 = (low_presence / 0.22).clamp(0.0, 1.0);
        let low_gate = g0 * g0 * (3.0 - 2.0 * g0);
        let click_out = (self.click_env * low_gate).clamp(0.0, 1.0);

        // Sustained energy: absolute dBFS + running-mean-relative level (6 s AGC), gated by presence.
        let abs_k = level_db(kr_rms, -42.0, -13.0);
        let abs_b = level_db(br, -42.0, -13.0);
        let abs_s = level_db(sr_rms, -44.0, -15.0);
        let abs_comb = 0.38 * abs_k + 0.37 * abs_b + 0.25 * abs_s;
        let comb = 0.45 * kr_rms * kr_rms + 0.35 * br * br + 0.20 * sr_rms * sr_rms;
        let first = self.blocks == 0;
        if first {
            self.mean_comb = comb;
        } else {
            self.mean_comb += (comb - self.mean_comb) * self.agc_coef;
        }
        let rel_e = (comb / self.mean_comb.max(1e-7)).max(0.0).sqrt();
        let rel_level = ((rel_e - 0.6) / 1.10).clamp(0.0, 1.0);
        let g = (abs_comb / REL_GATE_ABS).clamp(0.0, 1.0);
        let gate = g * g * (3.0 - 2.0 * g);
        let target_energy = (0.55 * abs_comb + 0.45 * rel_level * gate).clamp(0.0, 1.0);
        let ce = if target_energy > self.energy { self.e_atk } else { self.e_rel };
        self.energy += (target_energy - self.energy) * ce;

        // Punch needs real low-end presence too, otherwise filter leakage in bass-less passages would fire it.
        let punch_out = (self.punch * gate).clamp(0.0, 1.0);
        let level = (LEVEL_ENERGY_WEIGHT * self.energy + LEVEL_PUNCH_WEIGHT * punch_out).clamp(0.0, 1.0);

        // Onset history + tempo / beat clock (block rate 187.5 Hz).
        let onset_now = punch_out.max(click_out);
        // Only a rising edge counts as an onset; a sustained high envelope (bass-heavy tracks keep
        // punch above 0.35 for long stretches) used to re-trigger the beat clock every block and
        // pin `beat` near 1.0 instead of pulsing at the tempo.
        let onset_edge = onset_resync(onset_now, self.prev_onset);
        self.prev_onset = onset_now;
        self.onset_ring[self.onset_pos] = onset_now;
        self.onset_pos = (self.onset_pos + 1) % TEMPO_WIN;
        self.blocks = self.blocks.saturating_add(1);
        if self.blocks >= (TEMPO_WIN as u32) && self.blocks % TEMPO_PERIOD == 0 {
            self.update_tempo();
        }
        beat_clock_step(&mut self.beat_phase, &mut self.beat_pulse, BLOCK_DT, self.bpm, self.conf, onset_edge);
        self.onset_max = 0.0;

        self.out_sub = lvl_sub;
        self.out_kick = lvl_kick;
        self.out_lowmid = lvl_lowmid;
        self.out_click = click_out;
        self.out_punch = punch_out;
        self.out_beat = self.beat_pulse.clamp(0.0, 1.0);
        self.out_bpm = self.bpm;
        self.out_conf = self.conf;
        if !level.is_finite() || !punch_out.is_finite() || !br.is_finite() || !lvl_sub.is_finite() || !click_out.is_finite() {
            self.reset();
            return (0.0, 0.0, 0.0);
        }
        (level, punch_out, br)
    }
}

struct DspCell(UnsafeCell<Option<Dsp>>);
unsafe impl Sync for DspCell {}
static DSP: DspCell = DspCell(UnsafeCell::new(None));
static DSP_INIT: Once = Once::new();

fn ensure_dsp() {
    DSP_INIT.call_once(|| unsafe {
        *DSP.0.get() = Some(Dsp::ready());
    });
}

pub fn shake_enabled() -> bool {
    SHAKE_ON.load(Ordering::Relaxed)
}
pub fn motion_blur_enabled() -> bool {
    MOTION_BLUR.load(Ordering::Relaxed)
}
pub fn shake_threshold() -> u8 {
    THRESHOLD.load(Ordering::Relaxed)
}
pub fn shake_strength() -> u8 {
    STRENGTH.load(Ordering::Relaxed)
}
pub fn shake_buzz() -> u8 {
    BUZZ.load(Ordering::Relaxed)
}
#[inline]
fn sanitize_sample(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 }
}

pub fn boost_db() -> f32 {
    let v = f32::from_bits(BOOST_DB.load(Ordering::Relaxed));
    if v.is_finite() { v } else { 0.0 }
}

/// Bass level 0..1 from an RMS amplitude mapped on a log/dB scale (`lo..hi` dBFS -> 0..1).
pub fn level_db(rms: f32, lo_db: f32, hi_db: f32) -> f32 {
    let db = 20.0 * rms.max(1e-7).log10();
    ((db - lo_db) / (hi_db - lo_db)).clamp(0.0, 1.0)
}

/// Legacy dB mapping (-48..-12 dBFS -> 0..1), kept for callers/tests.
pub fn level_from_rms(rms: f32) -> f32 {
    level_db(rms, -48.0, -12.0)
}

/// Car-shake strength 0..1 from the bass drive, with a threshold and strength (both 0..100%).
/// Below the threshold nothing happens; above it the drive ramps to 1 at full bass and is scaled by
/// strength squared (perceived vibration strength grows roughly as amplitude^0.7, so the squared slider
/// gives an even feel per step; 85% leaves ~28% headroom to 100%).
pub fn shake_amount(level: f32, threshold_pct: u8, strength_pct: u8) -> f32 {
    let thr = threshold_pct.min(100) as f32 / 100.0;
    let strength = (strength_pct.min(100) as f32 / 100.0).powi(2);
    if strength <= 0.0 || threshold_pct >= 100 || level <= thr {
        return 0.0;
    }
    let span = (1.0 - thr).max(0.01);
    ((level - thr) / span).clamp(0.0, 1.0) * strength
}

/// Load the bass settings from the config. Call once at start-up after `source::init`.
pub fn init() {
    ensure_dsp();
    let shake = crate::source::config_bool("bass_shake", true);
    let blur = crate::source::config_bool("bass_motion_blur", true);
    let threshold = crate::source::config_num("bass_shake_threshold").filter(|n| n.is_finite()).unwrap_or(20.0).round().clamp(0.0, 100.0) as u8;
    let strength = crate::source::config_num("bass_shake_strength").filter(|n| n.is_finite()).unwrap_or(85.0).round().clamp(0.0, 100.0) as u8;
    let buzz = crate::source::config_num("bass_shake_buzz").filter(|n| n.is_finite()).unwrap_or(60.0).round().clamp(0.0, 100.0) as u8;
    let boost = crate::source::config_num("bass_boost_db").filter(|n| n.is_finite()).unwrap_or(0.0).clamp(0.0, BOOST_MAX_DB as f64) as f32;
    SHAKE_ON.store(shake, Ordering::SeqCst);
    MOTION_BLUR.store(blur, Ordering::SeqCst);
    THRESHOLD.store(threshold, Ordering::SeqCst);
    STRENGTH.store(strength, Ordering::SeqCst);
    BUZZ.store(buzz, Ordering::SeqCst);
    BOOST_DB.store(boost.to_bits(), Ordering::SeqCst);
    crate::log(&format!(
        "bass: shake={shake} blur={blur} threshold={threshold}% strength={strength}% buzz={buzz}% boost={boost:+.1} dB (sub/kick/low-mid/click envelopes + 1024/128 HPSS flux + tempo/beat)"
    ));
}

/// Apply one `key = value` from the F8 Settings menu (after source::set_config). True if the key belongs to bass.
pub fn apply_config_value(key: &str, value: &str) -> bool {
    let v = value.trim();
    match key {
        "bass_shake" => {
            let on = matches!(v.to_ascii_lowercase().as_str(), "true" | "on" | "yes" | "1");
            SHAKE_ON.store(on, Ordering::SeqCst);
        }
        "bass_motion_blur" => {
            let on = matches!(v.to_ascii_lowercase().as_str(), "true" | "on" | "yes" | "1");
            MOTION_BLUR.store(on, Ordering::SeqCst);
        }
        "bass_shake_threshold" => {
            let Ok(n) = v.parse::<f32>() else { return false };
            if !n.is_finite() { return false; }
            THRESHOLD.store(n.round().clamp(0.0, 100.0) as u8, Ordering::SeqCst);
        }
        "bass_shake_strength" => {
            let Ok(n) = v.parse::<f32>() else { return false };
            if !n.is_finite() { return false; }
            STRENGTH.store(n.round().clamp(0.0, 100.0) as u8, Ordering::SeqCst);
        }
        "bass_shake_buzz" => {
            let Ok(n) = v.parse::<f32>() else { return false };
            if !n.is_finite() { return false; }
            BUZZ.store(n.round().clamp(0.0, 100.0) as u8, Ordering::SeqCst);
        }
        "bass_boost_db" => {
            let Ok(n) = v.parse::<f32>() else { return false };
            if !n.is_finite() { return false; }
            BOOST_DB.store(n.clamp(0.0, BOOST_MAX_DB).to_bits(), Ordering::SeqCst);
        }
        "bass_susp_strength" => {
            let Ok(n) = v.parse::<f32>() else { return false };
            if !n.is_finite() { return false; }
            let clamped = n.round().clamp(SUSP_MIN_PCT, SUSP_MAX_PCT);
            if (clamped - n).abs() > 0.01 {
                let _ = crate::source::set_config(key, &format!("{clamped:.0}"));
                crate::log(&format!("bass: {key} = {clamped:.0} (clamped from {v})"));
                return true;
            }
        }
        _ => return false,
    }
    crate::log(&format!("bass: {key} = {v}"));
    true
}

/// Update the live bass boost (no file write, no log). Clamps to 0..12 dB and returns the value stored.
pub fn set_boost_level(db: f32) -> f32 {
    if !db.is_finite() {
        return boost_db();
    }
    let v = db.clamp(0.0, BOOST_MAX_DB);
    BOOST_DB.store(v.to_bits(), Ordering::SeqCst);
    v
}

pub fn save_boost_config() -> bool {
    crate::source::set_config("bass_boost_db", &format!("{:.1}", boost_db()))
}

/// One hotkey tap of the bass boost. Saves the config and logs the change.
pub fn nudge_boost(delta: f32, who: &str) -> f32 {
    let old = boost_db();
    let new = set_boost_level(old + delta);
    if (new - old).abs() > 0.001 {
        let saved = save_boost_config();
        crate::log(&format!("bass: {who} boost {old:+.1} -> {new:+.1} dB (saved={saved})"));
    }
    new
}

/// End of a held bass boost key: save the config and log the final value.
pub fn finish_boost_hold(who: &str, start: f32) -> f32 {
    let end = boost_db();
    let saved = save_boost_config();
    if (end - start).abs() > 0.001 {
        crate::log(&format!("bass: {who} hold boost {start:+.1} -> {end:+.1} dB (saved={saved})"));
    }
    end
}

pub struct Snapshot {
    pub level: f32,
    pub rms: f32,
    pub punch: f32,
    pub sub: f32,
    pub kick: f32,
    pub lowmid: f32,
    pub click: f32,
    pub beat: f32,
    pub bpm: f32,
    pub conf: f32,
    pub seq: u32,
}

/// Latest bass analysis snapshot for game-thread consumers. `seq` changes every block.
pub fn snapshot() -> Snapshot {
    Snapshot {
        level: f32::from_bits(ENV_BITS.load(Ordering::Relaxed)),
        rms: f32::from_bits(RMS_BITS.load(Ordering::Relaxed)),
        punch: f32::from_bits(PUNCH_BITS.load(Ordering::Relaxed)),
        sub: f32::from_bits(SUB_BITS.load(Ordering::Relaxed)),
        kick: f32::from_bits(KICK_BITS.load(Ordering::Relaxed)),
        lowmid: f32::from_bits(LOWMID_BITS.load(Ordering::Relaxed)),
        click: f32::from_bits(CLICK_BITS.load(Ordering::Relaxed)),
        beat: f32::from_bits(BEAT_BITS.load(Ordering::Relaxed)),
        bpm: f32::from_bits(BPM_BITS.load(Ordering::Relaxed)),
        conf: f32::from_bits(CONF_BITS.load(Ordering::Relaxed)),
        seq: SEQ.load(Ordering::Relaxed),
    }
}

/// Process one 256-frame block built by inject.rs: apply the bass boost (and limiter) to L/R, then run the
/// multi-band / short-STFT / tempo analysis on the final mono block. `ok = false` is a silent/underrun block:
/// all state resets.
pub unsafe fn shape_block(blk: &mut [f32; FRAMES * 3], ok: bool) {
    ensure_dsp();
    let Some(d) = (*DSP.0.get()).as_mut() else { return };
    if !ok {
        d.reset();
        ENV_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        RMS_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        PUNCH_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        SUB_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        KICK_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        LOWMID_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        CLICK_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        BEAT_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        BPM_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        CONF_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        SEQ.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let t0 = std::time::Instant::now();
    let (level, punch, br) = d.process(blk, true, boost_db());
    let ns = t0.elapsed().as_nanos() as u64;
    ENV_BITS.store(level.to_bits(), Ordering::Relaxed);
    RMS_BITS.store(br.to_bits(), Ordering::Relaxed);
    PUNCH_BITS.store(punch.to_bits(), Ordering::Relaxed);
    SUB_BITS.store(d.out_sub.to_bits(), Ordering::Relaxed);
    KICK_BITS.store(d.out_kick.to_bits(), Ordering::Relaxed);
    LOWMID_BITS.store(d.out_lowmid.to_bits(), Ordering::Relaxed);
    CLICK_BITS.store(d.out_click.to_bits(), Ordering::Relaxed);
    BEAT_BITS.store(d.out_beat.to_bits(), Ordering::Relaxed);
    BPM_BITS.store(d.out_bpm.to_bits(), Ordering::Relaxed);
    CONF_BITS.store(d.out_conf.to_bits(), Ordering::Relaxed);
    SEQ.fetch_add(1, Ordering::Relaxed);
    // timing diagnostics: average analysis time per block, logged every ~10 s
    BASS_NS.fetch_add(ns, Ordering::Relaxed);
    let nb = BASS_BLOCKS.fetch_add(1, Ordering::Relaxed) + 1;
    if nb >= 1875 {
        let total = BASS_NS.swap(0, Ordering::Relaxed);
        BASS_BLOCKS.store(0, Ordering::Relaxed);
        crate::log(&format!("bass: analyze {:.1} us/block ({} blocks, {:.2}% of one core)", total as f64 / nb as f64 / 1000.0, nb, total as f64 / (nb as f64 * BLOCK_DT as f64 * 1e9) * 100.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn band_edges_behave() {
        let mut lp = Biquad::lowpass(100.0, FILTER_Q);
        let mut dc = 0.0;
        for _ in 0..2000 {
            dc = lp.process(1.0);
        }
        assert!((dc - 1.0).abs() < 0.01, "dc {dc}");
        let mut hp = Biquad::highpass(100.0, FILTER_Q);
        let mut dc2 = 1.0;
        for _ in 0..4000 {
            dc2 = hp.process(1.0);
        }
        assert!(dc2.abs() < 0.01, "high-passed dc {dc2}");
    }

    #[test]
    fn bass_level_uses_log_db_scale() {
        assert_eq!(level_from_rms(1.0), 1.0);
        assert!((level_from_rms(0.1) - 0.777).abs() < 0.01, "{}", level_from_rms(0.1));
        assert_eq!(level_from_rms(0.0), 0.0);
        assert!((level_db(0.1, -22.0, 2.0) - 1.0 / 12.0).abs() < 1e-5);
        assert!((level_db(1.0, -12.0, 12.0) - 0.5).abs() < 1e-5);
    }

    #[test]
    fn beat_resync_needs_a_rising_onset() {
        assert!(onset_resync(0.80, 0.20));
        assert!(onset_resync(0.40, 0.30));
        // Sustained high envelope: no re-trigger.
        assert!(!onset_resync(0.94, 0.94));
        assert!(!onset_resync(0.90, 0.86));
        assert!(!onset_resync(0.20, 0.10));
    }

    #[test]
    fn beat_clock_pulses_once_per_beat_even_with_offbeat_hits() {
        // 126 BPM (period 0.476 s): onsets on every beat and every off-beat 8th note must still give
        // one pulse per beat, not one per onset and not a pinned-high envelope.
        let (mut ph, mut pu) = (0.0f32, 0.0f32);
        let period = 60.0 / 126.0;
        let mut peaks = 0;
        let mut high = false;
        let mut t = 0.0f32;
        let mut next_on = 0.0f32;
        let mut high_blocks = 0;
        let n = (4.0 / BLOCK_DT) as usize;
        for _ in 0..n {
            let mut edge = false;
            if t >= next_on {
                edge = true;
                next_on += period * 0.5; // beat, off-beat, beat, off-beat ...
            }
            let b = beat_clock_step(&mut ph, &mut pu, BLOCK_DT, 126.0, 0.8, edge);
            if b > 0.7 && !high { peaks += 1; high = true; }
            if b < 0.3 { high = false; }
            if b > 0.5 { high_blocks += 1; }
            t += BLOCK_DT;
        }
        // 4 s at 126 BPM = 8.4 beats: 7..10 pulses, never ~17 (one per 8th note).
        assert!((7..=10).contains(&peaks), "peaks {peaks}");
        assert!(high_blocks * 4 < n, "beat pinned high: {high_blocks}/{n}");
        // No onsets at all: the clock still fires at the tempo.
        let (mut ph2, mut pu2) = (0.0f32, 0.0f32);
        let mut peaks2 = 0;
        let mut high2 = false;
        for _ in 0..n {
            let b = beat_clock_step(&mut ph2, &mut pu2, BLOCK_DT, 126.0, 0.8, false);
            if b > 0.7 && !high2 { peaks2 += 1; high2 = true; }
            if b < 0.3 { high2 = false; }
        }
        assert!((7..=10).contains(&peaks2), "free-running peaks {peaks2}");
    }

    #[test]
    fn shake_amount_respects_threshold_and_strength() {
        assert_eq!(shake_amount(0.2, 30, 50), 0.0); // below threshold
        assert!((shake_amount(1.0, 30, 50) - 0.25).abs() < 1e-5); // strength squared
        assert!((shake_amount(0.65, 30, 100) - 0.5).abs() < 1e-4);
        assert_eq!(shake_amount(1.0, 30, 0), 0.0);
        assert_eq!(shake_amount(1.0, 100, 100), 0.0);
    }

    #[test]
    fn boost_level_is_clamped() {
        let old = boost_db();
        assert_eq!(set_boost_level(-5.0), 0.0);
        assert_eq!(set_boost_level(99.0), BOOST_MAX_DB);
        set_boost_level(old);
    }

    #[test]
    fn dsp_reacts_to_kick_tones_not_high_frequency() {
        // A 55 Hz carrier gated by periodic hits (~2 Hz) produces energy and punch.
        let mut d = Dsp::ready();
        let mut blk = [0.0f32; FRAMES * 3];
        let mut max_level = 0.0f32;
        let mut max_punch = 0.0f32;
        let mut max_sub = 0.0f32;
        let mut n = 0usize;
        for b in 0..300usize {
            for k in 0..FRAMES {
                let beat_pos = (b % 94) as f32 / 94.0;
                let env = if beat_pos < 0.04 { beat_pos / 0.04 } else { (-(beat_pos - 0.04) * 8.0).exp() };
                let t = (n + k) as f32;
                let s = (2.0 * PI * 55.0 * t / SR).sin() * 0.25 * env;
                blk[k] = s;
                blk[FRAMES + k] = s;
                blk[2 * FRAMES + k] = 0.0;
            }
            n += FRAMES;
            let (level, punch, rms) = d.process(&mut blk, true, 0.0);
            if b > 30 {
                max_level = max_level.max(level);
                max_punch = max_punch.max(punch);
                max_sub = max_sub.max(d.out_sub);
            }
            assert!(rms.is_finite() && level.is_finite() && punch.is_finite());
        }
        assert!(max_level > 0.35, "55 Hz tone level {max_level}");
        assert!(max_punch > 0.10, "55 Hz tone punch {max_punch}");
        assert!(max_sub > 0.3, "55 Hz tone sub {max_sub}");

        // A loud 4 kHz tone lies outside the low bands and must not drive the level (click stays gated).
        let mut d2 = Dsp::ready();
        let mut hi_level = 0.0f32;
        for b in 0..300usize {
            for k in 0..FRAMES {
                let t = (b * FRAMES + k) as f32;
                let s = (2.0 * PI * 4000.0 * t / SR).sin() * 0.5;
                blk[k] = s;
                blk[FRAMES + k] = s;
            }
            let (level, _punch, _rms) = d2.process(&mut blk, true, 0.0);
            if b > 60 {
                hi_level = hi_level.max(level);
            }
        }
        assert!(hi_level < 0.05, "4 kHz tone level {hi_level}");
    }

    #[test]
    fn nan_inf_input_does_not_poison_dsp_or_boost() {
        let old = boost_db();
        let kept = set_boost_level(f32::NAN);
        assert!(kept.is_finite());
        set_boost_level(old);

        let mut d = Dsp::ready();
        let mut blk = [0.0f32; FRAMES * 3];
        blk[0] = f32::NAN;
        blk[5] = f32::INFINITY;
        blk[FRAMES] = f32::NEG_INFINITY;
        blk[FRAMES + 7] = f32::NAN;
        let (level, punch, rms) = d.process(&mut blk, true, BOOST_MAX_DB);
        assert!(level.is_finite() && punch.is_finite() && rms.is_finite());
        assert!(blk.iter().all(|x| x.is_finite()), "output block must be finite");

        let mut n = 0usize;
        let mut max_level = 0.0f32;
        for b in 0..220usize {
            for k in 0..FRAMES {
                let t = (n + k) as f32;
                let s = (2.0 * PI * 55.0 * t / SR).sin() * 0.25;
                blk[k] = s;
                blk[FRAMES + k] = s;
            }
            n += FRAMES;
            let (level, punch, rms) = d.process(&mut blk, true, 0.0);
            assert!(level.is_finite() && punch.is_finite() && rms.is_finite());
            if b > 30 {
                max_level = max_level.max(level);
            }
        }
        assert!(max_level > 0.2, "recovered level {max_level}");
    }
}
