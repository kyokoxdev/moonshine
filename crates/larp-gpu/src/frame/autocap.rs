//! A steady base rate for frame generation. Generated frames are spaced by
//! the title's frames, so a title that misses its asked interval now and then
//! (60 asked, 48 to 60 made) shows uneven motion and DLSS-G, FSR or XeSS
//! frame generation doubles the judder. While frame generation runs, this
//! lowers the pacing clock to the fastest step the title can hold (a cap,
//! never above what the title or the live setting asked) and raises it again
//! once the title has had headroom for a while, or at once when it has room
//! for the asked rate itself (a menu).
//!
//! `LARP_FG_AUTO_CAP`: `0`/`off` never, `1`/`always` also without frame
//! generation, anything else (the default) only while frames are generated.
//!
//! Two measures, both on the title's frame-origin thread: the frame time
//! (origin to origin, the truth about late frames) decides a drop; the busy
//! time (the frame minus what that thread slept in frame waits) decides a
//! raise, since a capped frame always takes the cap.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// The rates a cap may hold, fastest first.
/// Below 30 for cards that cannot make 30 with frame generation: 15 shows
/// as an even 30 at 2x, steadier than an uneven 15 to 19.
const STEPS: [u32; 16] = [144, 120, 100, 90, 80, 72, 60, 50, 45, 40, 36, 30, 25, 20, 18, 15];
/// Frames looked at (about a second at 60).
const WINDOW: usize = 64;
const CHECK_EVERY: u32 = 16;
const MIN_SAMPLES: usize = 32;
/// Longer frames are loads or stalls, not the title's pace.
const OUTLIER: Duration = Duration::from_millis(250);
/// The 90th percentile frame over the interval by this much: frames are late.
const LATE: f64 = 1.10;
/// Room left over the late frames when choosing a lower step.
const DROP_MARGIN: f64 = 1.03;
/// A faster step fits when the busy time's 90th percentile is within this
/// share of its interval.
const RAISE_FIT: f64 = 0.85;
/// How long a faster step must keep fitting before the cap goes up.
const HOLD: Duration = Duration::from_secs(3);
/// After a drop, no raise for this long; doubled while the cap flaps.
const BACKOFF_MIN: Duration = Duration::from_secs(10);
const BACKOFF_MAX: Duration = Duration::from_secs(120);
/// A drop this soon after a raise counts as a flap.
const FLAP: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Off,
    Generating,
    Always,
}

fn parse_mode(value: Option<&str>) -> Mode {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("0" | "off" | "false" | "no") => Mode::Off,
        Some("1" | "on" | "always" | "true" | "yes") => Mode::Always,
        _ => Mode::Generating,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let mode = parse_mode(std::env::var("LARP_FG_AUTO_CAP").ok().as_deref());
        tracing::info!(?mode, "frame pacing: automatic cap for frame generation");
        mode
    })
}

fn generating() -> bool {
    crate::dlssfg::generated_each() > 0 || crate::xefg::generating()
}

fn step_interval(fps: u32) -> Duration {
    Duration::from_micros((1_000_000 + u64::from(fps) / 2) / u64::from(fps))
}

fn scaled(d: Duration, by: f64) -> Duration {
    Duration::from_secs_f64(d.as_secs_f64() * by)
}

thread_local! {
    /// This thread waits for the frame origin.
    static ORIGIN: Cell<bool> = const { Cell::new(false) };
    /// What it slept in frame waits since its last frame began.
    static SLEPT: Cell<Duration> = const { Cell::new(Duration::ZERO) };
}

/// The pacer holds samples or a cap (so frame generation turning off has
/// something to clear).
static ENGAGED: AtomicBool = AtomicBool::new(false);

/// Called by every frame wait once it has slept `slept`.
pub(super) fn waited(origin: bool, slept: Duration) {
    if origin {
        ORIGIN.with(|o| o.set(true));
    }
    if ORIGIN.with(Cell::get) {
        SLEPT.with(|s| s.set(s.get().saturating_add(slept)));
    }
}

