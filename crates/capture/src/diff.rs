use image::RgbaImage;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const GRID_W: usize = 64;
const GRID_H: usize = 36;
const CELL_GRID_W: usize = 32;
const CELL_GRID_H: usize = 18;
const CELL_LUMA_DELTA: u32 = 18;

/// Fast downsampled grayscale SAD (returns 0.0 for identical frames, 1.0 for max difference).
pub fn frame_change_score(prev: &RgbaImage, curr: &RgbaImage) -> f32 {
    let pw = prev.width().max(1);
    let ph = prev.height().max(1);
    let cw = curr.width().max(1);
    let ch = curr.height().max(1);

    let mut diff_sum: u64 = 0;
    let total = (GRID_W * GRID_H) as u64;

    for gy in 0..GRID_H {
        let py = ((gy as u32) * ph) / (GRID_H as u32);
        let cy = ((gy as u32) * ch) / (GRID_H as u32);
        for gx in 0..GRID_W {
            let px = ((gx as u32) * pw) / (GRID_W as u32);
            let cx = ((gx as u32) * cw) / (GRID_W as u32);
            let p = prev.get_pixel(px.min(pw - 1), py.min(ph - 1)).0;
            let c = curr.get_pixel(cx.min(cw - 1), cy.min(ch - 1)).0;
            let pg = (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10;
            let cg = (c[0] as i32 * 3 + c[1] as i32 * 6 + c[2] as i32) / 10;
            diff_sum += (pg - cg).unsigned_abs() as u64;
        }
    }

    (diff_sum as f32) / ((total * 255) as f32)
}

/// Fraction of `32×18` grid cells whose luminance changed by at least `CELL_LUMA_DELTA`.
/// Robust against small localized motion such as ticking countdown timers or progress bars.
pub fn changed_cell_ratio(prev: &RgbaImage, curr: &RgbaImage) -> f32 {
    let pw = prev.width().max(1);
    let ph = prev.height().max(1);
    let cw = curr.width().max(1);
    let ch = curr.height().max(1);

    let mut changed: u32 = 0;
    let total = (CELL_GRID_W * CELL_GRID_H) as f32;

    for gy in 0..CELL_GRID_H {
        let py = ((gy as u32) * ph + ph / 2) / (CELL_GRID_H as u32);
        let cy = ((gy as u32) * ch + ch / 2) / (CELL_GRID_H as u32);
        for gx in 0..CELL_GRID_W {
            let px = ((gx as u32) * pw + pw / 2) / (CELL_GRID_W as u32);
            let cx = ((gx as u32) * cw + cw / 2) / (CELL_GRID_W as u32);
            let p = prev.get_pixel(px.min(pw - 1), py.min(ph - 1)).0;
            let c = curr.get_pixel(cx.min(cw - 1), cy.min(ch - 1)).0;
            let pg = (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10;
            let cg = (c[0] as i32 * 3 + c[1] as i32 * 6 + c[2] as i32) / 10;
            if (pg - cg).unsigned_abs() >= CELL_LUMA_DELTA {
                changed += 1;
            }
        }
    }

    (changed as f32) / total
}

fn is_timer_token(token: &str) -> bool {
    if token.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    if let Some(prefix) = token
        .strip_suffix("ms")
        .or_else(|| token.strip_suffix('s'))
        .or_else(|| token.strip_suffix('с'))
    {
        return !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit());
    }
    false
}

/// Token-based Jaccard similarity for deduplicating OCR results (ignores countdown numbers).
pub fn text_similarity(a: &str, b: &str) -> f32 {
    let tokenize = |s: &str| -> HashSet<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| t.chars().count() >= 2)
            .map(str::to_string)
            .collect()
    };
    let all_a = tokenize(a);
    let all_b = tokenize(b);
    let alpha_a: HashSet<String> = all_a.iter().filter(|t| !is_timer_token(t)).cloned().collect();
    let alpha_b: HashSet<String> = all_b.iter().filter(|t| !is_timer_token(t)).cloned().collect();
    let (sa, sb) = if !alpha_a.is_empty() && !alpha_b.is_empty() {
        (alpha_a, alpha_b)
    } else {
        (all_a, all_b)
    };
    if sa.is_empty() && sb.is_empty() {
        return 1.0;
    }
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count() as f32;
    inter / union
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetectorState {
    Idle,
    MotionDetected(Instant),
    Triggered,
}

/// State machine that fires once a substantial portion of the frame changes vs baseline
/// and then stabilizes — ignoring small ticking timers or progress bars.
pub struct AutoTriggerDetector {
    state: DetectorState,
    baseline_frame: Option<RgbaImage>,
    prev_frame: Option<RgbaImage>,
    last_triggered_text: String,
    new_question_ratio: f32,
    settle_step_ratio: f32,
    flicker_reset_ratio: f32,
    stabilize_for: Duration,
}

impl Default for AutoTriggerDetector {
    fn default() -> Self {
        Self {
            state: DetectorState::Idle,
            baseline_frame: None,
            prev_frame: None,
            last_triggered_text: String::new(),
            new_question_ratio: 0.12,
            settle_step_ratio: 0.06,
            flicker_reset_ratio: 0.05,
            stabilize_for: Duration::from_millis(160),
        }
    }
}

impl AutoTriggerDetector {
    pub fn reset(&mut self) {
        self.state = DetectorState::Idle;
        self.baseline_frame = None;
        self.prev_frame = None;
        self.last_triggered_text.clear();
    }

