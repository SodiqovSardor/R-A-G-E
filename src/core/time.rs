use std::time::Instant;

pub const MAX_FRAME_DT: f32 = 0.05;
pub const MAX_FIXED_SUBSTEPS: u32 = 5;

pub struct Time {
    last: Instant,
    pub dt: f32,
    pub raw_dt: f32,
    pub elapsed: f32,
    pub frame_count: u64,
    pub fps: f32,
    pub fixed_dt: f32,
    accumulator: f32,
    substeps_this_frame: u32,
}

impl Time {
    pub fn new() -> Self {
        Self {
            last: Instant::now(),
            dt: 0.0,
            raw_dt: 0.0,
            elapsed: 0.0,
            frame_count: 0,
            fps: 0.0,
            fixed_dt: 1.0 / 60.0,
            accumulator: 0.0,
            substeps_this_frame: 0,
        }
    }

    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.tick_delta(raw_dt)
    }

    pub fn tick_delta(&mut self, raw_dt: f32) -> f32 {
        let raw_dt = raw_dt.max(0.0);
        let dt = raw_dt.min(MAX_FRAME_DT);
        self.raw_dt = raw_dt;
        self.dt = dt;
        self.elapsed += dt;
        self.frame_count = self.frame_count.saturating_add(1);
        self.substeps_this_frame = 0;

        if raw_dt > 0.0 {
            let instantaneous = 1.0 / raw_dt;
            self.fps = if self.fps <= 0.0 {
                instantaneous
            } else {
                self.fps * 0.9 + instantaneous * 0.1
            };
        }

        self.accumulator += dt;
        dt
    }

    pub fn consume_fixed_step(&mut self) -> bool {
        if self.fixed_dt <= 0.0 || self.substeps_this_frame >= MAX_FIXED_SUBSTEPS {
            return false;
        }
        if self.accumulator >= self.fixed_dt {
            self.accumulator -= self.fixed_dt;
            self.substeps_this_frame += 1;
            true
        } else {
            false
        }
    }

    #[allow(dead_code)] // Public interpolation alpha used by tests and future fixed-step interpolation.
    pub fn alpha(&self) -> f32 {
        if self.fixed_dt <= 0.0 {
            0.0
        } else {
            (self.accumulator / self.fixed_dt).clamp(0.0, 1.0)
        }
    }
}

impl Default for Time {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dt_is_clamped_but_raw_dt_is_not() {
        let mut time = Time::new();
        time.tick_delta(0.5);
        assert_eq!(time.raw_dt, 0.5);
        assert_eq!(time.dt, MAX_FRAME_DT);
        assert_eq!(time.frame_count, 1);
        assert!(time.elapsed > 0.0);
    }

    #[test]
    fn fixed_timestep_consumes_and_caps_substeps() {
        let mut time = Time::new();
        time.fixed_dt = 0.01;
        time.tick_delta(1.0);
        assert_eq!(time.dt, MAX_FRAME_DT);
        let mut steps = 0;
        while time.consume_fixed_step() {
            steps += 1;
        }
        assert_eq!(steps, MAX_FIXED_SUBSTEPS);
        assert!(time.alpha() >= 0.0 && time.alpha() <= 1.0);
        assert!(!time.consume_fixed_step());
    }

    #[test]
    fn fixed_steps_accumulate_across_frames() {
        let mut time = Time::new();
        time.fixed_dt = 0.02;
        time.tick_delta(0.01);
        assert!(!time.consume_fixed_step());
        time.tick_delta(0.02);
        assert!(time.consume_fixed_step());
        assert!(!time.consume_fixed_step());
    }
}