/// Called as each title frame begins (origin event).
pub(super) fn frame() {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    let now = Instant::now();
    let slept = SLEPT.with(|s| s.replace(Duration::ZERO));
    let active = mode == Mode::Always || generating();
    if !active && !ENGAGED.load(Relaxed) {
        return;
    }
    let mut guard = super::clock();
    let clock = &mut *guard;
    if !active {
        ENGAGED.store(false, Relaxed);
        if clock.pacer.reset() {
            clock.repace();
            tracing::info!("frame pacing: frame generation off, automatic cap lifted");
        }
        return;
    }
    ENGAGED.store(true, Relaxed);
    let asked = clock.asked_interval();
    if let Some(cap) = clock.pacer.frame(now, slept, asked) {
        clock.repace();
        match cap {
            Some(fps) => tracing::info!(
                fps,
                ?asked,
                "frame pacing: holding a steady base rate for frame generation"
            ),
            None => tracing::info!(
                ?asked,
                "frame pacing: automatic cap lifted, the title keeps its asked rate"
            ),
        }
    }
}

pub(super) struct Pacer {
    frame_us: [u32; WINDOW],
    busy_us: [u32; WINDOW],
    len: usize,
    next: usize,
    since_check: u32,
    last_begin: Option<Instant>,
    /// Index in [`STEPS`] of the cap held now.
    level: Option<usize>,
    fits_since: Option<Instant>,
    raise_after: Option<Instant>,
    backoff: Duration,
    last_raise: Option<Instant>,
}

impl Default for Pacer {
    fn default() -> Self {
        Self::new()
    }
}

impl Pacer {
    pub(super) const fn new() -> Self {
        Self {
            frame_us: [0; WINDOW],
            busy_us: [0; WINDOW],
            len: 0,
            next: 0,
            since_check: 0,
            last_begin: None,
            level: None,
            fits_since: None,
            raise_after: None,
            backoff: BACKOFF_MIN,
            last_raise: None,
        }
    }

    /// The interval to pace at when the title (or the live setting) asks
    /// for `asked`: a cap only ever lengthens it.
    pub(super) fn interval(&self, asked: Duration) -> Duration {
        self.level
            .map_or(asked, |l| asked.max(step_interval(STEPS[l])))
    }

    /// Forget everything; whether a cap was held.
    fn reset(&mut self) -> bool {
        let capped = self.level.is_some();
        *self = Self {
            backoff: self.backoff,
            ..Self::new()
        };
        capped
    }

    /// One frame began at `now`; `Some` when the cap changed (to the rate
    /// held, or `None` for none).
    fn frame(&mut self, now: Instant, slept: Duration, asked: Duration) -> Option<Option<u32>> {
        if let Some(prev) = self.last_begin.replace(now) {
            let frame = now.saturating_duration_since(prev);
            if frame <= OUTLIER {
                let busy = frame.saturating_sub(slept);
                self.push(frame, busy);
            }
        }
        self.since_check += 1;
        if self.since_check < CHECK_EVERY {
            return None;
        }
        self.since_check = 0;
        self.decide(now, asked)
    }

    fn clear_samples(&mut self) {
        self.len = 0;
        self.next = 0;
    }

    fn push(&mut self, frame: Duration, busy: Duration) {
        self.frame_us[self.next] = frame.as_micros().min(u128::from(u32::MAX)) as u32;
        self.busy_us[self.next] = busy.as_micros().min(u128::from(u32::MAX)) as u32;
        self.next = (self.next + 1) % WINDOW;
        self.len = (self.len + 1).min(WINDOW);
    }

    fn p90(samples: &[u32]) -> Duration {
        let mut sorted = [0u32; WINDOW];
        let sorted = &mut sorted[..samples.len()];
        sorted.copy_from_slice(samples);
        let at = (samples.len() * 9 / 10).min(samples.len() - 1);
        Duration::from_micros(u64::from(*sorted.select_nth_unstable(at).1))
    }

    /// A step may hold only rates below the asked one.
    fn eligible(level: usize, asked: Duration) -> bool {
        step_interval(STEPS[level]) > scaled(asked, 1.01)
    }

