//! Bass processing and analysis for VI Ultimate Radio audio (our captured station only).
//!
//! The 256-frame output blocks built by inject.rs are processed here on the audio thread:
//! - optional low-shelf bass boost (`bass_boost_db`, 0..12 dB): one low-pass copy per channel is added back
//!   scaled by (10^(dB/20) - 1), followed by a block peak limiter so the boosted block stays under 0 dBFS;
//! - genre-agnostic low-frequency analysis, modelled after audio-reactive visualizers (MilkDrop/projectM
//!   running-mean normalization) and MIR onset detectors (SuperFlux two-hop log-magnitude flux + adaptive
//!   median/mean threshold, aubio style):
//!   * three filtered bands per block: kick 28-90 Hz, bass-line 60-170 Hz and sub-bass 22-55 Hz (2nd-order
//!     Butterworth high-pass + low-pass each). Their RMS levels feed two complementary measures:
//!     - an absolute dBFS level (-42..-13 dBFS mapped to 0..1) so louder bass / bass boost shakes more;
//!     - a running-mean-relative level (energy / ~6 s average, mapped around its typical 1.0), gated by the
//!       absolute low-end presence so quiet masters and bass-light genres still respond while hiss or
//!       high-frequency leakage in bass-less passages does not shake;
//!     The blended target is smoothed with a 25 ms attack / 250 ms release into `energy`;
//!   * a 2048-point Hann STFT every 256 samples (~187.5 frames/s) computes log-magnitude spectral flux over
//!     the low bins 23..211 Hz (tapered 150..230 Hz), comparing the current frame against the 3-bin
//!     frequency maximum of the frame two hops back (SuperFlux's vibrato/wobble rejection). Flux is divided
//!     by a trailing 48-frame median + mean threshold, so hits trigger regardless of master loudness. The
//!     excess becomes `punch`: an envelope with a 20 ms attack and 70 ms release that thumps on kicks and
//!     808 notes while sustained bass keeps only the `energy` part.
//!   * final level = 0.70 * energy + 0.40 * punch (clamped 0..1), published together with `punch` to link.rs
//!     for the car/camera shake and future body/glass effects.
//! - settings live in atomics: `bass_shake`, `bass_motion_blur`, `bass_shake_threshold`,
//!   `bass_shake_strength`, `bass_shake_buzz` (0..100%) and `bass_boost_db` (0..12 dB), loaded from vi_ultimate_radio.toml by `init()` /
//!   changed from the F8 menu and hotkeys. Non-finite input samples are sanitised so a bad block can never poison
//!   the filter/limiter state. Nothing here touches the game's audio engine or its radio volume setting.

use std::cell::UnsafeCell;
use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::Once;

use crate::inject::FRAMES;

const SR: f32 = 48000.0;
const BOOST_CUTOFF_HZ: f32 = 90.0;
const FILTER_Q: f32 = 0.707_106_77;
pub const BOOST_MAX_DB: f32 = 12.0;
const LIMIT_CEIL: f32 = 0.99;
const LIMIT_RELEASE: f32 = 0.05;

// Analysis geometry. One audio block is 256 frames = 5.333 ms at 48 kHz.
const FFT_N: usize = 2048;
const FLUX_WIN: usize = 48; // trailing threshold window: 48 blocks = 256 ms
const FLUX_BINS: usize = 9; // bins 1..=9: 23.4..210.9 Hz (2048-point FFT at 48 kHz)
const FLUX_WARMUP: u32 = 16; // blocks before the onset detector is trusted (~85 ms)
const FLUX_LM_BINS: usize = FLUX_BINS + 2; // bins 0..=10 (needed for the 3-bin frequency max)

// Envelope time constants (seconds).
const ENERGY_AGC_S: f32 = 6.0;
const ENERGY_ATTACK_S: f32 = 0.025;
const ENERGY_RELEASE_S: f32 = 0.25;
const PUNCH_ATTACK_S: f32 = 0.020;
const PUNCH_RELEASE_S: f32 = 0.070;

// Final blend: sustained low-end energy + transient punch.
const LEVEL_ENERGY_WEIGHT: f32 = 0.70;
const LEVEL_PUNCH_WEIGHT: f32 = 0.40;

