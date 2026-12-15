//! How far the title's frames may run ahead of the card.
//!
//! Nothing held the title's submit thread to the card before: it could
//! begin frame after frame while the card was still drawing earlier ones,
//! up to the few presents the swap chain queues before `Present` blocks.
//! Frames that wait in that queue reach the screen in bursts: two close
//! together after the card catches up, then a long gap. Frame generation
//! spaces its frames by the title's, so the bursts show as judder, and the
//! frames read their input later than they need to.
//!
//! Here each of the title's presents notes how many submissions had been
//! started by then ([`presented`]). When the submit thread begins a frame
//! (the origin event, [`crate::frame`]), it first waits until the card has
//! finished the frame [`frames_ahead`] frames before the last one presented
//! ([`before_frame`]). With the default of one, the card may still draw the
//! last frame while the title builds the next, and no frame waits behind
//! two others. The wait comes before the pacing clock's own, whose ticks are
//! absolute, so it shortens that sleep instead of adding to it.
//!
//! `LARP_FRAMES_AHEAD` sets the number: 1 (the default), 2 or 3, or 0 or
//! `off` for the old behaviour. With Reflex on, the driver already holds the
//! title back at its tick, so the wait here mostly finds the frame finished.
//! A wait is bounded ([`LONGEST`]); if waits keep running out (a card that
//! stopped, or work that waits for the title), the limit turns itself off.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The longest a frame waits for the card here.
const LONGEST: Duration = Duration::from_millis(100);
/// Waits that run out before the limit turns itself off for the run.
const GIVE_UP_AFTER: u64 = 8;
/// Presents remembered: more than the deepest setting needs.
const KEPT: usize = 4;

/// `LARP_FRAMES_AHEAD`: how many frames the title may build ahead of the
/// last one the card is still drawing; `None` when off.
pub(crate) fn frames_ahead() -> Option<usize> {
    static AHEAD: OnceLock<Option<usize>> = OnceLock::new();
    *AHEAD.get_or_init(|| {
        let asked = std::env::var("LARP_FRAMES_AHEAD").ok();
        let n = parse(asked.as_deref());
        match n {
            Some(n) => tracing::info!(frames_ahead = n, "frame queue: the title builds at most this many frames ahead of the card"),
            None => tracing::info!("frame queue: not limited (LARP_FRAMES_AHEAD off)"),
        }
        n
    })
}

fn parse(asked: Option<&str>) -> Option<usize> {
    match asked.map(|v| v.trim().to_ascii_lowercase()) {
        None => Some(1),
        Some(v) if v.is_empty() => Some(1),
        Some(v) if v == "0" || v == "off" || v == "false" => None,
        Some(v) => match v.parse::<usize>() {
            Ok(n) => Some(n.clamp(1, KEPT - 1)),
            Err(_) => Some(1),
        },
    }
}

/// Submissions started at each of the last presents, oldest first.
static MARKS: Mutex<VecDeque<u64>> = Mutex::new(VecDeque::new());
static GAVE_UP: AtomicBool = AtomicBool::new(false);
static RAN_OUT: AtomicU64 = AtomicU64::new(0);
/// Since the last line: frames begun, frames that waited, microseconds
/// waited in all and at most.
static BEGUN: AtomicU64 = AtomicU64::new(0);
static WAITED: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);
static LONGEST_US: AtomicU64 = AtomicU64::new(0);

fn marks() -> std::sync::MutexGuard<'static, VecDeque<u64>> {
    MARKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The title presents: `started` submissions had been started by then.
pub(crate) fn presented(started: u64) {
    if frames_ahead().is_none() {
        return;
    }
    let mut m = marks();
    if m.len() == KEPT {
        m.pop_front();
    }
    m.push_back(started);
}

/// The submission the card must have finished before a frame begins, with
/// `ahead` frames allowed ahead of the newest present: that of the present
/// `ahead` before the newest, if there was one.
fn must_finish(marks: &VecDeque<u64>, ahead: usize) -> Option<u64> {
    marks.len().checked_sub(ahead + 1).and_then(|i| marks.get(i)).copied().filter(|&n| n != 0)
}

/// The submit thread begins a frame: waits, bounded, until the card has
/// caught up to within [`frames_ahead`] frames.
pub(crate) fn before_frame() {
    let Some(ahead) = frames_ahead() else { return };
    if GAVE_UP.load(Relaxed) {
        return;
    }
    BEGUN.fetch_add(1, Relaxed);
    let Some(target) = must_finish(&marks(), ahead) else { return };
    if crate::host::finished() >= target {
        return;
    }
    let _zone = larp_tracy::zone!("frame queue: wait for the card");
    let start = Instant::now();
    let caught_up = crate::host::wait_finished(target, LONGEST);
    let us = start.elapsed().as_micros() as u64;
    WAITED.fetch_add(1, Relaxed);
    WAITED_US.fetch_add(us, Relaxed);
    LONGEST_US.fetch_max(us, Relaxed);
    if !caught_up {
        let n = RAN_OUT.fetch_add(1, Relaxed) + 1;
        if n >= GIVE_UP_AFTER && !GAVE_UP.swap(true, Relaxed) {
            tracing::warn!(
                waits = n,
                "frame queue: the card did not catch up within {} ms {n} times; the limit is off for the rest of the run",
                LONGEST.as_millis()
            );
        }
    }
}

/// For the frame-rate line.
pub(crate) fn line() {
    let begun = BEGUN.swap(0, Relaxed);
    let waited = WAITED.swap(0, Relaxed);
    let us = WAITED_US.swap(0, Relaxed);
    let longest = LONGEST_US.swap(0, Relaxed);
    if begun == 0 || waited == 0 {
        return;
    }
    tracing::debug!(
        "frame queue: {waited} of {begun} frames waited for the card, {:.2} ms on average, {:.1} ms the longest",
        us as f64 / waited as f64 / 1000.0,
        longest as f64 / 1000.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_defaults_to_one_and_clamps() {
        assert_eq!(parse(None), Some(1));
        assert_eq!(parse(Some("")), Some(1));
        assert_eq!(parse(Some("2")), Some(2));
        assert_eq!(parse(Some("9")), Some(3));
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("OFF")), None);
        assert_eq!(parse(Some("x")), Some(1));
    }

    #[test]
    fn waits_for_the_present_before_the_newest() {
        let marks: VecDeque<u64> = [10, 20, 30].into_iter().collect();
        assert_eq!(must_finish(&marks, 1), Some(20));
        assert_eq!(must_finish(&marks, 2), Some(10));
        assert_eq!(must_finish(&marks, 3), None);
        let one: VecDeque<u64> = [5].into_iter().collect();
        assert_eq!(must_finish(&one, 1), None);
        let none_started: VecDeque<u64> = [0, 7].into_iter().collect();
        assert_eq!(must_finish(&none_started, 1), None);
    }
}