    fn decide(&mut self, now: Instant, asked: Duration) -> Option<Option<u32>> {
        // The title or the live setting asked for a rate at or below the cap.
        if self.level.is_some_and(|l| !Self::eligible(l, asked)) {
            self.level = None;
        }
        if self.len < MIN_SAMPLES {
            return None;
        }
        let current = self.interval(asked);
        let frame = Self::p90(&self.frame_us[..self.len]);
        let busy = Self::p90(&self.busy_us[..self.len]);

        if frame > scaled(current, LATE) {
            self.fits_since = None;
            let need = scaled(frame, DROP_MARGIN);
            let slowest = STEPS.len() - 1;
            let level = (0..STEPS.len())
                .find(|&l| Self::eligible(l, asked) && step_interval(STEPS[l]) >= need)
                .or_else(|| Self::eligible(slowest, asked).then_some(slowest))?;
            if self.level.is_some_and(|held| held >= level) {
                return None;
            }
            self.backoff = if self
                .last_raise
                .is_some_and(|t| now.saturating_duration_since(t) < FLAP)
            {
                (self.backoff * 2).min(BACKOFF_MAX)
            } else {
                BACKOFF_MIN
            };
            self.raise_after = Some(now + self.backoff);
            self.level = Some(level);
            self.clear_samples();
            return Some(Some(STEPS[level]));
        }

        let held = self.level?;
        // Every frame since the last check fits the asked rate itself (a
        // menu, the map): lift the cap at once, not a step per hold after
        // the backoff, which kept menus at 15 for up to two minutes.
        let recent = self.len.min(CHECK_EVERY as usize);
        let roomy = (1..=recent)
            .map(|back| self.busy_us[(self.next + WINDOW - back) % WINDOW])
            .max()
            .is_some_and(|us| Duration::from_micros(u64::from(us)) <= scaled(asked, RAISE_FIT));
        if roomy {
            self.fits_since = None;
            self.last_raise = Some(now);
            self.level = None;
            self.clear_samples();
            return Some(None);
        }
        let faster = held.checked_sub(1).filter(|&l| Self::eligible(l, asked));
        let faster_interval = faster.map_or(asked, |l| step_interval(STEPS[l]));
        if busy > scaled(faster_interval, RAISE_FIT) {
            self.fits_since = None;
            return None;
        }
        let since = *self.fits_since.get_or_insert(now);
        if now.saturating_duration_since(since) < HOLD || self.raise_after.is_some_and(|t| now < t)
        {
            return None;
        }
        self.fits_since = None;
        self.last_raise = Some(now);
        self.level = faster;
        // Frames made under the slower cap say nothing about lateness now.
        self.clear_samples();
        Some(faster.map(|l| STEPS[l]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIXTY: Duration = Duration::from_micros(16_667);

    /// Runs `frames` frames of `frame` length (busy `busy`) from `t`,
    /// returning the changes seen.
    fn run(
        p: &mut Pacer,
        t: &mut Instant,
        asked: Duration,
        frames: u32,
        frame: Duration,
        busy: Duration,
    ) -> Vec<Option<u32>> {
        let mut changes = Vec::new();
        for _ in 0..frames {
            *t += frame;
            if let Some(c) = p.frame(*t, frame.saturating_sub(busy), asked) {
                changes.push(c);
            }
        }
        changes
    }

    #[test]
    fn parses_mode() {
        assert_eq!(parse_mode(None), Mode::Generating);
        assert_eq!(parse_mode(Some("0")), Mode::Off);
        assert_eq!(parse_mode(Some(" OFF ")), Mode::Off);
        assert_eq!(parse_mode(Some("1")), Mode::Always);
        assert_eq!(parse_mode(Some("always")), Mode::Always);
        assert_eq!(parse_mode(Some("fg")), Mode::Generating);
    }

    #[test]
    fn steady_title_is_left_alone() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        assert!(run(&mut p, &mut t, SIXTY, 600, SIXTY, Duration::from_millis(12)).is_empty());
        assert_eq!(p.interval(SIXTY), SIXTY);
    }

    #[test]
    fn late_title_drops_to_a_step_it_holds_and_never_above_asked() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        // 60 asked, about 48 made.
        let made = Duration::from_micros(20_800);
        let changes = run(&mut p, &mut t, SIXTY, 64, made, made);
        assert_eq!(changes, [Some(45)]);
        assert_eq!(p.interval(SIXTY), step_interval(45));
        // Asking for less than the cap leaves the title's ask.
        assert_eq!(
            p.interval(Duration::from_millis(25)),
            Duration::from_millis(25)
        );
    }

    #[test]
    fn a_few_hitches_do_not_drop() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        for _ in 0..20 {
            assert!(run(&mut p, &mut t, SIXTY, 30, SIXTY, Duration::from_millis(12)).is_empty());
            assert!(
                run(
                    &mut p,
                    &mut t,
                    SIXTY,
                    2,
                    Duration::from_millis(40),
                    Duration::from_millis(40)
                )
                .is_empty()
            );
        }
        // Loads are not the pace.
        assert!(
            run(
                &mut p,
                &mut t,
                SIXTY,
                40,
                Duration::from_millis(400),
                Duration::from_millis(400)
            )
            .is_empty()
        );
    }

