use std::f32::consts::{FRAC_1_SQRT_2, PI};

use crate::effect::{Effect, Frame, Input, Param};

/// Takes out what is higher than a frequency, as if the sound came from behind a wall: 12 dB
/// quieter with every octave. Also the example of a simple `Effect`.
pub struct LowPass {
    cutoff: Param,
    sample_rate: f32,
    /// What the filter remembers, for each side.
    state: [[f32; 2]; 2],
}

impl LowPass {
    /// `cutoff` in Hz. Above half the sample rate (`f32::INFINITY`), the sound isn't changed.
    pub fn new(cutoff: Param) -> Self {
        Self {
            cutoff,
            sample_rate: 48000.0,
            state: [[0.0; 2]; 2],
        }
    }
}

impl Effect for LowPass {
    fn prepare(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate as f32;
    }

    fn process(&mut self, input: &mut dyn Input, out: &mut [Frame]) -> usize {
        let count = input.read(out);
        let cutoff = self.cutoff.get().max(1.0);
        // A biquad (Robert Bristow-Johnson's cookbook); passing everything on is one too, so
        // switching doesn't click.
        let (b, a) = if cutoff < self.sample_rate * 0.49 {
            let (sin, cos) = (2.0 * PI * cutoff / self.sample_rate).sin_cos();
            let alpha = sin * FRAC_1_SQRT_2;
            let a0 = 1.0 + alpha;
            let b1 = (1.0 - cos) / a0;
            (
                [b1 / 2.0, b1, b1 / 2.0],
                [-2.0 * cos / a0, (1.0 - alpha) / a0],
            )
        } else {
            ([1.0, 0.0, 0.0], [0.0, 0.0])
        };
        for frame in &mut out[..count] {
            for (value, state) in frame.iter_mut().zip(&mut self.state) {
                let x = *value;
                let y = b[0] * x + state[0];
                state[0] = b[1] * x - a[0] * y + state[1];
                state[1] = b[2] * x - a[1] * y;
                *value = y;
            }
        }
        // Numbers too small to hear are slow to compute with.
        for value in self.state.iter_mut().flatten() {
            if value.abs() < 1e-15 {
                *value = 0.0;
            }
        }
        count
    }

    fn reset(&mut self) {
        self.state = [[0.0; 2]; 2];
    }
}
