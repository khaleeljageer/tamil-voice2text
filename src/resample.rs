//! Streaming windowed-sinc resampler: microphone audio at the device rate (44.1/48 kHz, ...) in, 16 kHz out, chunk by
//! chunk, with the same filter on every chunk boundary (no clicks between callbacks).

use std::f64::consts::PI;

pub struct Resampler {
    up: u64,
    down: u64,
    half: usize,
    phases: usize,
    table: Vec<f32>, // phases x (2 * half)
    buf: Vec<f32>,   // input not fully consumed yet
    buf0: u64,       // absolute index of buf[0]
    out_n: u64,      // outputs produced so far
}

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let g = gcd(from as u64, to as u64).max(1);
        let (up, down) = (to as u64 / g, from as u64 / g);
        let cutoff = (to as f64 / from as f64).min(1.0);
        let half = if from == to { 1 } else { (16.0 / cutoff).ceil() as usize };
        let taps = 2 * half;
        let phases = (up as usize).clamp(1, 4096);
        let mut table = vec![0f32; phases * taps];
        for (ph, row) in table.chunks_exact_mut(taps).enumerate() {
            let frac = ph as f64 / phases as f64;
            let mut w = vec![0f64; taps];
            let mut norm = 0.0;
            for (j, w) in w.iter_mut().enumerate() {
                let dist = (j as f64 - half as f64 + 1.0) - frac;
                let x = dist * cutoff;
                let sinc = if x.abs() < 1e-9 { 1.0 } else { (PI * x).sin() / (PI * x) };
                let win = 0.5 + 0.5 * (PI * dist / half as f64).cos();
                *w = sinc * win.max(0.0);
                norm += *w;
            }
            for (r, w) in row.iter_mut().zip(&w) {
                *r = (w / norm) as f32;
            }
        }
        Resampler { up, down, half, phases, table, buf: Vec::new(), buf0: 0, out_n: 0 }
    }

    pub fn is_identity(&self) -> bool {
        self.up == self.down
    }

    /// Feed input; returns every output sample whose filter window is complete.
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.is_identity() {
            return input.to_vec();
        }
        self.buf.extend_from_slice(input);
        let taps = 2 * self.half;
        let end = self.buf0 + self.buf.len() as u64; // absolute end of input
        let mut out = Vec::with_capacity(input.len() * self.up as usize / self.down as usize + 1);
        loop {
            let pos = self.out_n * self.down; // in 1/up input samples
            let c = pos / self.up;
            // window: c - half + 1 ..= c + half
            if c + self.half as u64 >= end {
                break;
            }
            let ph = ((pos % self.up) as usize * self.phases) / self.up as usize;
            let row = &self.table[ph * taps..(ph + 1) * taps];
            let start = c as i64 - self.half as i64 + 1;
            let mut acc = 0f32;
            for (j, w) in row.iter().enumerate() {
                let i = start + j as i64 - self.buf0 as i64;
                if i >= 0 {
                    acc += w * self.buf[i as usize];
                }
            }
            out.push(acc);
            self.out_n += 1;
        }
        // drop input no future window reaches
        let next_c = (self.out_n * self.down) / self.up;
        let keep_from = (next_c as i64 - self.half as i64 + 1).max(self.buf0 as i64) as u64;
        let drop = (keep_from - self.buf0) as usize;
        if drop > 0 {
            self.buf.drain(..drop.min(self.buf.len()));
            self.buf0 += drop as u64;
        }
        out
    }
}

/// Whole-buffer resampling (files).
pub fn resample_all(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return input.to_vec();
    }
    let mut r = Resampler::new(from, to);
    let mut out = r.process(input);
    // flush with silence so the last samples come out
    out.extend(r.process(&vec![0.0; 2 * r.half + 2]));
    let want = (input.len() as u64 * to as u64 / from as u64) as usize;
    out.truncate(want);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_equals_whole() {
        let x: Vec<f32> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let mut a = Resampler::new(48000, 16000);
        let mut chunked = Vec::new();
        for c in x.chunks(733) {
            chunked.extend(a.process(c));
        }
        let mut b = Resampler::new(48000, 16000);
        let whole = b.process(&x);
        assert_eq!(chunked.len(), whole.len());
        for (p, q) in chunked.iter().zip(&whole) {
            assert!((p - q).abs() < 1e-5);
        }
        assert!((whole.len() as i64 - 16000).abs() < 40);
    }

    #[test]
    fn rate_44k() {
        let x = vec![0.1f32; 44100];
        let y = resample_all(&x, 44100, 16000);
        assert_eq!(y.len(), 16000);
        assert!((y[8000] - 0.1).abs() < 1e-3);
    }
}