    /// A paced title whose frames take `work`: each frame lasts the paced
    /// interval or the work, whichever is longer.
    fn title(
        p: &mut Pacer,
        t: &mut Instant,
        asked: Duration,
        frames: u32,
        work: Duration,
    ) -> Vec<Option<u32>> {
        let mut changes = Vec::new();
        for _ in 0..frames {
            let frame = p.interval(asked).max(work);
            *t += frame;
            if let Some(c) = p.frame(*t, frame - work, asked) {
                changes.push(c);
            }
        }
        changes
    }

    #[test]
    fn raises_one_step_after_the_hold_and_backoff() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        assert_eq!(
            title(&mut p, &mut t, SIXTY, 64, Duration::from_micros(20_800)),
            [Some(45)]
        );
        // The title now needs 15 ms: room for 50, not 60. Not before the
        // backoff (10 s, 450 frames at 45).
        let work = Duration::from_millis(15);
        assert!(title(&mut p, &mut t, SIXTY, 400, work).is_empty());
        assert_eq!(title(&mut p, &mut t, SIXTY, 100, work), [Some(50)]);
        assert!(title(&mut p, &mut t, SIXTY, 400, work).is_empty());
        // 12 ms fits the asked 60 itself: lifted at the next check.
        let work = Duration::from_millis(12);
        assert_eq!(title(&mut p, &mut t, SIXTY, 40, work), [None]);
        assert_eq!(p.interval(SIXTY), SIXTY);
        assert!(title(&mut p, &mut t, SIXTY, 600, work).is_empty());
    }

    #[test]
    fn a_cheap_menu_lifts_the_cap_at_once() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        let thirty = step_interval(30);
        // Gameplay at 15 to 18 under a 30 ask, flapping to the longest backoff.
        assert_eq!(title(&mut p, &mut t, thirty, 64, Duration::from_millis(60)), [Some(15)]);
        p.backoff = BACKOFF_MAX;
        p.raise_after = Some(t + BACKOFF_MAX);
        // A menu needs 5 ms: lifted within a few seconds, not after 120.
        let changes = title(&mut p, &mut t, thirty, 64, Duration::from_millis(5));
        assert_eq!(changes, [None]);
        assert_eq!(p.interval(thirty), thirty);
        // Back in the world, the cap returns.
        assert_eq!(title(&mut p, &mut t, thirty, 64, Duration::from_millis(60)), [Some(15)]);
    }

    #[test]
    fn gameplay_that_only_fits_a_faster_step_still_waits() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        let thirty = step_interval(30);
        title(&mut p, &mut t, thirty, 64, Duration::from_millis(60));
        p.raise_after = Some(t + BACKOFF_MAX);
        // 45 ms fits 18 (55.6 ms) but not 30: no lift inside the backoff.
        assert!(title(&mut p, &mut t, thirty, 600, Duration::from_millis(45)).is_empty());
    }

    #[test]
    fn flapping_backs_off_longer() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        title(&mut p, &mut t, SIXTY, 64, Duration::from_micros(20_800));
        assert_eq!(
            title(&mut p, &mut t, SIXTY, 500, Duration::from_millis(15)),
            [Some(50)]
        );
        // Late again right after the raise.
        assert_eq!(
            title(&mut p, &mut t, SIXTY, 64, Duration::from_millis(23)),
            [Some(40)]
        );
        assert_eq!(p.backoff, BACKOFF_MIN * 2);
        // A title that settles holds the step it can make.
        assert!(title(&mut p, &mut t, SIXTY, 300, Duration::from_millis(23)).is_empty());
    }

    #[test]
    fn floor_is_fifteen_and_never_below_the_ask() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        let slow = Duration::from_millis(80);
        assert_eq!(run(&mut p, &mut t, SIXTY, 64, slow, slow), [Some(15)]);
        let mut p = Pacer::new();
        let fifteen = step_interval(15);
        assert!(run(&mut p, &mut t, fifteen, 200, slow, slow).is_empty());
        // 30 asked, 17 to 19 made: held at 15.
        let mut p = Pacer::new();
        let made = Duration::from_millis(56);
        assert_eq!(run(&mut p, &mut t, step_interval(30), 64, made, made), [Some(15)]);
    }

    #[test]
    fn reset_lifts_the_cap_and_keeps_backoff() {
        let mut p = Pacer::new();
        let mut t = Instant::now();
        let made = Duration::from_micros(20_800);
        run(&mut p, &mut t, SIXTY, 64, made, made);
        p.backoff = BACKOFF_MAX;
        assert!(p.reset());
        assert_eq!(p.interval(SIXTY), SIXTY);
        assert_eq!(p.backoff, BACKOFF_MAX);
        assert!(!p.reset());
    }
}