// Onset mapping: ratio = flux / threshold; ratio 2.2 -> 0, 6.0 -> 1.
const FLUX_RATIO_LO: f32 = 2.2;
const FLUX_RATIO_HI: f32 = 6.0;
const FLUX_THRESHOLD_MIX: f32 = 0.25; // threshold = median + 0.25 * (mean - median)
const REL_GATE_ABS: f32 = 0.22; // absolute low-end level at which the relative term is fully open

static SHAKE_ON: AtomicBool = AtomicBool::new(true);
static MOTION_BLUR: AtomicBool = AtomicBool::new(true);
static THRESHOLD: AtomicU8 = AtomicU8::new(15);
static STRENGTH: AtomicU8 = AtomicU8::new(85);
static BUZZ: AtomicU8 = AtomicU8::new(70);
static BOOST_DB: AtomicU32 = AtomicU32::new(0); // f32 bits, 0.0 dB
static ENV_BITS: AtomicU32 = AtomicU32::new(0);
static RMS_BITS: AtomicU32 = AtomicU32::new(0);
static PUNCH_BITS: AtomicU32 = AtomicU32::new(0);
static SEQ: AtomicU32 = AtomicU32::new(0);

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
    kick: Band,
    bass: Band,
    sub: Band,
    fft: Fft,
    win: Vec<f32>,
    ring: Vec<f32>,
    ring_pos: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    // SuperFlux history: log-magnitude low bins of the two previous frames (bins 0..=FLUX_LM_BINS).
    lm_prev1: [f32; FLUX_LM_BINS],
    lm_prev2: [f32; FLUX_LM_BINS],
    // Trailing flux window for the median/mean threshold.
    flux_hist: [f32; FLUX_WIN],
    flux_pos: usize,
    flux_sum: f32,
    blocks: u32,
    mean_comb: f32,
    energy: f32,
    punch: f32,
    limiter: f32,
    // Per-block smoothing coefficients (time constants above, computed once).
    agc_coef: f32,
    e_atk: f32,
    e_rel: f32,
    p_atk: f32,
    p_rel: f32,
    flux_w: [f32; FLUX_BINS],
}