    /// Returns `true` when enough of the frame changed vs baseline and stayed stable long enough.
    pub fn feed_frame(&mut self, frame: &RgbaImage, now: Instant) -> bool {
        let (Some(baseline), Some(prev)) = (&self.baseline_frame, &self.prev_frame) else {
            self.baseline_frame = Some(frame.clone());
            self.prev_frame = Some(frame.clone());
            return false;
        };
        let vs_baseline = changed_cell_ratio(baseline, frame);
        let vs_prev = changed_cell_ratio(prev, frame);
        self.prev_frame = Some(frame.clone());

        match self.state {
            DetectorState::Idle | DetectorState::Triggered => {
                if vs_baseline >= self.new_question_ratio {
                    self.state = DetectorState::MotionDetected(now);
                }
                false
            }
            DetectorState::MotionDetected(since) => {
                if vs_baseline < self.flicker_reset_ratio {
                    self.state = DetectorState::Idle;
                    false
                } else if vs_prev >= self.settle_step_ratio {
                    // Still animating; reset settle timer.
                    self.state = DetectorState::MotionDetected(now);
                    false
                } else if now.duration_since(since) >= self.stabilize_for {
                    self.baseline_frame = Some(frame.clone());
                    self.state = DetectorState::Triggered;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// Deduplicates OCR text against the last triggered question (>85% similarity ignored).
    pub fn accept_text(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.chars().count() < 5 {
            return false;
        }
        if !self.last_triggered_text.is_empty()
            && text_similarity(&self.last_triggered_text, trimmed) >= 0.85
        {
            return false;
        }
        self.last_triggered_text = trimmed.to_string();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn paint_rect(img: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32, color: Rgba<u8>) {
        for y in y0..(y0 + h).min(img.height()) {
            for x in x0..(x0 + w).min(img.width()) {
                img.put_pixel(x, y, color);
            }
        }
    }

    #[test]
    fn frame_change_score_detects_diff() {
        let black = RgbaImage::from_pixel(128, 72, Rgba([0, 0, 0, 255]));
        let white = RgbaImage::from_pixel(128, 72, Rgba([255, 255, 255, 255]));
        assert_eq!(frame_change_score(&black, &black), 0.0);
        assert!(frame_change_score(&black, &white) > 0.99);
        assert_eq!(changed_cell_ratio(&black, &black), 0.0);
        assert_eq!(changed_cell_ratio(&black, &white), 1.0);
    }

    #[test]
    fn auto_trigger_waits_for_stability() {
        let a = RgbaImage::from_pixel(64, 36, Rgba([10, 10, 10, 255]));
        let b = RgbaImage::from_pixel(64, 36, Rgba([220, 220, 220, 255]));
        let mut det = AutoTriggerDetector::default();
        let t0 = Instant::now();
        assert!(!det.feed_frame(&a, t0));
        assert!(!det.feed_frame(&b, t0 + Duration::from_millis(50)));
        assert!(!det.feed_frame(&b, t0 + Duration::from_millis(120)));
        assert!(det.feed_frame(&b, t0 + Duration::from_millis(250)));
        assert!(det.accept_text("What is the capital of France?"));
        assert!(!det.accept_text("What is the capital of France?"));
        assert!(det.accept_text("Which planet is closest to the Sun?"));
    }

    #[test]
    fn ignores_ticking_timer_in_corner() {
        let base = RgbaImage::from_pixel(320, 180, Rgba([18, 22, 30, 255]));
        let mut det = AutoTriggerDetector::default();
        let t0 = Instant::now();
        assert!(!det.feed_frame(&base, t0));

        // 40×30 corner patch = ~2% of total area.
        for i in 1..=10u64 {
            let mut f = base.clone();
            let c = if i % 2 == 0 {
                Rgba([240, 240, 240, 255])
            } else {
                Rgba([220, 80, 80, 255])
            };
            paint_rect(&mut f, 0, 0, 40, 30, c);
            assert!(!det.feed_frame(&f, t0 + Duration::from_millis(i * 90)));
        }
    }

    #[test]
    fn triggers_on_question_change_even_while_timer_ticks() {
        let base = RgbaImage::from_pixel(320, 180, Rgba([18, 22, 30, 255]));
        let mut det = AutoTriggerDetector::default();
        let t0 = Instant::now();
        assert!(!det.feed_frame(&base, t0));

        let mut q2 = base.clone();
        // Large question block (>25% of frame).
        paint_rect(&mut q2, 40, 40, 200, 90, Rgba([230, 230, 230, 255]));
        paint_rect(&mut q2, 0, 0, 40, 30, Rgba([240, 240, 240, 255]));
        assert!(!det.feed_frame(&q2, t0 + Duration::from_millis(90)));

        let mut q2_tick = q2.clone();
        paint_rect(&mut q2_tick, 0, 0, 40, 30, Rgba([220, 80, 80, 255]));
        assert!(!det.feed_frame(&q2_tick, t0 + Duration::from_millis(180)));

        let mut q2_tick2 = q2.clone();
        paint_rect(&mut q2_tick2, 0, 0, 40, 30, Rgba([240, 240, 240, 255]));
        assert!(det.feed_frame(&q2_tick2, t0 + Duration::from_millis(270)));
    }

    #[test]
    fn deduplicates_same_question_with_changing_countdown_numbers() {
        let mut det = AutoTriggerDetector::default();
        assert!(det.accept_text("10 Capital of France?"));
        assert!(!det.accept_text("09 Capital of France?"));
        assert!(!det.accept_text("8s Capital of France?"));
        assert!(!det.accept_text("0:07 Capital of France?"));
        assert!(det.accept_text("06 Capital of Italy?"));
    }
}
