pub const ROW_HEIGHT: f32 = 28.0;
pub const OVERSCAN: usize = 6;

pub fn visible_range(
    scroll_y: f32,
    viewport_h: f32,
    row_h: f32,
    total: usize,
    overscan: usize,
) -> std::ops::Range<usize> {
    if total == 0 || row_h <= 0.0 {
        return 0..0;
    }
    let first = (scroll_y.max(0.0) / row_h).floor() as usize;
    let visible = (viewport_h.max(0.0) / row_h).ceil() as usize + 1;
    let start = first.saturating_sub(overscan).min(total);
    let end = (first + visible + overscan).min(total);
    start..end
}