impl Dsp {
    fn ready() -> Self {
        let win = (0..FFT_N).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / FFT_N as f64).cos()) as f32).collect();
        let dt = FRAMES as f32 / SR;
        let mut flux_w = [0.0f32; FLUX_BINS];
        for (i, w) in flux_w.iter_mut().enumerate() {
            let k = (i + 1) as f32;
            let f = k * SR / FFT_N as f32;
            *w = ((230.0 - f) / 80.0).clamp(0.0, 1.0);
            if f <= 25.0 {
                *w *= 0.5;
            }
        }
        Dsp {
            boost_l: Biquad::lowpass(BOOST_CUTOFF_HZ, FILTER_Q),
            boost_r: Biquad::lowpass(BOOST_CUTOFF_HZ, FILTER_Q),
            kick: Band::new(28.0, 90.0),
            bass: Band::new(60.0, 170.0),
            sub: Band::new(22.0, 55.0),
            fft: Fft::new(FFT_N),
            win,
            ring: vec![0.0; FFT_N],
            ring_pos: 0,
            re: vec![0.0; FFT_N],
            im: vec![0.0; FFT_N],
            lm_prev1: [0.0; FLUX_LM_BINS],
            lm_prev2: [0.0; FLUX_LM_BINS],
            flux_hist: [0.0; FLUX_WIN],
            flux_pos: 0,
            flux_sum: 0.0,
            blocks: 0,
            mean_comb: 0.0,
            energy: 0.0,
            punch: 0.0,
            limiter: 1.0,
            agc_coef: 1.0 - (-dt / ENERGY_AGC_S).exp(),
            e_atk: 1.0 - (-dt / ENERGY_ATTACK_S).exp(),
            e_rel: 1.0 - (-dt / ENERGY_RELEASE_S).exp(),
            p_atk: 1.0 - (-dt / PUNCH_ATTACK_S).exp(),
            p_rel: 1.0 - (-dt / PUNCH_RELEASE_S).exp(),
            flux_w,
        }
    }
    fn reset(&mut self) {
        self.boost_l.reset();
        self.boost_r.reset();
        self.kick.reset();
        self.bass.reset();
        self.sub.reset();
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.lm_prev1 = [0.0; FLUX_LM_BINS];
        self.lm_prev2 = [0.0; FLUX_LM_BINS];
        self.flux_hist = [0.0; FLUX_WIN];
        self.flux_pos = 0;
        self.flux_sum = 0.0;
        self.blocks = 0;
        self.mean_comb = 0.0;
        self.energy = 0.0;
        self.punch = 0.0;
        self.limiter = 1.0;
    }
    fn flux_threshold(&self) -> f32 {
        let mut sorted = self.flux_hist;
        sorted.sort_unstable_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = sorted[FLUX_WIN / 2];
        let mean = self.flux_sum / FLUX_WIN as f32;
        (med + FLUX_THRESHOLD_MIX * (mean - med)).max(1e-4)
    }

    /// Process one block. Returns `(level, punch, bass_rms)`; on `ok == false` resets all state and returns zeros.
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

        // Time-domain filter bank + STFT ring on the final mono block.
        let mut sum_k = 0f32;
        let mut sum_b = 0f32;
        let mut sum_s = 0f32;
        for k in 0..FRAMES {
            let mono = (blk[k] + blk[FRAMES + k]) * 0.5;
            blk[2 * FRAMES + k] = mono;
            let kv = self.kick.process(mono);
            let bv = self.bass.process(mono);
            let sv = self.sub.process(mono);
            sum_k += kv * kv;
            sum_b += bv * bv;
            sum_s += sv * sv;
            self.ring[self.ring_pos] = mono;
            self.ring_pos = (self.ring_pos + 1) % FFT_N;
        }
        let kr = (sum_k / FRAMES as f32).sqrt();
        let br = (sum_b / FRAMES as f32).sqrt();
        let sr = (sum_s / FRAMES as f32).sqrt();

        // 2048-point Hann STFT over the newest 2048 samples, then two-hop SuperFlux low-band flux.
        for i in 0..FFT_N {
            let idx = (self.ring_pos + i) % FFT_N;
            self.re[i] = self.ring[idx] * self.win[i];
            self.im[i] = 0.0;
        }
        self.fft.run(&mut self.re, &mut self.im);
        let mut cur_lm = [0.0f32; FLUX_LM_BINS];
        for (k, slot) in cur_lm.iter_mut().enumerate() {
            let mag = (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt();
            *slot = (1.0 + 100.0 * mag).ln();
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

        // Trailing median/mean threshold includes the current frame (matches the offline prototype).
        self.flux_sum -= self.flux_hist[self.flux_pos];
        self.flux_hist[self.flux_pos] = flux;
        self.flux_sum += flux;
        self.flux_pos = (self.flux_pos + 1) % FLUX_WIN;
        self.flux_sum = self.flux_sum.max(0.0);
        let threshold = self.flux_threshold();
        let ratio = flux / threshold;
        let first = self.blocks == 0;
        self.blocks = self.blocks.saturating_add(1);

        // Blended sustained low-end level: absolute dBFS + running-mean-relative energy (gated by presence).
        let abs_k = level_db(kr, -42.0, -13.0);
        let abs_b = level_db(br, -42.0, -13.0);
        let abs_s = level_db(sr, -44.0, -15.0);
        let abs_comb = 0.38 * abs_k + 0.37 * abs_b + 0.25 * abs_s;
        let comb = 0.45 * kr * kr + 0.35 * br * br + 0.20 * sr * sr;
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

        // Punch needs real low-end presence too, otherwise filter leakage in bass-less passages would fire it.
        let raw_pt = ((ratio - FLUX_RATIO_LO) / (FLUX_RATIO_HI - FLUX_RATIO_LO)).clamp(0.0, 1.0);
        let pt = if self.blocks <= FLUX_WARMUP || abs_comb < 0.02 { 0.0 } else { raw_pt * gate };
        let c = if target_energy > self.energy { self.e_atk } else { self.e_rel };
        self.energy += (target_energy - self.energy) * c;
        let cp = if pt > self.punch { self.p_atk } else { self.p_rel };
        self.punch += (pt - self.punch) * cp;
        let level = (LEVEL_ENERGY_WEIGHT * self.energy + LEVEL_PUNCH_WEIGHT * self.punch).clamp(0.0, 1.0);
        if !level.is_finite() || !self.punch.is_finite() || !br.is_finite() {
            self.reset();
            return (0.0, 0.0, 0.0);
        }
        (level, self.punch, br)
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

/// Car-shake strength 0..1 from the smoothed bass level, with a threshold and strength (both 0..100%).
/// Below the threshold nothing happens; above it the level ramps to 1 at full bass and is scaled by strength.
pub fn shake_amount(level: f32, threshold_pct: u8, strength_pct: u8) -> f32 {
    let thr = threshold_pct.min(100) as f32 / 100.0;
    let strength = strength_pct.min(100) as f32 / 100.0;
    if strength <= 0.0 || level <= thr {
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
    let threshold = crate::source::config_num("bass_shake_threshold").filter(|n| n.is_finite()).unwrap_or(15.0).round().clamp(0.0, 100.0) as u8;
    let strength = crate::source::config_num("bass_shake_strength").filter(|n| n.is_finite()).unwrap_or(85.0).round().clamp(0.0, 100.0) as u8;
    let buzz = crate::source::config_num("bass_shake_buzz").filter(|n| n.is_finite()).unwrap_or(70.0).round().clamp(0.0, 100.0) as u8;
    let boost = crate::source::config_num("bass_boost_db").filter(|n| n.is_finite()).unwrap_or(0.0).clamp(0.0, BOOST_MAX_DB as f64) as f32;
    SHAKE_ON.store(shake, Ordering::SeqCst);
    MOTION_BLUR.store(blur, Ordering::SeqCst);
    THRESHOLD.store(threshold, Ordering::SeqCst);
    STRENGTH.store(strength, Ordering::SeqCst);
    BUZZ.store(buzz, Ordering::SeqCst);
    BOOST_DB.store(boost.to_bits(), Ordering::SeqCst);
    crate::log(&format!(
        "bass: shake={shake} blur={blur} threshold={threshold}% strength={strength}% buzz={buzz}% boost={boost:+.1} dB (3-band filters + 2048 STFT two-hop flux, adaptive threshold, running-mean AGC)"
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
    pub seq: u32,
}

/// Latest bass analysis snapshot for game-thread consumers. `seq` changes every block.
pub fn snapshot() -> Snapshot {
    Snapshot {
        level: f32::from_bits(ENV_BITS.load(Ordering::Relaxed)),
        rms: f32::from_bits(RMS_BITS.load(Ordering::Relaxed)),
        punch: f32::from_bits(PUNCH_BITS.load(Ordering::Relaxed)),
        seq: SEQ.load(Ordering::Relaxed),
    }
}

/// Process one 256-frame block built by inject.rs: apply the bass boost (and limiter) to L/R, then run the
/// 3-band / STFT analysis on the final mono block. `ok = false` is a silent/underrun block: all state resets.
pub unsafe fn shape_block(blk: &mut [f32; FRAMES * 3], ok: bool) {
    ensure_dsp();
    let Some(d) = (*DSP.0.get()).as_mut() else { return };
    if !ok {
        d.reset();
        ENV_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        RMS_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        PUNCH_BITS.store(0.0f32.to_bits(), Ordering::Relaxed);
        SEQ.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let (level, punch, br) = d.process(blk, true, boost_db());
    ENV_BITS.store(level.to_bits(), Ordering::Relaxed);
    RMS_BITS.store(br.to_bits(), Ordering::Relaxed);
    PUNCH_BITS.store(punch.to_bits(), Ordering::Relaxed);
    SEQ.fetch_add(1, Ordering::Relaxed);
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
    fn shake_amount_respects_threshold_and_strength() {
        assert_eq!(shake_amount(0.2, 30, 50), 0.0); // below threshold
        assert!((shake_amount(1.0, 30, 50) - 0.5).abs() < 1e-5);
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
            }
            assert!(rms.is_finite() && level.is_finite() && punch.is_finite());
        }
        assert!(max_level > 0.35, "55 Hz tone level {max_level}");
        assert!(max_punch > 0.15, "55 Hz tone punch {max_punch}");

        // A loud 4 kHz tone lies entirely outside the low bands and must not drive the level.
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
