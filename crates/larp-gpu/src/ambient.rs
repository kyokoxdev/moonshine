//! A stand-in for the indirect light the title traces rays for, so that
//! ray tracing can be off on cards without the memory or time for it
//! (`LARP_RT=off`: no structures built, no positions pool, every ray
//! misses). Ported from Jayopur's 4 GB build (its gpu crate's
//! `src/ambient.rs`, GPL-3.0-or-later), measured there on
//! a 4 GB RTX 3050 Ti laptop: ray tracing off saved about 40 ms a frame.
//!
//! With ray tracing off (`crate::rt::off`) the title's rays find nothing. Its program that resolves the diffuse light
//! of its screen probes (`CS_ScreenProbes_TemporalResolve_*`) then leaves the
//! sky's light outdoors, nothing indoors (walls are black where no lamp or
//! sun reaches) and, in blocks of the picture's tiles, what the probes'
//! memory held. Right after that program the light is raised to an estimate
//! and bounded by a multiple of it.
//!
//! That a stand-in can be put there, and in which of the program's images,
//! is beloooo's find (Belobug's AMD fork, 06031237, 4f45ab88, cd9f78ce,
//! GPL-3.0-or-later), which puts a constant there, shaded in creases from the
//! scene's depth. The estimate here is worked out from the frame instead, so
//! it follows the hour, the room and its lamps by itself: the light the
//! visible surfaces send out (the title keeps it for its own screen traces:
//! `CS_CacheScreenSpaceRadiance`, the frame before) is averaged in 64x36
//! cells, and every point gets the mean of the cells weighted by the share of
//! its surroundings they cover, as a directional value (first-order harmonics
//! at 160x90 points, taken between them by depth).
//!
//! What it assumes: what is not on screen sends out what is (with a slow
//! mean of the last seconds, so that turning into a dark corner is not black
//! at once). No occlusion but the creases'.
//!
//! Defaults (Jayopur's 4 GB profile but for `ONCE` and `FLOOR`;
//! each only applies with ray tracing off): `LARP_AMBIENT=1`,
//! `LARP_AMBIENT_SPECULAR=1`, `LARP_AMBIENT_ONCE=0`, `LARP_AMBIENT_FLOOR=0`,
//! `LARP_AMBIENT_SHADE=0,0.5`, `LARP_AMBIENT_AIR=2`, `LARP_AMBIENT_MOST=3`,
//! `LARP_AMBIENT_INSIDE=0.7` ([`inside_level`]), `LARP_AMBIENT_NOISE=0`
//! ([`noise`]).
//!
//! `LARP_AMBIENT`:
//! - `0`/`off`: the title's own output (dark where no lamp or sun reaches).
//! - a number: that share of the estimate (1: all of it).
//! - `constant:<level>`: the constant, as beloooo's fork has it.
//!
//! `LARP_AMBIENT_SHADE=<strength>,<radius in metres>` sets the creases (off by
//! default: `0.5,0.5` was the tuning before).
//!
//! The air of a room is lit by the same probes: without rays they hold the
//! sky's light indoors too, a brown veil at sunset. `LARP_AMBIENT_AIR`
//! bounds what the air scatters by a multiple of the light around.
//!
//! `LARP_AMBIENT_ONCE=1`: one bounce of the title's own light, without the
//! stand-in's light coming back to it ([`once`]). Off by default: with the
//! primary probes not dispatched (`LARP_RT_OFF_SKIP=probes`) the title's own
//! share is nothing, and the cells lost their lamps and sun too.
//!
//! Reflections are traced too, at half the picture's size: rays the
//! title's screen-space march resolves (`CS_ResolveScreenSpace`) take the
//! light seen on screen; the others go to the structures, find nothing, and
//! `CS_RayMiss` gives each the sky's light from the sky's cube maps.
//! `LARP_AMBIENT_SPECULAR` puts in, right after that program, the same
//! estimate taken along the reflected direction ([`Role::Miss`]); the
//! screen-space resolve that comes next still writes what it found over it.
//!
//! Two more, found at run time by their images' formats (each logs what it
//! took once, or every image of the program and stands down):
//! - [`Role::Cache`]: the title's world irradiance cache, which lights glass,
//!   steam, dust and other see-through surfaces, shades every ray as a miss
//!   (the sky's light) indoors too. Right after `CS_IrradianceCache_Shade*`
//!   its texels are held to `LARP_AMBIENT_CACHE` times the room's typical
//!   light, what is cut taking the room's colour. Unset or 0: as the title
//!   (the cache's passes are not dispatched with ray tracing off,
//!   `crate::pipeline::host` `rt_off_skip`; the room's colour also tinted
//!   water and glass outdoors).
//! - [`Role::Glint`]: right after `CS_ResolveScreenSpace` a lone texel of
//!   the reflections brighter than `LARP_AMBIENT_GLINT` (2) times the mean
//!   of its eight neighbours is held to it: the screen-space march finding
//!   a window for one pixel of a rough floor among misses, which the
//!   upscaler showed as frost. 0: as the title.
//!
//! - [`Role::ProbeMiss`]: the screen probes' rays that leave the screen find
//!   nothing, and `CS_ScreenProbe_RayMiss` gives them the sky's light,
//!   indoors too; the probes' history took it in frame after frame and a bar
//!   or club washed out to white within a minute or two (the stand-in off as
//!   well). Right after it, their light (a buffer of R9G9B9E5) is held to `LARP_AMBIENT_PROBE_MISS`
//!   (2) times the room's typical light, sky on screen or not (let go where
//!   sky showed, a door or window in view turned it white at once). Skipping the traces instead (`LARP_RT_OFF_SKIP=screen`)
//!   left their images unwritten, and the lighting flashed. 0: as the title.
//!
//! - [`Role::Lamps`]: the title sets lamps and lit screens that follow the
//!   light around them (the phone's, by day) by that same cache, read once a
//!   frame for each. Its passes not dispatched, they read darkness, and the
//!   phone's screen stayed at its least: black in daylight. Right after the
//!   program that reads it, each gets the room's typical light instead.
//!
//! Held to the world (`LARP_AMBIENT_STEADY=<ms>`, 400 when unset; 0: off):
//! the points' estimate is worked out from what is on screen, so a place
//! in the world took another estimate each frame as the view moved over it
//! (the cells and the points slide with the screen), and the shading crawled
//! and slid on walls and floors with every turn of the camera. Each point
//! now keeps its last estimates where they were in the world (by the
//! title's camera, [`note_camera`]) and moves to a new one over that time.
//!
//! What the stand-in does can be switched in play with F4 ([`cycle_view`]):
//! `steady` (the default), `before` (not held to the world, as before),
//! `flat` (one light for the whole picture: nothing on screen can move it
//! from place to place) and `off` (the title's own: dark indoors). Each
//! switch is shown at the top for a few seconds and logged; the first is
//! `LARP_AMBIENT_VIEW=steady|before|flat|off`.
//!
//! Water's reflections (the miss program's third layer) keep the title's sky,
//! but where no sky is on screen (indoors: a sink, a puddle, a toilet) they
//! are held to `LARP_AMBIENT_WATER` (3) times the room's typical light in
//! their own colour: water in a kitchen sink glowed white with the sky. 0:
//! as the title.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering as AtomicOrdering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::s;

use crate::host::{HostList, host};

/// Programs of the title the stand-in follows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    /// Resolves the diffuse light.
    Resolve,
    /// Keeps the light visible surfaces send out.
    Radiance,
    /// Adds the lamps' light to what the air scatters (the last program
    /// that writes that volume before it is summed up along the view).
    Air,
    /// Gives the reflection rays that found nothing the sky's light
    /// (`CS_RayMiss`, not `CS_RayMiss_Volumetrics` nor the screen probes').
    Miss,
    /// Shades the world irradiance cache's texels
    /// (`CS_IrradianceCache_Shade`, `_ShadeSecondary`).
    Cache,
    /// Writes what the screen-space march found over the reflections
    /// (`CS_ResolveScreenSpace`).
    Glint,
    /// Reads the light around each lamp and lit screen from the world
    /// irradiance cache (`CS_LightMixer_SampleIrradianceCache`).
    Lamps,
    /// Gives the screen probes' rays that found nothing the sky's light
    /// (`CS_ScreenProbe_RayMiss`).
    ProbeMiss,
}

/// The program's part in this, by its name in the container.
pub(crate) fn role(container: &[u8]) -> Option<Role> {
    let has = |name: &[u8]| container.windows(name.len()).any(|w| w == name);
    if has(b"CS_ScreenProbes_TemporalResolve") {
        Some(Role::Resolve)
    } else if has(b"CS_CacheScreenSpaceRadiance") {
        Some(Role::Radiance)
    } else if has(b"CS_AccumulateLocalLightInscatteringVolume") {
        Some(Role::Air)
    } else if has(b"CS_IrradianceCache_Shade") {
        Some(Role::Cache)
    } else if has(b"CS_ResolveScreenSpace") {
        Some(Role::Glint)
    } else if has(b"CS_LightMixer_SampleIrradianceCache") {
        Some(Role::Lamps)
    } else if has(b"CS_ScreenProbe_RayMiss") {
        Some(Role::ProbeMiss)
    } else if is_miss(container) {
        Some(Role::Miss)
    } else {
        None
    }
}

/// `CS_RayMiss_` and the eight hex digits of a variant's hash.
fn is_miss(container: &[u8]) -> bool {
    const NAME: &[u8] = b"CS_RayMiss_";
    container.windows(NAME.len() + 9).any(|w| {
        w.starts_with(NAME) && w[NAME.len()..NAME.len() + 8].iter().all(u8::is_ascii_hexdigit) && w[NAME.len() + 8] == b'_'
    })
}

/// Where the resolve writes the diffuse light (R9G9B9E5 as 32-bit integers)
/// and reads the scene's depth, and where the other writes the light of
/// visible surfaces: root parameter and place in its table, in dwords.
pub(crate) const LIGHT: (u8, u32) = (1, 176);
/// [`LIGHT`] in the Series S checkerboard resolve
/// (`CS_ScreenProbes_TemporalResolve_CB_*`), which writes it further on
/// (larpcity/larp#3083, dedfcfd). At (1, 176) that program has another
/// image of the same format: the stand-in raised it, not the frame's light,
/// so the light the title used flipped between raised and not.
pub(crate) const LIGHT_CHECKERBOARD: (u8, u32) = (1, 184);

/// Where the resolve in `container` writes the diffuse light.
pub(crate) fn light_at(container: &[u8]) -> (u8, u32) {
    const CB: &[u8] = b"CS_ScreenProbes_TemporalResolve_CB_";
    if container.windows(CB.len()).any(|w| w == CB) { LIGHT_CHECKERBOARD } else { LIGHT }
}
pub(crate) const DEPTH: (u8, u32) = (0, 464);
pub(crate) const RADIANCE: (u8, u32) = (1, 16);
/// Where the radiance program reads the frame's scales of light (four
/// floats: the one its light is stored by, its inverse, the one the lamps'
/// light is stored by, its inverse), and where [`Role::Lamps`]' program
/// writes the light around each lamp ([`LAMP_BYTES`] each).
pub(crate) const LUX: (u8, u32) = (0, 168);
pub(crate) const LAMPS: (u8, u32) = (1, 24);
/// Where the screen probes' miss program writes its rays' light (u44: a
/// buffer of R9G9B9E5, one a ray, the traces' hits in it as well).
pub(crate) const PROBE_MISS_LIGHT: (u8, u32) = (1, 112);
/// 27 half floats, nine harmonics in red, green and blue, and one unused.
const LAMP_BYTES: u64 = 56;
/// Where the light the air scatters is.
pub(crate) const AIR: (u8, u32) = (1, 32);
/// Where the miss program writes the reflected light (R11G11B10, half the
/// picture's size) and where it reads the depth it is given (a 32-bit depth
/// of the picture's size).
pub(crate) const MISS_LIGHT: (u8, u32) = (1, 104);
pub(crate) const MISS_DEPTH: (u8, u32) = (0, 1000);
/// The miss program's first root constant: which surfaces its rays are of.
pub(crate) const MISS_OPAQUE: u32 = 0;
pub(crate) const MISS_ALPHA: u32 = 1;
pub(crate) const MISS_WATER: u32 = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Set {
    Off,
    Estimate(f32),
    Constant(f32),
}

fn parse(set: &str) -> Set {
    let set = set.trim();
    let number = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v > 0.0);
    match set.strip_prefix("constant:") {
        Some(level) => number(level).map_or(Set::Off, Set::Constant),
        None => number(set).map_or(Set::Off, Set::Estimate),
    }
}

/// The variable `name`, or `default` where it is not set.
fn var(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn set() -> Set {
    static SET: OnceLock<Set> = OnceLock::new();
    *SET.get_or_init(|| parse(&var("LARP_AMBIENT", "1")))
}

/// Whether a stand-in is on (for the diffuse light or for reflections):
/// set, and the title's rays find nothing.
pub(crate) fn on() -> bool {
    (set() != Set::Off || specular().is_some()) && crate::rt::off()
}

/// `LARP_AMBIENT_SPECULAR=<share>[,<sky>]`: reflections whose rays found
/// nothing take `share` of the estimate along the reflected direction
/// instead of the sky's light; `sky` (0 to 1, 0 if not given) of them stays
/// the title's sky, made no brighter than the estimate. Unset: 1; 0: the
/// title's sky.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Specular {
    share: f32,
    sky: f32,
}

fn parse_specular(set: &str) -> Option<Specular> {
    let mut parts = set.split(',').map(|t| t.trim().parse::<f32>().ok().filter(|v| v.is_finite()));
    let share = parts.next().flatten().filter(|v| *v > 0.0)?;
    let sky = parts.next().flatten().map_or(0.0, |v| v.clamp(0.0, 1.0));
    Some(Specular { share, sky })
}

fn specular() -> Option<Specular> {
    static SET: OnceLock<Option<Specular>> = OnceLock::new();
    *SET.get_or_init(|| parse_specular(&var("LARP_AMBIENT_SPECULAR", "1")))
}

/// `LARP_AMBIENT_ONCE=1`: the estimate is one bounce of the light the
/// title's own lighting put there, not of the stand-in's too (stops pale
/// surfaces and lamps from blowing out via feedback). Unset: off. The keep
/// weighs a cell's whole light (lamps and sun included) by the title's
/// share of the indirect light alone; with the primary probes not
/// dispatched that share is about nothing everywhere, so every lit cell
/// counted as dark, the estimate fell to the floor and rooms took a flat
/// grey (and when the share came back for a frame, the room's own light:
/// the lighting flashed). Without it the estimate is several bounces, as
/// the title's irradiance cache gives with ray tracing on.
fn once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| var("LARP_AMBIENT_ONCE", "0").trim() == "1")
}

/// The most the air scatters, as a multiple of the light around
/// (`LARP_AMBIENT_AIR=<multiple>`; unset: 2; 0: what the title has).
fn air() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = var("LARP_AMBIENT_AIR", "2");
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.0)
    })
}

/// A multiple read from `name` (`default` when unset; 0 or unreadable: off).
fn multiple(name: &str, default: &str) -> f32 {
    var(name, default).trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.0)
}

/// `LARP_AMBIENT_CACHE`: the most the irradiance cache's texels keep, as a
/// multiple of the room's typical light ([`Role::Cache`]).
pub(crate) fn cache() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_CACHE", "0"))
}

/// `LARP_AMBIENT_WATER`: the most water's reflections keep where no sky is
/// on screen, as a multiple of the room's typical light (0: the title's).
pub(crate) fn water() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_WATER", "3"))
}

/// `LARP_AMBIENT_PROBE_MISS`: the most the screen probes' rays keep, as a
/// multiple of the room's typical light, sky on screen or not
/// ([`Role::ProbeMiss`]; 0: the title's).
pub(crate) fn probe_miss() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_PROBE_MISS", "2"))
}

/// `LARP_AMBIENT_GLINT`: the most a reflection texel keeps, as a multiple
/// of the mean of its neighbours ([`Role::Glint`]).
pub(crate) fn glint() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_GLINT", "2"))
}

/// The size of the reflections' image the miss program wrote last (width
/// in the high half), 0 before one: [`Role::Glint`] takes an image of it.
static MISS_SIZE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn miss_size() -> Option<(u64, u32)> {
    let v = MISS_SIZE.load(AtomicOrdering::Relaxed);
    (v != 0).then_some((v >> 32, v as u32))
}

/// How many times the estimate the title's own result may keep
/// (`LARP_AMBIENT_MOST=<multiple>`, 3 when unset; 0: 4).
fn most() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = var("LARP_AMBIENT_MOST", "3");
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(4.0)
    })
}

/// The share of the estimate kept indoors (no sky seen in the last seconds),
/// in the diffuse light and the reflections (`LARP_AMBIENT_INSIDE=<share>`;
/// unset: 0.7; 1: all of it, as outdoors). The cells take the light the
/// screen's surfaces send out, which holds the stand-in's own from the frame
/// before: each frame it comes back once more, times the surfaces' albedo,
/// with nothing of the room hidden from any point. In a white shop (albedo
/// near 0.8) that settled at about five times its lamps' light, the floor
/// and shelves washed to white; outdoors (darker ground, the sky's light
/// leaving) at about 1.3 times. At 0.7 the shop settles at about 2.3, the
/// street hardly moves.
fn inside_level() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = var("LARP_AMBIENT_INSIDE", "0.7");
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).map_or(1.0, |v| v.min(1.0))
    })
}

/// `LARP_AMBIENT_NOISE=1`: the creases' samples and the choice of points
/// turn with a noise that moves each frame, for the upscaler to gather.
/// Off by default (the same samples every frame): the resolve's image keeps
/// the brighter of the title's history and the estimate, so the history
/// hid the noise's dark draws wherever it held, and showed them where it
/// held nothing, at every edge the camera uncovered. The creases' shade and
/// the edges' dark rims crawled after every outline as the view moved.
fn noise() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| var("LARP_AMBIENT_NOISE", "0").trim() == "1")
}

/// How the slow mean of the light around follows the frames
/// (`LARP_AMBIENT_SETTLE=<time constant in ms>[,<jump factor>[,<fresh
/// seconds>]]`; unset: `250,3`; `0`: 0.04 of the way a frame, as before).
#[derive(Clone, Copy)]
struct Settle {
    ms: f32,
    jump: f32,
    fresh: f32,
}

fn settle() -> Option<Settle> {
    static SET: OnceLock<Option<Settle>> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = std::env::var("LARP_AMBIENT_SETTLE").unwrap_or_else(|_| "250,3".to_owned());
        let mut parts = set.split(',').map(|p| p.trim().parse::<f32>().ok());
        let ms = parts.next().flatten().filter(|v| v.is_finite() && *v > 0.0)?;
        let jump = parts.next().flatten().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(3.0);
        let fresh = parts.next().flatten().filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0);
        tracing::info!(
            ms,
            jump,
            fresh,
            "the stand-in's mean of the light around settles by the clock (LARP_AMBIENT_SETTLE)"
        );
        Some(Settle { ms, jump, fresh })
    })
}

fn follow(role: Role) -> f32 {
    match settle() {
        Some(settle) if role == Role::Radiance => 1.0 - (-frame_ms(role) / settle.ms).exp(),
        _ => 0.04,
    }
}

fn frame_ms(role: Role) -> f32 {
    use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
    static LAST: AtomicU64 = AtomicU64::new(0);
    static DT: AtomicU32 = AtomicU32::new(0x4204_0000); // 33.0
    if role != Role::Radiance {
        return f32::from_bits(DT.load(Relaxed));
    }
    static ASKED: AtomicU64 = AtomicU64::new(0);
    let now = crate::host::now_ms();
    if ASKED.swap(now, Relaxed) == now {
        return f32::from_bits(DT.load(Relaxed));
    }
    let last = LAST.swap(now, Relaxed);
    let dt = match now.saturating_sub(last) {
        0 => 1.0,
        dt if last == 0 || dt > 1000 => 33.0,
        dt => dt as f32,
    };
    DT.store(dt.to_bits(), Relaxed);
    dt
}

/// `LARP_AMBIENT_MEMORY=<seconds>`: how long the light seen stays where it
/// was in the world once it is off screen (`remember`); unset: 6; 0: off,
/// the estimate of what is on screen alone (the light around a window went
/// when the window left the screen, and "indoors" was "no sky on screen").
fn memory() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_MEMORY", "6"))
}

/// Places in the memory: [`MEMORY_SLOTS`] views, each written
/// [`memory`] / [`MEMORY_SLOTS`] after the last.
const MEMORY_SLOTS: u32 = 8;

/// Whether the stand-in asks for the title's camera ([`note_camera`]).
pub(crate) fn remembers() -> bool {
    memory() > 0.0 && on()
}

/// The title's camera in the world, as `crate::dlssfg` reads and checks it
/// at the upscaler's dispatch: its right, up and back axes and its place,
/// the tangent of half its vertical field of view, its near plane and its
/// width over height.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Camera {
    pub(crate) right: [f64; 3],
    pub(crate) up: [f64; 3],
    pub(crate) back: [f64; 3],
    pub(crate) at: [f64; 3],
    pub(crate) tan_y: f64,
    pub(crate) near: f64,
    pub(crate) aspect: f64,
}

static CAMERA: Mutex<Option<(Camera, u64)>> = Mutex::new(None);

pub(crate) fn note_camera(camera: Camera) {
    let was = CAMERA.lock().unwrap_or_else(|e| e.into_inner()).replace((camera, crate::host::now_ms()));
    if was.is_none() {
        tracing::info!(
            tan_y = camera.tan_y,
            near = camera.near,
            aspect = camera.aspect,
            seconds = memory(),
            "stand-in: the light seen stays where it was in the world once off screen (LARP_AMBIENT_MEMORY), by the title's camera"
        );
    }
}

/// The camera of the last upscaler dispatch: the frame before, as the
/// title's lists are recorded and run.
/// ponytail: a frame late; a turn of the camera within that frame puts the
/// places remembered that much aside. The title's own view constants at the
/// stand-in's dispatch would be exact, if their place were known.
fn camera() -> Option<Camera> {
    let kept = *CAMERA.lock().unwrap_or_else(|e| e.into_inner());
    kept.filter(|(_, ms)| crate::host::now_ms().saturating_sub(*ms) < 500).map(|(c, _)| c)
}

/// The near plane and the tangent of half the vertical field of view the
/// stand-in's view space takes (`seen`), whatever the camera's.
const NEAR: f32 = 0.1;
const TAN_Y: f32 = 0.45;

/// The rows from the world to the stand-in's view space (`seen`, of a
/// depth `aspect` wide for its height), then the three back: the camera's
/// own, scaled as `seen` scales them.
fn rows(c: &Camera, aspect: f64) -> [[f32; 4]; 6] {
    let k = f64::from(NEAR) / c.near;
    let sy = k * f64::from(TAN_Y) / c.tan_y;
    let sx = sy * aspect / c.aspect;
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let row = |v: [f64; 3], f: f64, w: f64| [(v[0] * f) as f32, (v[1] * f) as f32, (v[2] * f) as f32, w as f32];
    let mut m = [[0.0f32; 4]; 6];
    m[0] = row(c.right, sx, -sx * dot(c.at, c.right));
    m[1] = row(c.up, sy, -sy * dot(c.at, c.up));
    m[2] = row(c.back, -k, k * dot(c.at, c.back));
    for i in 0..3 {
        m[3 + i] = [(c.right[i] / sx) as f32, (c.up[i] / sy) as f32, (-c.back[i] / k) as f32, c.at[i] as f32];
    }
    m
}

/// The memory's next slot and how many have been written.
static RING: Mutex<(u64, u32, u32)> = Mutex::new((0, 0, 0));

/// The slot to write now, if one is due, and how many are written then.
fn due_slot() -> Option<(u32, u32)> {
    let now = crate::host::now_ms();
    let every = (memory() * 1000.0 / MEMORY_SLOTS as f32) as u64;
    let mut ring = RING.lock().unwrap_or_else(|e| e.into_inner());
    let (last, next, filled) = *ring;
    if last != 0 && now.saturating_sub(last) < every {
        return None;
    }
    *ring = (now.max(1), (next + 1) % MEMORY_SLOTS, (filled + 1).min(MEMORY_SLOTS));
    Some((next, ring.2))
}

/// Minimum ambient light floor in dark interiors when using estimate mode
/// (`LARP_AMBIENT_FLOOR=<level>`; unset or 0: none). Shaded by crevice AO
/// (`open`); none where the sky covers a twentieth of the screen or more
/// (outdoors, where at night it flattened everything to grey). Off by
/// default: "no sky on screen" is also outdoors looking down, so the floor
/// came and went with the camera's pitch, and a window's sky flipped it in
/// rooms. The estimate without `once` lights rooms by their lamps instead.
fn floor_level() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| {
        let set = var("LARP_AMBIENT_FLOOR", "0");
        set.trim().parse().ok().filter(|v: &f32| v.is_finite() && *v > 0.0).unwrap_or(0.0)
    })
}

/// Strength and radius of the creases' shade.
fn shade() -> [f32; 2] {
    static SET: OnceLock<[f32; 2]> = OnceLock::new();
    *SET.get_or_init(|| {
        let mut shade = [1.0, 0.6];
        let set = var("LARP_AMBIENT_SHADE", "0,0.5");
        for (to, v) in shade.iter_mut().zip(set.split(',')) {
            if let Ok(v) = v.trim().parse() {
                *to = v;
            }
        }
        shade
    })
}

/// What the stand-in does, switched in play ([`cycle_view`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum View {
    /// The estimate, held to the world ([`steady_ms`]).
    Steady = 0,
    /// The estimate as the screen gives it each frame.
    Before = 1,
    /// The room's typical light everywhere: no shading from the screen.
    Flat = 2,
    /// The title's own light (no stand-in but the light kept for later).
    Off = 3,
}

impl View {
    const ALL: [View; 4] = [View::Steady, View::Before, View::Flat, View::Off];

    fn name(self) -> &'static str {
        match self {
            View::Steady => "steady",
            View::Before => "before",
            View::Flat => "flat",
            View::Off => "off",
        }
    }

    fn about(self) -> &'static str {
        match self {
            View::Steady => "stand-in held to the world (new default)",
            View::Before => "stand-in as before (from the screen each frame)",
            View::Flat => "one flat light, no shading from the screen",
            View::Off => "stand-in off (the game's own: dark indoors)",
        }
    }
}

fn parse_view(set: &str) -> View {
    let set = set.trim();
    View::ALL.into_iter().find(|v| v.name().eq_ignore_ascii_case(set)).unwrap_or(View::Steady)
}

/// The view now: `LARP_AMBIENT_VIEW` until F4 switches it.
static VIEW: AtomicU8 = AtomicU8::new(u8::MAX);

fn view() -> View {
    let v = VIEW.load(AtomicOrdering::Relaxed);
    if let Some(&view) = View::ALL.get(usize::from(v)) {
        return view;
    }
    let view = parse_view(&var("LARP_AMBIENT_VIEW", "steady"));
    VIEW.store(view as u8, AtomicOrdering::Relaxed);
    view
}

/// F4 in play: the next [`View`], shown at the top for four seconds and
/// logged (with the time, to line it up with a recording).
pub(crate) fn cycle_view() {
    if !on() {
        tracing::info!("stand-in: F4 does nothing, ray tracing is on (the stand-in only runs with LARP_RT=off)");
        return;
    }
    let next = View::ALL[(view() as usize + 1) % View::ALL.len()];
    VIEW.store(next as u8, AtomicOrdering::Relaxed);
    tracing::info!(view = next.name(), "stand-in: F4 switched the lighting to {}", next.about());
    let text = format!("F4 lighting: {} - {}", next.name(), next.about());
    let columns = text.len() as u16 + 2;
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    crate::overlay::show_at_top(Panel {
        columns,
        rows: vec![Row { band: Band::Plain, spans: vec![Span { column: 1, text, tone: Tone::Text }] }],
    });
    static SHOWN: AtomicU64 = AtomicU64::new(0);
    let n = SHOWN.fetch_add(1, AtomicOrdering::Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(4));
        if SHOWN.load(AtomicOrdering::Relaxed) == n {
            crate::overlay::hide_top();
        }
    });
}

/// `LARP_AMBIENT_STEADY=<ms>`: the time a point's estimate takes to move to
/// a new one where it is in the world (unset: 400; 0: off, as `before`).
fn steady_ms() -> f32 {
    static SET: OnceLock<f32> = OnceLock::new();
    *SET.get_or_init(|| multiple("LARP_AMBIENT_STEADY", "400"))
}

/// The share of this frame's estimate a point takes, by the frame's time:
/// 1 where nothing is held ([`View::Before`], or no time set).
fn steady_share(view: View, frame_ms: f32) -> f32 {
    let ms = steady_ms();
    if view != View::Steady || ms <= 0.0 {
        return 1.0;
    }
    (1.0 - (-frame_ms.max(1.0) / ms).exp()).clamp(0.02, 1.0)
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=50, b0), DescriptorTable(SRV(t0)), DescriptorTable(UAV(u0)), UAV(u1), UAV(u2)"
// The clamps' own: no depth, no points.
#define RS_CLAMP "RootConstants(num32BitConstants=50, b0), DescriptorTable(UAV(u0)), UAV(u1)"
#define CX 64
#define CY 36
#define CELLS (CX * CY)
#define PX 160
#define PY 90
cbuffer Set : register(b0) {
    float level; float constant; float strength; float radius;
    float near; float tan_y; uint width; uint height;
    float follow; float most; float air; float floor_level;
    float jump; float fresh; float dt; float once;
    float alpha_layer; uint frame_index; uint memory_slot; float now;
    // The stand-in's view space (`seen`) from the world, and back: rows.
    float4 from_world[3];
    float4 to_world[3];
    uint filled; float keep_s; float camera_ok; float inside_level;
    // The share of this frame's estimate a point takes (1: none held), and
    // the view (`View`: 2 flat).
    float steady; uint view;
};
#define FLAT 2
Texture2D<float> depth : register(t0);
// Cells: the light they send out (then, at CELLS, the slow mean), from
// CELLS + 1 on where they are, from SHARES on the share of the title's own
// light at each of the 25 places of a cell the keep reads (x; y: written).
#define SHARES (2 * CELLS + 1)
// After the shares: the room's typical light (x: luma, slow like the mean;
// y: 1 once set), a geometric mean of the cells, which a bright window or
// lamp on screen does not run up as it does the plain mean.
#define TYPICAL (SHARES + 25 * CELLS)
// After it, the light seen in the last seconds where it was in the world
// (`remember`): SLOTS times MX x MY places, two each (where, and its weight,
// less than 0 for the sky's; what it sent out, and when).
#define MX 16
#define MY 9
#define SLOTS 8
#define MEMORY (TYPICAL + 1)
RWStructuredBuffer<float4> cells : register(u1);
// Three a point: red, green and blue, each a mean and a direction. Then,
// from HIST, the points as the last frame left them, four a point (the
// three, then where it was in the world, w: 1 if known), and at HEAD the
// rows into that frame's view and when it was (`store`).
RWStructuredBuffer<float4> points : register(u2);
#define HIST (PX * PY * 3)
#define HEAD (HIST + PX * PY * 4)
#define MAGIC 7340.5
static const float3 LUMA = float3(0.2126, 0.7152, 0.0722);

// How much a slot of the memory written at `when` still counts: 1 fresh,
// 0 once `keep_s` old (and for a time that is no time).
float fade_of(float when) {
    float age = now - when;
    return age >= 0.0 && age < keep_s ? 1.0 - age / keep_s : 0.0;
}

// The room's slow mean, in its colour, at its typical level ([`TYPICAL`]).
float3 typical() {
    float3 mean = cells[CELLS].rgb;
    float t = cells[TYPICAL].y > 0.0 ? cells[TYPICAL].x : dot(mean, LUMA);
    return mean * (t / max(dot(mean, LUMA), 1e-6));
}

// The estimate's share kept here: `inside_level` where no sky was seen in
// the last seconds, all of it once the sky covers a twentieth.
float inside_scale() {
    return lerp(inside_level, 1.0, saturate(cells[TYPICAL].z * 20.0));
}

// Interleaved gradient noise that moves with the frame: the upscaler
// gathers it over frames as it does the title's own, where a pattern fixed
// to the screen's pixels swims over what moves and shimmers.
float frame_noise(int2 p) {
    float2 q = float2(p) + 5.588238 * float(frame_index & 63);
    return frac(52.9829189 * frac(dot(q, float2(0.06711056, 0.00583715))));
}

// The point seen at a texel, in metres from the eye (x right, y up, z away).
float3 seen(int2 p, float2 size) {
    float d = depth.Load(int3(clamp(p, int2(0, 0), int2(size) - 1), 0));
    float z = min(near / max(d, 1e-7), 1000.0);
    float2 ndc = (float2(p) + 0.5) / size * 2.0 - 1.0;
    return float3(ndc.x * tan_y * size.x / size.y * z, -ndc.y * tan_y * z, z);
}

// The normal at a texel (`c`, what it sees), from the depths beside it,
// towards the eye. 1/z is linear along a plane on the screen, so
// c/l + c/r - 2 is 0 on any plane at any slant, and beside an edge the
// nearer neighbour still lies close. Where neither holds on an axis (a lone
// leaf, a blade of grass, a twig: what the wind moves every frame) the
// slope is no surface's, and the normal leans to the eye: the light found
// along it then holds from frame to frame instead of swirling in the trees.
float3 normal_at(int2 p, float3 c, float2 size) {
    float3 l = seen(p + int2(-1, 0), size), r = seen(p + int2(1, 0), size);
    float3 u = seen(p + int2(0, -1), size), d = seen(p + int2(0, 1), size);
    float3 dx = abs(l.z - c.z) < abs(r.z - c.z) ? c - l : r - c;
    float3 dy = abs(u.z - c.z) < abs(d.z - c.z) ? c - u : d - c;
    float3 n = normalize(cross(dy, dx) + float3(0, 0, -1e-9));
    if (dot(n, c) > 0.0) n = -n;
    float bx = min(abs(c.z / l.z + c.z / r.z - 2.0), min(abs(l.z - c.z), abs(r.z - c.z)) / c.z);
    float by = min(abs(c.z / u.z + c.z / d.z - 2.0), min(abs(u.z - c.z), abs(d.z - c.z)) / c.z);
    // In widths of a texel at that distance.
    float off = max(bx, by) * size.y / (2.0 * tan_y);
    return normalize(lerp(-normalize(c), n, saturate(2.0 - 0.5 * off)));
}

#ifdef KEEP
RWTexture2D<float3> radiance : register(u0);
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void keep(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    radiance.GetDimensions(w, h);
    float3 sum = 0;
    float2 step = float2(w, h) / float2(CX, CY) / 5.0;
    for (uint y = 0; y < 5; y++) for (uint x = 0; x < 5; x++) {
        // Every texel of the part, not one: a lamp or a window a texel wide
        // came and went from a cell as the view moved over the samples, and
        // the walls around flickered with it.
        float2 from = float2(at.xy) * 5.0 * step + float2(x, y) * step;
        uint2 lo = uint2(from);
        uint2 hi = max(min(uint2(ceil(from + step)), uint2(w, h)), lo + 1);
        float3 c = 0;
        for (uint ty = lo.y; ty < hi.y; ty++) for (uint tx = lo.x; tx < hi.x; tx++) {
            float3 t = max(radiance[uint2(tx, ty)], 0.0);
            t = any(isnan(t)) || any(isinf(t)) ? 0.0 : t;
            // Lamps and glints count, but not for everything.
            c += t / max(1.0, dot(t, LUMA) / 20.0);
        }
        c /= float((hi.x - lo.x) * (hi.y - lo.y));
        // Not the stand-in's own light, reflected (`once`).
        float4 share = cells[SHARES + (at.y * CX + at.x) * 25 + y * 5 + x];
        sum += once > 0.0 && share.y > 0.0 ? c * saturate(share.x) : c;
    }
    cells[at.y * CX + at.x] = float4(sum / 25.0, 1.0);
}
// The sums of `mean`, one group: the 8,000 reads of the cells and the memory
// by one thread, one after another, kept the card waiting a millisecond or
// more a frame on a small card; 256 threads share them.
#define MEAN_THREADS 256
groupshared float4 gs_mean[MEAN_THREADS];
groupshared uint gs_sky[SLOTS];
// `gs_mean`'s sum, at its first.
void sum_mean(uint tid) {
    GroupMemoryBarrierWithGroupSync();
    for (uint half_n = MEAN_THREADS / 2; half_n > 0; half_n >>= 1) {
        if (tid < half_n) gs_mean[tid] += gs_mean[tid + half_n];
        GroupMemoryBarrierWithGroupSync();
    }
}
[RootSignature(RS)]
[numthreads(MEAN_THREADS, 1, 1)]
void mean(uint tid : SV_GroupIndex) {
    // With the light seen in the last seconds where it was (`remember`),
    // each place for the cells it stands for and by how fresh it is, all of
    // them together about as much as the screen (as `gather` counts them):
    // the screen's mean alone rose and fell as the view turned from a window
    // to a wall, and every room's light with it.
    uint slots = min(filled, SLOTS);
    uint remembered = keep_s > 0.0 ? slots * MX * MY : 0;
    float3 part = 0;
    float weight = 0;
    for (uint i = tid; i < CELLS; i += MEAN_THREADS) {
        part += cells[i].rgb;
        weight += 1.0;
    }
    for (uint m = tid; m < remembered; m += MEAN_THREADS) {
        float4 l = cells[MEMORY + m * 2 + 1];
        float w = (CELLS / (MX * MY)) * fade_of(l.w) / (0.5 * SLOTS);
        bool sane = all(isfinite(l.rgb)) && dot(l.rgb, 1.0) >= 0.0 && dot(l.rgb, 1.0) < 1e30;
        if (w > 0.0 && sane) {
            part += w * l.rgb;
            weight += w;
        }
    }
    gs_mean[tid] = float4(part, weight);
    if (tid < SLOTS) gs_sky[tid] = 0;
    sum_mean(tid);
    float4 was = cells[CELLS];
    float whole = max(gs_mean[0].w, 1.0);
    float3 now = gs_mean[0].rgb / whole;
    float a = max(dot(now, LUMA), 1e-5), b = max(dot(was.rgb, LUMA), 1e-5);
    // Every thread has its `now` before the sums below take the place.
    GroupMemoryBarrierWithGroupSync();
    // The typical level: black cells held at a fiftieth of the mean, so a
    // dark screen or a black TV does not pull it to nothing.
    // With it, the share of the screen that is sky (cells at the far plane,
    // `place`): none indoors.
    float logs = 0, sky = 0;
    for (uint j = tid; j < CELLS; j += MEAN_THREADS) {
        logs += log(max(dot(cells[j].rgb, LUMA), 0.02 * a));
        sky += cells[CELLS + 1 + j].z >= 999.0 ? 1.0 : 0.0;
    }
    for (uint n = tid; n < remembered; n += MEAN_THREADS) {
        float4 l = cells[MEMORY + n * 2 + 1];
        float w = (CELLS / (MX * MY)) * fade_of(l.w) / (0.5 * SLOTS);
        bool sane = all(isfinite(l.rgb)) && dot(l.rgb, 1.0) >= 0.0 && dot(l.rgb, 1.0) < 1e30;
        if (w > 0.0 && sane) logs += w * log(max(dot(l.rgb, LUMA), 0.02 * a));
    }
    gs_mean[tid] = float4(logs, sky, 0.0, 0.0);
    // The memory's places of sky, by slot.
    for (uint e = tid; e < slots * MX * MY; e += MEAN_THREADS) {
        if (cells[MEMORY + e * 2].w < 0.0) InterlockedAdd(gs_sky[e / (MX * MY)], 1u);
    }
    sum_mean(tid);
    if (tid != 0) return;
    bool jumped = jump > 0.0 && max(a / b, b / a) > jump;
    float age = was.a > 0.0 && !jumped ? was.a + dt : 0.001;
    cells[CELLS] = float4(was.a > 0.0 ? lerp(was.rgb, now, jumped ? 1.0 : follow) : now, age);
    float t = min(exp(gs_mean[0].x / whole), a);
    sky = gs_mean[0].y / CELLS;
    // Sky seen in any direction in the last seconds (`remember`), not on
    // screen alone: looking down at a puddle outdoors is not indoors.
    for (uint k = 0; k < slots; k++) {
        float fade = fade_of(cells[MEMORY + k * MX * MY * 2 + 1].w);
        if (fade <= 0.0) continue;
        sky = max(sky, fade * float(gs_sky[k]) / (MX * MY));
    }
    float4 kept = cells[TYPICAL];
    bool set = kept.y > 0.0 && kept.x > 0.0;
    float f = jumped ? 1.0 : follow;
    cells[TYPICAL] = float4(set ? lerp(kept.x, t, f) : t, 1.0, set ? lerp(kept.z, sky, f) : sky, 0.0);
}
#endif

#ifdef PLACE
[RootSignature(RS)]
[numthreads(8, 4, 1)]
void place(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    // The mean of 5 x 5 points of the cell: one point jumped between near and
    // far as a pole or an edge crossed the cell's middle.
    float4 sum = 0;
    for (uint y = 0; y < 5; y++) for (uint x = 0; x < 5; x++) {
        float3 p = seen(int2((float2(at.xy) + (float2(x, y) + 0.5) / 5.0) * size / float2(CX, CY)), size);
        sum += float4(p, p.z * p.z);
    }
    cells[CELLS + 1 + at.y * CX + at.x] = sum / 25.0;
}
// The cells in the world, into the slot the frame names: 4 x 4 cells a
// place (each place the gather reads costs as much as a cell; light off
// screen is taken coarse), where they are, what they send out and when.
[RootSignature(RS)]
[numthreads(MX, MY, 1)]
void remember(uint3 at : SV_DispatchThreadID) {
    if (memory_slot >= SLOTS) return;
    float4 pos = 0;
    float3 light = 0;
    float sky = 0;
    for (uint k = 0; k < 16; k++) {
        uint i = (at.y * 4 + (k >> 2)) * CX + at.x * 4 + (k & 3);
        float4 c = cells[CELLS + 1 + i];
        pos += c;
        light += cells[i].rgb;
        sky += c.z >= 999.0 ? 1.0 : 0.0;
    }
    pos /= 16.0;
    light /= 16.0;
    float4 v = float4(pos.xyz, 1.0);
    float3 world = float3(dot(to_world[0], v), dot(to_world[1], v), dot(to_world[2], v));
    uint e = MEMORY + (memory_slot * MX * MY + at.y * MX + at.x) * 2;
    cells[e] = float4(world, sky >= 8.0 ? -pos.w : pos.w);
    cells[e + 1] = float4(light, now);
}
#endif

#ifdef GATHER
groupshared float4 gs_pos[64];
groupshared float3 gs_lum[64];
struct Sum {
    float whole;
    float3 toward, light, red, green, blue;
};
// What a cell at `c` (w: its weight) sending out `L` gives the point at `p`.
void add(inout Sum s, float4 c, float3 L, float3 p, float r2) {
    float3 d = c.xyz - p;
    float dd = dot(d, d);
    float w = c.w * rcp(dd + r2);
    float3 wdir = d * (w * rsqrt(dd + 0.25 * r2));
    s.whole += w;
    s.toward += wdir;
    s.light += w * L;
    s.red += L.r * wdir;
    s.green += L.g * wdir;
    s.blue += L.b * wdir;
}
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void gather(uint3 at : SV_DispatchThreadID, uint tid : SV_GroupIndex) {
    bool active = at.x < PX && at.y < PY;
    float2 size = float2(width, height);
    float3 p = active ? seen(int2((float2(at.xy) + 0.5) * size / float2(PX, PY)), size) : float3(0.0, 0.0, 1.0);
    float r2 = 0.25 + 0.0025 * p.z * p.z;
    Sum s = (Sum)0;
    for (uint base = 0; base < CELLS; base += 64) {
        gs_pos[tid] = cells[CELLS + 1 + base + tid];
        gs_lum[tid] = cells[base + tid].rgb;
        GroupMemoryBarrierWithGroupSync();
        if (active) {
            for (uint j = 0; j < 64; j++) add(s, gs_pos[j], gs_lum[j], p, r2);
        }
        GroupMemoryBarrierWithGroupSync();
    }
    // What was seen in the last seconds and is off screen now (`remember`),
    // where it was in the world as seen from here: turning from a window
    // keeps its light on the walls. Each slot counts by how fresh it is, all
    // of them together about as much as the screen: over a fixed half of the
    // slots, the mean of their fades. Over the sum of the fades instead, each
    // slot written (every keep_s / SLOTS, seen on screen then, so counting
    // nothing) raised the sum from 3.5 to 4.5 at once: the light off screen
    // fell by a fifth and crept back, a pulse on the walls about every 0.8 s.
    uint kept = min(filled, SLOTS);
    uint remembered = keep_s > 0.0 && camera_ok > 0.0 ? kept * MX * MY : 0;
    float fades = 0.5 * SLOTS;
    float aspect = size.x / size.y;
    for (uint from = 0; from < remembered; from += 64) {
        uint e = from + tid;
        float4 a = cells[MEMORY + e * 2];
        float4 m = cells[MEMORY + e * 2 + 1];
        float4 w4 = float4(a.xyz, 1.0);
        float3 v = float3(dot(from_world[0], w4), dot(from_world[1], w4), dot(from_world[2], w4));
        bool on_screen = v.z > 0.0 && abs(v.x) <= tan_y * aspect * v.z && abs(v.y) <= tan_y * v.z;
        // Comparisons that NaN and infinities fail.
        bool sane = abs(v.x) + abs(v.y) + abs(v.z) + abs(a.w) < 1e30 && dot(m.rgb, 1.0) >= 0.0 && dot(m.rgb, 1.0) < 1e30;
        // A place stands for CELLS / (MX * MY) cells.
        float wgt = e < remembered && !on_screen && sane ? abs(a.w) * (CELLS / (MX * MY)) * fade_of(m.w) / fades : 0.0;
        gs_pos[tid] = float4(sane ? v : 0.0, wgt);
        gs_lum[tid] = sane ? m.rgb : 0.0;
        GroupMemoryBarrierWithGroupSync();
        if (active) {
            // Most places are on screen or faded: nothing to add. The same
            // `j` for the whole group, so the skip does not diverge.
            for (uint j = 0; j < 64; j++) {
                if (gs_pos[j].w > 0.0) add(s, gs_pos[j], gs_lum[j], p, r2);
            }
        }
        GroupMemoryBarrierWithGroupSync();
    }
    if (!active) return;
    float whole = s.whole;
    float3 toward = s.toward, light = s.light, red = s.red, green = s.green, blue = s.blue;
    float inv_whole = rcp(max(whole, 1e-6));
    light *= inv_whole;
    toward *= inv_whole;
    float4 now_r = float4(red * inv_whole - light.r * toward, light.r);
    float4 now_g = float4(green * inv_whole - light.g * toward, light.g);
    float4 now_b = float4(blue * inv_whole - light.b * toward, light.b);
    // Held to the world: what the points around this place in the world had
    // last frame (where the last frame's view put it), as far as they were
    // at the same place; the estimate moves to this frame's by `steady`. The
    // screen's cells slide over the world as the view turns, and the same
    // wall took another estimate each frame: the shading crawled with the
    // camera.
    float4 head = points[HEAD + 3];
    if (steady < 1.0 && camera_ok > 0.0 && head.w == MAGIC && head.x > 0.0 && abs(now - head.y) < 0.5) {
        float4 v4 = float4(p, 1.0);
        float3 world = float3(dot(to_world[0], v4), dot(to_world[1], v4), dot(to_world[2], v4));
        float4 w4 = float4(world, 1.0);
        float3 q = float3(dot(points[HEAD], w4), dot(points[HEAD + 1], w4), dot(points[HEAD + 2], w4));
        if (q.z > 1e-4) {
            float2 ndc = float2(q.x / (tan_y * aspect * q.z), -q.y / (tan_y * q.z));
            float2 g = (ndc * 0.5 + 0.5) * float2(PX, PY) - 0.5;
            int2 g0 = int2(floor(g));
            float2 f = g - float2(g0);
            float4 hr = 0, hg = 0, hb = 0;
            float hw = 0;
            // Metres; a point at the same place within a few percent of its
            // distance (the depth's own jitter) is the same place.
            float near_enough = 0.15 + 0.05 * p.z;
            for (int k = 0; k < 4; k++) {
                int2 c = g0 + int2(k & 1, k >> 1);
                if (c.x < 0 || c.y < 0 || c.x >= PX || c.y >= PY) continue;
                uint h0 = HIST + (uint(c.y) * PX + uint(c.x)) * 4;
                float4 was_at = points[h0 + 3];
                if (was_at.w <= 0.0 || !(distance(was_at.xyz, world) <= near_enough)) continue;
                float b = (k & 1 ? f.x : 1.0 - f.x) * (k >> 1 ? f.y : 1.0 - f.y);
                hr += b * points[h0];
                hg += b * points[h0 + 1];
                hb += b * points[h0 + 2];
                hw += b;
            }
            if (hw > 0.25) {
                float4 was_r = hr / hw, was_g = hg / hw, was_b = hb / hw;
                bool sane = all(isfinite(was_r)) && all(isfinite(was_g)) && all(isfinite(was_b));
                if (sane) {
                    now_r = lerp(was_r, now_r, steady);
                    now_g = lerp(was_g, now_g, steady);
                    now_b = lerp(was_b, now_b, steady);
                }
            }
        }
    }
    uint at0 = (at.y * PX + at.x) * 3;
    points[at0] = now_r;
    points[at0 + 1] = now_g;
    points[at0 + 2] = now_b;
}
// The points as this frame left them, for the next frame's `gather`: where
// each is in the world, and the rows into this view (the gather read the
// last frame's before; a pass of its own, so no group reads what another
// writes).
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void store(uint3 at : SV_DispatchThreadID) {
    if (at.x >= PX || at.y >= PY) return;
    float2 size = float2(width, height);
    float3 p = seen(int2((float2(at.xy) + 0.5) * size / float2(PX, PY)), size);
    float4 v4 = float4(p, 1.0);
    float3 world = float3(dot(to_world[0], v4), dot(to_world[1], v4), dot(to_world[2], v4));
    uint i = at.y * PX + at.x;
    uint h0 = HIST + i * 4;
    points[h0] = points[i * 3];
    points[h0 + 1] = points[i * 3 + 1];
    points[h0 + 2] = points[i * 3 + 2];
    points[h0 + 3] = float4(world, camera_ok > 0.0 && all(isfinite(world)) ? 1.0 : 0.0);
    if (i == 0) {
        points[HEAD] = from_world[0];
        points[HEAD + 1] = from_world[1];
        points[HEAD + 2] = from_world[2];
        points[HEAD + 3] = float4(camera_ok, now, 0.0, MAGIC);
    }
}
#endif

#ifdef AIR
RWTexture3D<float3> scattered : register(u0);
// No more than a multiple of the light around: of the room as the last
// seconds showed it, and of the surface seen in this direction (towards a
// window the air outside may be as bright as the sky is).
[RootSignature(RS)]
[numthreads(8, 8, 2)]
void clear_air(uint3 at : SV_DispatchThreadID) {
    uint w, h, d;
    scattered.GetDimensions(w, h, d);
    if (at.x >= w || at.y >= h || at.z >= d) return;
    uint2 q = min(uint2((float2(at.xy) + 0.5) / float2(w, h) * float2(PX, PY)), uint2(PX - 1, PY - 1));
    uint at0 = (q.y * PX + q.x) * 3;
    float3 seen_there = float3(points[at0].w, points[at0 + 1].w, points[at0 + 2].w);
    float far = view == FLAT ? 0.0 : float(at.z) / float(d);
    float cap = constant > 0.0
        ? air * constant
        : air * lerp(dot(typical(), LUMA), dot(seen_there, LUMA), far);
    float3 c = scattered[at];
    if (any(isnan(c)) || any(isinf(c))) { scattered[at] = 0; return; }
    float has = dot(c, LUMA);
    if (has > cap) scattered[at] = c * (cap / has);
}
#endif

#ifdef REFLECT
RWTexture2D<float3> reflected : register(u0);
// Each texel of the reflections' image (half the picture's size): the light
// the points around send along the reflected direction, as `raise` takes it
// along the normal; `level` is the share, `constant` the share of the
// title's sky kept, made no brighter than that.
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void reflect_light(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    reflected.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    float2 size = float2(width, height);
    int2 p = int2((float2(at.xy) + 0.5) * size / float2(w, h));
    float3 c = seen(p, size);
    // Nothing is reflected by the sky.
    if (c.z >= 999.0) return;
    float3 n = normal_at(p, c, size);
    float3 v = normalize(c);
    float3 ray = v - 2.0 * dot(v, n) * n;
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float wgt = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += wgt * points[at0];
        sg += wgt * points[at0 + 1];
        sb += wgt * points[at0 + 2];
        sum += wgt;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    // Radiance from the first moments, the direction's share held low: the
    // rays of rough surfaces spread, and this one direction (towards a
    // window, from a floor) found up to three times the light around in
    // every pixel the screen-space march missed, beside the darker pixels it
    // resolved: white speckle on floors, walls and skin. Glass (the alpha
    // layer) has no normal here (the depth is of what is behind it): the
    // light around alone.
    float gain = alpha_layer > 0.0 ? 0.0 : 1.0;
    float3 found = all + gain * float3(dot(sr.xyz, ray), dot(sg.xyz, ray), dot(sb.xyz, ray)) / sum;
    found = clamp(found, 0.5 * all, 1.5 * all);
    // No brighter than twice the room's typical light: what a resolved ray
    // nearby sees, so that misses and hits agree. The plain mean was run up
    // by the windows on screen, and floors, glass and screens took a pale
    // blue sheen of the sky outside in every direction.
    float3 room = typical();
    found *= min(1.0, 2.0 * dot(room, LUMA) / max(dot(found, LUMA), 1e-6));
    found = view == FLAT ? room : found;
    found = lerp(found, room, 0.2) * level * inside_scale();
    found = any(isnan(found)) || any(isinf(found)) ? 0.0 : max(found, 0.0);
    float3 was = reflected[at.xy];
    was = any(isnan(was)) || any(isinf(was)) ? 0.0 : max(was, 0.0);
    float has = dot(was, LUMA);
    was *= min(1.0, dot(found, LUMA) / max(has, 1e-6));
    reflected[at.xy] = lerp(found, was, constant);
}
#endif

#ifdef LAMPS
#define RS_LAMPS "RootConstants(num32BitConstants=50, b0), UAV(u0), UAV(u1), SRV(t1)"
struct Lamp { uint word[14]; };
RWStructuredBuffer<Lamp> lamps : register(u0);
StructuredBuffer<float4> lux : register(t1);
// The room's typical light from every side, for `width` lamps: only the
// first harmonic, the light times the square root of 4 pi. The cells hold
// light by the first of `lux`'s scales, the lamps by the third. `level` is
// the share where the sky is seen, `constant` the share indoors
// (`lamps_share`): a lit screen that follows the light around it sends more
// out, which the next frame's cells take as more light around.
[RootSignature(RS_LAMPS)]
[numthreads(64, 1, 1)]
void light_lamps(uint id : SV_DispatchThreadID) {
    if (id >= width) return;
    float share = lerp(constant, level, saturate(cells[TYPICAL].z * 20.0));
#ifdef LAMPS_FLIP
    // `LARP_AMBIENT_LAMPS_SCALE=flip`: the scales the other way round.
    float to_lamps = lux[0].y * lux[0].z;
#else
    float to_lamps = lux[0].x * lux[0].w;
#endif
    float3 around = typical() * inside_scale() * share * to_lamps * 3.5449077;
    uint3 half_floats = f32tof16(all(isfinite(around)) ? clamp(around, 0.0, 65504.0) : 0.0);
    Lamp lamp = (Lamp)0;
    lamp.word[0] = half_floats.x | half_floats.y << 16;
    lamp.word[1] = half_floats.z;
    lamps[id] = lamp;
}
#endif

#ifdef CLAMP
RWTexture2D<float4> image : register(u0);
float3 finite_or_zero(float3 c) { return any(isnan(c)) || any(isinf(c)) ? 0.0 : max(c, 0.0); }
// The irradiance cache's texels: no brighter than `level` times the room's
// typical light (at least the floor's); what is cut takes the room's colour
// by the share cut, so the sky's blue does not stay on glass indoors.
[RootSignature(RS_CLAMP)]
[numthreads(8, 8, 1)]
void clamp_cache(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    image.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    float4 c = image[at.xy];
    float3 was = finite_or_zero(c.rgb);
    float3 room = typical();
    float r = dot(room, LUMA);
    float cap = level * max(r, floor_level);
    float has = dot(was, LUMA);
    if (has <= cap && all(was == c.rgb)) return;
    float keep = has > cap ? cap / has : 1.0;
    float3 hue = room * (cap / max(r, 1e-6));
    image[at.xy] = float4(lerp(hue, was * keep, keep), c.a);
}
// A reflection texel no brighter than `level` times the mean of its eight
// neighbours, nor held under the room's typical light.
// ponytail: reads neighbours in place while other groups write; a clamp
// only lowers, so a neighbour read late is lower and the cut a little more.
// A copy to read from if that ever shows.
[RootSignature(RS_CLAMP)]
[numthreads(8, 8, 1)]
void clamp_glint(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    image.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    float4 c = image[at.xy];
    float3 was = finite_or_zero(c.rgb);
    float around = 0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        if (x == 0 && y == 0) continue;
        int2 q = clamp(int2(at.xy) + int2(x, y), int2(0, 0), int2(w, h) - 1);
        around += dot(finite_or_zero(image[q].rgb), LUMA);
    }
    float cap = max(level * around / 8.0, dot(typical(), LUMA));
    float has = dot(was, LUMA);
    if (has <= cap && all(was == c.rgb)) return;
    image[at.xy] = float4(was * (has > cap ? cap / has : 1.0), c.a);
}
// Water's reflections, the sky's light the miss program gave them: no
// brighter than `level` times the room's typical light where no sky is on
// screen, in their own colour; as the title has them once the sky covers a
// twentieth of the screen.
[RootSignature(RS_CLAMP)]
[numthreads(8, 8, 1)]
void clamp_water(uint3 at : SV_DispatchThreadID) {
    uint w, h;
    image.GetDimensions(w, h);
    if (at.x >= w || at.y >= h) return;
    float4 c = image[at.xy];
    float3 was = finite_or_zero(c.rgb);
    float cap = level * max(dot(typical(), LUMA), floor_level);
    float has = dot(was, LUMA);
    float open = saturate(cells[TYPICAL].z * 20.0);
    float keep = has > cap ? lerp(cap / has, 1.0, open) : 1.0;
    if (keep >= 1.0 && all(was == c.rgb)) return;
    image[at.xy] = float4(was * keep, c.a);
}
#endif

#if defined(RAISE) || defined(RAYS)
// R9G9B9E5 in a uint, as the title packs its probes' light.
float3 unpack(uint v) {
    return float3(v & 511, (v >> 9) & 511, (v >> 18) & 511) * exp2(float(v >> 27) - 24.0);
}
uint pack(float3 c) {
    c = clamp(c, 0.0, 65408.0);
    float top = max(c.r, max(c.g, c.b));
    int e = clamp(int(floor(log2(max(top, 1e-9)))) + 16, 0, 31);
    float scale = exp2(float(24 - e));
    if (top * scale >= 511.5) { e = min(e + 1, 31); scale = exp2(float(24 - e)); }
    uint3 m = min(uint3(c * scale + 0.5), 511u);
    return m.r | (m.g << 9) | (m.b << 18) | (uint(e) << 27);
}
#endif

#ifdef RAYS
#define RS_RAYS "RootConstants(num32BitConstants=50, b0), UAV(u0), UAV(u1)"
RWByteAddressBuffer rays : register(u0);
// The screen probes' rays' light (`width` of them): no brighter than
// `level` times the room's typical light, in their own colour. Always: let
// go where sky is on screen (as water is), a bar went white the moment its
// door or a window came into view.
[RootSignature(RS_RAYS)]
[numthreads(64, 1, 1)]
void clamp_rays(uint id : SV_DispatchThreadID) {
    if (id >= width) return;
    float3 was = unpack(rays.Load(id * 4));
    float cap = level * max(dot(typical(), LUMA), floor_level);
    float has = dot(was, LUMA);
    if (has <= cap) return;
    rays.Store(id * 4, pack(was * (cap / has)));
}
#endif

#ifdef RAISE
RWTexture2D<uint> light : register(u0);
[RootSignature(RS)]
[numthreads(8, 8, 1)]
void raise(uint3 at : SV_DispatchThreadID) {
    float2 size = float2(width, height);
    if (at.x >= width || at.y >= height) return;
    int2 p = int2(at.xy);
    float3 c = seen(p, size);
    float3 n = normal_at(p, c, size);
    // How open it is (as in beloooo's cd9f78ce).
    float open = 1.0;
    float px = min(radius * size.y / (2.0 * tan_y * c.z), 128.0);
#ifdef STILL
    float noise = 0.5;
#else
    float noise = frame_noise(p);
#endif
    if (strength > 0.0 && px >= 1.5 && c.z < 400.0) {
        float sum = 0.0;
        const int N = 12;
        float inv_r2 = rcp(radius * radius);
        for (int i = 0; i < N; i++) {
            float a = i * 2.399963 + noise * 6.2831853;
            float sa, ca;
            sincos(a, sa, ca);
            float2 o = float2(ca, sa) * (sqrt((i + 0.5) / N) * px);
            float3 v = seen(p + int2(round(o)), size) - c;
            float vv = dot(v, v);
            float over = dot(v, n) - 0.004 * c.z - 0.005;
            sum += max(over, 0.0) * rsqrt(vv + 1e-6) * saturate(1.0 - vv * inv_r2);
        }
        open = saturate(1.0 - strength * 2.0 * sum / N);
    }
    float3 found;
    if (constant > 0.0) {
        found = float3(1.0, 0.98, 0.94) * constant * open;
        light[p] = pack(found);
        return;
    }
    // One light for the whole picture, the room's typical one: nothing the
    // view shows moves it from place to place (and not the title's history,
    // which keeps the light of the frames before where its own memory says).
    if (view == FLAT) {
        found = typical() * level * open * inside_scale();
        found = any(isnan(found)) || any(isinf(found)) ? 0.0 : max(found, 0.0);
        light[p] = pack(found);
        return;
    }
    // Between the four points around, those at its own depth first; which
    // four is dithered a little.
    float2 g = (float2(p) + 0.5) / size * float2(PX, PY) - 0.5 + (noise - 0.5) * 0.5;
    int2 g0 = int2(floor(g));
    float2 f = g - float2(g0);
    float4 sr = 0, sg = 0, sb = 0;
    float sum = 0;
    for (int k = 0; k < 4; k++) {
        int2 q = clamp(g0 + int2(k & 1, k >> 1), int2(0, 0), int2(PX, PY) - 1);
        float z = seen(int2((float2(q) + 0.5) * size / float2(PX, PY)), size).z;
        float2 b = float2(k & 1 ? f.x : 1 - f.x, k >> 1 ? f.y : 1 - f.y);
        float w = (b.x * b.y + 1e-3) / (0.02 + abs(z - c.z) / c.z);
        uint at0 = (q.y * PX + q.x) * 3;
        sr += w * points[at0];
        sg += w * points[at0 + 1];
        sb += w * points[at0 + 2];
        sum += w;
    }
    float3 all = float3(sr.w, sg.w, sb.w) / sum;
    found = all + 1.2 * float3(dot(sr.xyz, n), dot(sg.xyz, n), dot(sb.xyz, n)) / sum;
    found = clamp(found, 0.2 * all, 2.5 * all);
    found = lerp(found, typical(), 0.2) * level * open * inside_scale();
    // The floor indoors only (no sky on screen): outdoors at night it was
    // ten times the moon's light, a flat grey over everything.
    float inside = 1.0 - saturate(cells[TYPICAL].z * 20.0);
    if (floor_level > 0.0 && inside > 0.0) {
        found = max(found, float3(1.0, 0.98, 0.94) * floor_level * open * inside);
    }
    float3 was = unpack(light[p]);
    // Magenta/violet garbage the probes' memory held (trustno1-coder's NVIDIA fork 826ba150, PR #29).
    if (was.g < 0.5 * min(was.r, was.b) && max(was.r, was.b) > 0.02) was = 0.0;
    if (was.b > 2.5 * was.g && was.b > was.r && was.b > 0.02) was = 0.0;
    // What the program left counts as far as it can be true: the sky's light
    // outdoors, not the blocks of other memory.
    float bound = fresh > 0.0 ? lerp(1.0, most, saturate(cells[CELLS].a / fresh)) : most;
    float top = max(dot(found, LUMA) * bound, 1e-6);
    float has = dot(was, LUMA);
    was *= min(1.0, top / max(has, 1e-6));
    float3 now = max(was, found);
    light[p] = pack(now);
    if (once > 0.0) {
        // At the places the next keep reads, the share of the light that is
        // the title's own.
        float2 gc = (float2(p) + 0.5) / size * float2(CX, CY);
        uint2 cell = min(uint2(gc), uint2(CX - 1, CY - 1));
        uint2 k = min(uint2((gc - float2(cell)) * 5.0), uint2(4, 4));
        uint2 q = uint2((float2(cell) + (float2(k) + 0.5) / 5.0) * size / float2(CX, CY));
        if (q.x == uint(p.x) && q.y == uint(p.y)) {
            float share = dot(was, LUMA) / max(dot(now, LUMA), 1e-6);
            cells[SHARES + (cell.y * CX + cell.x) * 25 + k.y * 5 + k.x] = float4(share, 1.0, 0.0, 0.0);
        }
    }
}
#endif
"#;

/// Bytes of the cells' buffer and of the points'.
const CELLS: u64 = 64 * 36;
const CELL_BYTES: u64 = (2 * CELLS + 1 + 25 * CELLS + 1 + MEMORY_SLOTS as u64 * 16 * 9 * 2) * 16;
/// The points (three float4 each), the last frame's (four each) and the
/// head of those (four float4): `SOURCE`'s `HIST` and `HEAD`.
const POINT_BYTES: u64 = 160 * 90 * 48 + 160 * 90 * 64 + 64;

struct Pass {
    root: ID3D12RootSignature,
    keep: ID3D12PipelineState,
    mean: ID3D12PipelineState,
    place: ID3D12PipelineState,
    gather: ID3D12PipelineState,
    raise: ID3D12PipelineState,
    air: ID3D12PipelineState,
    reflect: ID3D12PipelineState,
    remember: ID3D12PipelineState,
    store: ID3D12PipelineState,
    /// The clamps ([`Role::Cache`], [`Role::Glint`]) and their root
    /// signature; none if they did not build (the rest still runs).
    clamp: Option<Clamp>,
    /// [`Role::Lamps`]' pass, with its own root signature; none if it did
    /// not build.
    lamps: Option<(ID3D12RootSignature, ID3D12PipelineState)>,
    /// [`Role::ProbeMiss`]' pass; none if it did not build.
    rays: Option<(ID3D12RootSignature, ID3D12PipelineState)>,
    cells: ID3D12Resource,
    points: ID3D12Resource,
}
struct Clamp {
    root: ID3D12RootSignature,
    cache: ID3D12PipelineState,
    glint: ID3D12PipelineState,
    water: ID3D12PipelineState,
}

/// A compute pipeline of `SOURCE`'s `part`, with the root signature inside
/// it, made from the first code when `root` holds none.
fn build(
    device: &ID3D12Device,
    root: &mut Option<ID3D12RootSignature>,
    part: &str,
    entry: windows::core::PCSTR,
) -> windows::core::Result<ID3D12PipelineState> {
    let still = if noise() { "" } else { "#define STILL\n" };
    let flip = if part == "LAMPS" && lamps_flip() { "#define LAMPS_FLIP\n" } else { "" };
    let code = crate::host::compile(&format!("#define {part}\n{still}{flip}{SOURCE}"), entry, s!("cs_5_1"))?;
    // SAFETY: the root signature is inside the shader; plain creations.
    unsafe {
        if root.is_none() {
            *root = Some(device.CreateRootSignature(0, &code)?);
        }
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&*root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        device.CreateComputePipelineState(&desc)
    }
}

fn make_clamp(device: &ID3D12Device) -> windows::core::Result<Clamp> {
    let mut root = None;
    let cache = build(device, &mut root, "CLAMP", s!("clamp_cache"))?;
    let glint = build(device, &mut root, "CLAMP", s!("clamp_glint"))?;
    let water = build(device, &mut root, "CLAMP", s!("clamp_water"))?;
    Ok(Clamp { root: root.ok_or_else(windows::core::Error::empty)?, cache, glint, water })
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn make(device: &ID3D12Device, buffer: impl Fn(u64) -> Option<ID3D12Resource>) -> windows::core::Result<Pass> {
    let mut root: Option<ID3D12RootSignature> = None;
    let mut pipeline = |part: &str, entry| build(device, &mut root, part, entry);
    let keep = pipeline("KEEP", s!("keep"))?;
    let mean = pipeline("KEEP", s!("mean"))?;
    let place = pipeline("PLACE", s!("place"))?;
    let gather = pipeline("GATHER", s!("gather"))?;
    let raise = pipeline("RAISE", s!("raise"))?;
    let air = pipeline("AIR", s!("clear_air"))?;
    let reflect = pipeline("REFLECT", s!("reflect_light"))?;
    let remember = pipeline("PLACE", s!("remember"))?;
    let store = pipeline("GATHER", s!("store"))?;
    let clamp = make_clamp(device)
        .inspect_err(|e| tracing::warn!(error = %e, "stand-in: no clamps of the irradiance cache and the reflections' glints"))
        .ok();
    let mut lamps_root = None;
    let lamps = build(device, &mut lamps_root, "LAMPS", s!("light_lamps"))
        .inspect_err(|e| tracing::warn!(error = %e, "stand-in: no light around the lamps and lit screens"))
        .ok();
    let mut rays_root = None;
    let rays = build(device, &mut rays_root, "RAYS", s!("clamp_rays"))
        .inspect_err(|e| tracing::warn!(error = %e, "stand-in: the screen probes' missed rays keep the sky's light"))
        .ok()
        .zip(rays_root)
        .map(|(pso, root)| (root, pso));
    let made = |bytes| buffer(bytes).ok_or_else(windows::core::Error::empty);
    Ok(Pass {
        root: root.ok_or_else(windows::core::Error::empty)?,
        keep,
        mean,
        place,
        gather,
        raise,
        air,
        reflect,
        remember,
        store,
        clamp,
        lamps: lamps_root.zip(lamps),
        rays,
        cells: made(CELL_BYTES)?,
        points: made(POINT_BYTES)?,
    })
}

fn pass() -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| {
        let host = host()?;
        make(&host.device, |bytes| host.uav_buffer(crate::hostmem::Pool::RayTracing, bytes))
            .inspect_err(|e| tracing::warn!(error = %e, "no stand-in for the indirect light"))
            .ok()
    })
    .as_ref()
}

fn uav_barrier(list: &ID3D12GraphicsCommandList) {
    let barrier = D3D12_RESOURCE_BARRIER { Type: D3D12_RESOURCE_BARRIER_TYPE_UAV, ..Default::default() };
    // SAFETY: an open list; the barrier names no resource.
    unsafe { list.ResourceBarrier(&[barrier]) };
}

/// Whether the light of a frame has been kept: the estimate has something
/// to begin with.
static KEPT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the passes read and write, as views in the heap the list has set.
pub(crate) struct Views {
    /// The image the title's program just wrote.
    pub(crate) image: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The scene's depth, for [`Role::Resolve`] and [`Role::Miss`].
    pub(crate) depth: D3D12_GPU_DESCRIPTOR_HANDLE,
    /// The size of the image, and how many slices it has.
    pub(crate) size: [u32; 2],
    pub(crate) slices: u32,
    /// The size of the depth (the image's but for [`Role::Miss`]).
    pub(crate) depth_size: [u32; 2],
    /// For [`Role::Miss`]: the rays are of the alpha layer (glass).
    pub(crate) alpha: bool,
    /// For [`Role::Miss`]: the rays are of water ([`water`]).
    pub(crate) water: bool,
}

/// For the line every ten seconds: what the stand-in for reflections did.
struct Said {
    ran: AtomicU64,
    frames: AtomicU64,
    water: AtomicU64,
    not_ready: AtomicU64,
    last_frame: AtomicU64,
    layers: AtomicU64,
}

static SAID_MISS: Said = Said {
    ran: AtomicU64::new(0),
    frames: AtomicU64::new(0),
    water: AtomicU64::new(0),
    not_ready: AtomicU64::new(0),
    last_frame: AtomicU64::new(u64::MAX),
    layers: AtomicU64::new(0),
};

/// What came of a dispatch of the miss program, counted for the line.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum MissNote {
    Ran(u32),
    Water,
    NotReady,
}

/// Counts what came of a dispatch of the miss program; every ten seconds an
/// info line says it, so a run shows that the stand-in ran and where.
pub(crate) fn note_miss(note: MissNote) {
    use AtomicOrdering::Relaxed;
    if specular().is_none() {
        return;
    }
    let s = &SAID_MISS;
    match note {
        MissNote::Ran(layer) => {
            s.ran.fetch_add(1, Relaxed);
            s.layers.fetch_or(1 << layer.min(3), Relaxed);
            let frame = crate::frame::current();
            if s.last_frame.swap(frame, Relaxed) != frame {
                s.frames.fetch_add(1, Relaxed);
            }
        }
        MissNote::Water => {
            s.water.fetch_add(1, Relaxed);
        }
        MissNote::NotReady => {
            s.not_ready.fetch_add(1, Relaxed);
        }
    }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    let Some(since) = *last else {
        *last = Some(now);
        return;
    };
    if now.duration_since(since).as_secs_f32() < 10.0 {
        return;
    }
    *last = Some(now);
    let layers = s.layers.swap(0, Relaxed);
    let named: Vec<&str> = [(1, "opaque"), (2, "alpha"), (4, "water"), (8, "other")]
        .iter()
        .filter(|(bit, _)| layers & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    let Specular { share, sky } = specular().unwrap_or(Specular { share: 0.0, sky: 0.0 });
    tracing::info!(
        "a stand-in for reflections (LARP_AMBIENT_SPECULAR={share},{sky}) in the last {:.0} s: \
         {} frames, {} dispatches of CS_RayMiss followed (surfaces: {}), each by an estimate along \
         the reflected direction put in right after it (before CS_ResolveScreenSpace); {} of water or the alpha layer \
         and {} before a frame's light was kept left as the title had them",
        now.duration_since(since).as_secs_f32(),
        s.frames.swap(0, Relaxed),
        s.ran.swap(0, Relaxed),
        if named.is_empty() { "none".to_owned() } else { named.join(", ") },
        s.water.swap(0, Relaxed),
        s.not_ready.swap(0, Relaxed),
    );
}

/// The title address of the scales ([`LUX`]) the kept light is stored by.
static LUX_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn note_lux(range: Option<(u64, u64)>) {
    LUX_AT.store(range.filter(|r| r.1 >= 16).map_or(0, |r| r.0), AtomicOrdering::Relaxed);
}

/// The share of the room's typical light the lamps and lit screens take:
/// where the sky is seen (`LARP_AMBIENT_LAMPS=<share>`; unset: 1; `0`/`off`:
/// the pass is off, they read darkness as before) and indoors
/// (`LARP_AMBIENT_LAMPS_INSIDE=<share>`; unset: 0.5). Indoors their light
/// came back to them: a lit screen sends out more with more light around
/// it, and the next frame's cells take that as more light around. In a room
/// of screens and signs the two ran each other up, with the stand-in's own
/// light already in the cells.
fn lamps_share() -> (f32, f32) {
    static SET: OnceLock<(f32, f32)> = OnceLock::new();
    *SET.get_or_init(|| parse_lamps(&var("LARP_AMBIENT_LAMPS", "1"), &var("LARP_AMBIENT_LAMPS_INSIDE", "0.5")))
}

/// `LARP_AMBIENT_LAMPS_SCALE=flip`: a test of how the room's light is put in
/// the lamps' scale. The cells hold light by the frame's first scale and the
/// lamps by its third (both follow the exposure); the pass multiplies by the
/// first and divides by the third. If the title multiplies light by its
/// scales instead of dividing, that is the wrong way round, and lamps and
/// lit screens get the square of the ratio too much where the exposure is
/// high, as in a dark room. `flip` divides by the first and multiplies by
/// the third. Unset: as before.
fn lamps_flip() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = var("LARP_AMBIENT_LAMPS_SCALE", "").trim().eq_ignore_ascii_case("flip");
        if on {
            tracing::info!("stand-in: lamps take the room's light by the flipped scales (LARP_AMBIENT_LAMPS_SCALE=flip)");
        }
        on
    })
}

fn parse_lamps(outside: &str, inside: &str) -> (f32, f32) {
    let share = |set: &str, unset: f32| {
        let set = set.trim();
        if set.eq_ignore_ascii_case("off") {
            return 0.0;
        }
        set.parse().ok().filter(|v: &f32| v.is_finite() && *v >= 0.0).map_or(unset, |v| v.min(2.0))
    };
    let outside = share(outside, 1.0);
    let inside = if outside > 0.0 { share(inside, 0.5) } else { 0.0 };
    (outside, inside)
}

/// [`Role::Lamps`]: the room's typical light for every lamp of the `len`
/// bytes at title address `at`, which the title's program just wrote. As
/// [`after`]: it replaces the list's compute root signature and pipeline;
/// false if it recorded nothing.
pub(crate) fn lamps(list: &HostList, at: u64, len: u64) -> bool {
    let lux_at = LUX_AT.load(AtomicOrdering::Relaxed);
    let (outside, inside) = lamps_share();
    // F4's `off` is the title's own light, lamps included.
    if lux_at == 0 || !KEPT.load(AtomicOrdering::Relaxed) || view() == View::Off || outside + inside <= 0.0 {
        return false;
    }
    let Some(pass) = pass() else { return false };
    let Some((root, pso)) = &pass.lamps else { return false };
    let (Some(to), Some(lux)) = (crate::shadow::find(at, len), crate::shadow::find(lux_at, 16)) else {
        return false;
    };
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(lamps = len / LAMP_BYTES, "stand-in: lamps and lit screens take the light around from it"));
    list.keep(&pass.cells);
    list.hold_copy(&to);
    list.hold_copy(&lux);
    let count = (len / LAMP_BYTES) as u32;
    let mut words = [0u32; 50];
    words[0] = outside.to_bits();
    words[1] = inside.to_bits();
    words[6] = count;
    words[47] = inside_level().to_bits();
    let l = &list.list;
    // SAFETY: an open list; buffers it keeps, the lamps' bound for writing by
    // the title's dispatch just before and the scales for reading.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(root);
        l.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootUnorderedAccessView(1, to.gpu(at));
        l.SetComputeRootUnorderedAccessView(2, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootShaderResourceView(3, lux.gpu(lux_at));
        l.SetPipelineState(pso);
        l.Dispatch(count.div_ceil(64), 1, 1);
        uav_barrier(l);
    }
    true
}

/// After the screen probes' miss program, its rays' light (`len` bytes at
/// `at` in the title's memory, one R9G9B9E5 each) held to the room's
/// ([`Role::ProbeMiss`]); false if it recorded nothing.
pub(crate) fn probe_rays(list: &HostList, at: u64, len: u64) -> bool {
    let level = probe_miss();
    if level <= 0.0 || !KEPT.load(AtomicOrdering::Relaxed) || view() == View::Off {
        return false;
    }
    let Some(pass) = pass() else { return false };
    let Some((root, pso)) = &pass.rays else { return false };
    let Some(to) = crate::shadow::find(at, len) else {
        return false;
    };
    let count = (len / 4) as u32;
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| tracing::info!(rays = count, level, "stand-in: the screen probes' missed rays held to the room's light"));
    list.keep(&pass.cells);
    list.hold_copy(&to);
    let mut words = [0u32; 50];
    words[0] = level.to_bits();
    words[6] = count;
    words[11] = floor_level().to_bits();
    let l = &list.list;
    // SAFETY: an open list; buffers it keeps, the rays' bound for writing by
    // the title's dispatch just before.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(root);
        l.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootUnorderedAccessView(1, to.gpu(at));
        l.SetComputeRootUnorderedAccessView(2, pass.cells.GetGPUVirtualAddress());
        l.SetPipelineState(pso);
        l.Dispatch(count.div_ceil(64), 1, 1);
        uav_barrier(l);
    }
    true
}

/// After the title's program of that role, in `list` with the program's view
/// heap set. Replaces the list's compute root signature and pipeline; false
/// if it recorded nothing.
pub(crate) fn after(list: &HostList, role: Role, views: &Views) -> bool {
    use std::sync::atomic::Ordering;
    let Some(pass) = pass() else {
        return false;
    };
    let view = view();
    if view == View::Off && role != Role::Radiance {
        return false;
    }
    // The share of the estimate, and the constant (for reflections: the
    // share of the title's sky kept); the keep runs for either stand-in.
    let (level, constant) = match (role, set(), specular()) {
        (Role::Cache | Role::Glint, ..) if pass.clamp.is_none() => return false,
        (Role::Miss, ..) if views.water => match pass.clamp {
            Some(_) if water() > 0.0 => (water(), 0.0),
            _ => return false,
        },
        (Role::Cache, ..) if cache() > 0.0 => (cache(), 0.0),
        (Role::Glint, ..) if glint() > 0.0 => (glint(), 0.0),
        (Role::Cache | Role::Glint, ..) => return false,
        (Role::Miss, _, Some(s)) => (s.share, s.sky),
        (Role::Miss, _, None) => return false,
        (Role::Radiance, Set::Off, Some(_)) => (0.0, 0.0),
        (_, Set::Off, _) => return false,
        (_, Set::Estimate(level), _) => (level, 0.0f32),
        (_, Set::Constant(level), _) => (0.0, level),
    };
    let estimate = role == Role::Miss || constant == 0.0;
    if role != Role::Radiance && estimate && !KEPT.load(Ordering::Relaxed) {
        if role == Role::Miss {
            note_miss(MissNote::NotReady);
        }
        return false;
    }
    if role == Role::Air && air() == 0.0 {
        return false;
    }
    static SAID: AtomicU64 = AtomicU64::new(0);
    let bit = 1u64 << (role as u32 + if views.water { 16 } else { 0 });
    if SAID.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        tracing::warn!(
            ?role,
            water = views.water,
            size = ?views.size,
            depth_size = ?views.depth_size,
            level,
            constant,
            once = once(),
            floor = floor_level(),
            inside = inside_level(),
            noise = noise(),
            "a stand-in for the indirect light active"
        );
    }
    if role == Role::Miss && !views.water {
        MISS_SIZE.store(u64::from(views.size[0]) << 32 | u64::from(views.size[1]), Ordering::Relaxed);
    }
    list.keep(&pass.cells);
    list.keep(&pass.points);
    let [strength, radius] = shade();
    let floats = [level, constant, strength, radius, NEAR, TAN_Y];
    let mut words = [0u32; 50];
    for (to, v) in words.iter_mut().zip(floats) {
        *to = v.to_bits();
    }
    words[6] = views.depth_size[0];
    words[7] = views.depth_size[1];
    words[8] = follow(role).to_bits();
    words[9] = most().to_bits();
    words[10] = air().to_bits();
    words[11] = floor_level().to_bits();
    words[12] = settle().map_or(0.0, |s| s.jump).to_bits();
    words[13] = settle().map_or(0.0, |s| s.fresh).to_bits();
    words[14] = (frame_ms(role) / 1000.0).to_bits();
    words[15] = if once() { 1.0f32 } else { 0.0 }.to_bits();
    words[16] = if views.alpha { 1.0f32 } else { 0.0 }.to_bits();
    words[17] = crate::frame::current() as u32;
    // The memory (`remember`): no slot to write unless one is due; the time
    // from 100 s on, so that a place never written (zeros) is never fresh.
    words[18] = u32::MAX;
    words[19] = (crate::host::now_ms() as f32 / 1000.0 + 100.0).to_bits();
    let depth_aspect = f64::from(views.depth_size[0]) / f64::from(views.depth_size[1].max(1));
    let seen_by = camera().filter(|c| (c.aspect - depth_aspect).abs() < 0.05 * depth_aspect);
    if let Some(c) = &seen_by {
        for (i, row) in rows(c, depth_aspect).iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                words[20 + i * 4 + j] = v.to_bits();
            }
        }
    }
    words[44] = RING.lock().unwrap_or_else(|e| e.into_inner()).2;
    words[45] = memory().to_bits();
    words[46] = if seen_by.is_some() { 1.0f32 } else { 0.0 }.to_bits();
    words[47] = inside_level().to_bits();
    // The frame's time as `dt` has it (asking `frame_ms` again in the
    // keep's role would count a new frame).
    words[48] = steady_share(view, f32::from_bits(words[14]) * 1000.0).to_bits();
    words[49] = view as u32;
    let l = &list.list;
    let clamped = match role {
        Role::Cache => pass.clamp.as_ref().map(|c| (c, &c.cache)),
        Role::Glint => pass.clamp.as_ref().map(|c| (c, &c.glint)),
        Role::Miss if views.water => pass.clamp.as_ref().map(|c| (c, &c.water)),
        _ => None,
    };
    if let Some((clamp, pso)) = clamped {
        // SAFETY: as below; the clamps bind the image and the cells only.
        unsafe {
            uav_barrier(l);
            l.SetComputeRootSignature(&clamp.root);
            l.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
            l.SetComputeRootDescriptorTable(1, views.image);
            l.SetComputeRootUnorderedAccessView(2, pass.cells.GetGPUVirtualAddress());
            l.SetPipelineState(pso);
            l.Dispatch(views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
            uav_barrier(l);
        }
        return true;
    }
    // SAFETY: an open list with the heap of the views set; the title's
    // program has just used both views, so their textures are in the states
    // these views need; buffers the list keeps.
    unsafe {
        uav_barrier(l);
        l.SetComputeRootSignature(&pass.root);
        l.SetComputeRoot32BitConstants(0, words.len() as u32, words.as_ptr().cast(), 0);
        l.SetComputeRootDescriptorTable(1, views.depth);
        l.SetComputeRootDescriptorTable(2, views.image);
        l.SetComputeRootUnorderedAccessView(3, pass.cells.GetGPUVirtualAddress());
        l.SetComputeRootUnorderedAccessView(4, pass.points.GetGPUVirtualAddress());
        let run = |pso: &ID3D12PipelineState, x, y, z| {
            l.SetPipelineState(pso);
            l.Dispatch(x, y, z);
            uav_barrier(l);
        };
        let gather_points = || {
            // Once a frame for a depth size, whichever list asks first: the
            // reflections' misses (opaque, then alpha) and the diffuse
            // resolve later in the frame read the same points. A list that
            // runs before the one that gathered reads the frame before's,
            // as larp's stand-in does throughout (#3084: gathering again
            // cost 3 ms a frame on a GTX 1660 SUPER).
            static LAST_GATHER: Mutex<(u64, [u32; 2])> = Mutex::new((u64::MAX, [0, 0]));
            let frame = crate::frame::current();
            let mut last = LAST_GATHER.lock().unwrap_or_else(|e| e.into_inner());
            if *last == (frame, views.depth_size) {
                return;
            }
            *last = (frame, views.depth_size);
            drop(last);
            run(&pass.place, 8, 9, 1);
            if seen_by.is_some()
                && memory() > 0.0
                && let Some((slot, filled)) = due_slot()
            {
                l.SetComputeRoot32BitConstant(0, slot, 18);
                l.SetComputeRoot32BitConstant(0, filled, 44);
                run(&pass.remember, 1, 1, 1);
            }
            run(&pass.gather, 20, 12, 1);
            run(&pass.store, 20, 12, 1);
        };
        match role {
            Role::Radiance => {
                run(&pass.keep, 8, 9, 1);
                run(&pass.mean, 1, 1, 1);
                KEPT.store(true, Ordering::Relaxed);
            }
            Role::Air => run(&pass.air, views.size[0].div_ceil(8), views.size[1].div_ceil(8), views.slices.div_ceil(2)),
            Role::Resolve => {
                if constant == 0.0 {
                    gather_points();
                }
                run(&pass.raise, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
            }
            Role::Cache | Role::Glint | Role::Lamps | Role::ProbeMiss => unreachable!("recorded above"),
            Role::Miss => {
                // The points afresh, from this frame's depth: the diffuse
                // stand-in makes them later in the frame.
                gather_points();
                run(&pass.reflect, views.size[0].div_ceil(8), views.size[1].div_ceil(8), 1);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings() {
        assert_eq!(parse(""), Set::Off);
        assert_eq!(parse("off"), Set::Off);
        assert_eq!(parse("0"), Set::Off);
        assert_eq!(parse("0.8"), Set::Estimate(0.8));
        assert_eq!(parse("constant:0.3"), Set::Constant(0.3));
        assert_eq!(parse("constant:nan"), Set::Off);
    }

    #[test]
    fn specular_settings() {
        assert_eq!(parse_specular(""), None);
        assert_eq!(parse_specular("0"), None);
        assert_eq!(parse_specular("off"), None);
        assert_eq!(parse_specular("1"), Some(Specular { share: 1.0, sky: 0.0 }));
        assert_eq!(parse_specular("0.6, 0.25"), Some(Specular { share: 0.6, sky: 0.25 }));
        assert_eq!(parse_specular("0.6,7"), Some(Specular { share: 0.6, sky: 1.0 }));
        assert_eq!(parse_specular("0.6,x"), Some(Specular { share: 0.6, sky: 0.0 }));
    }

    #[test]
    fn lamps_shares() {
        assert_eq!(parse_lamps("1", "0.5"), (1.0, 0.5));
        assert_eq!(parse_lamps("off", "0.5"), (0.0, 0.0));
        assert_eq!(parse_lamps("0", "1"), (0.0, 0.0));
        assert_eq!(parse_lamps("1", "0"), (1.0, 0.0));
        assert_eq!(parse_lamps("x", "y"), (1.0, 0.5));
        assert_eq!(parse_lamps("9", "OFF"), (2.0, 0.0));
    }

    #[test]
    fn views_and_the_steady_share() {
        assert_eq!(parse_view("flat"), View::Flat);
        assert_eq!(parse_view(" OFF "), View::Off);
        assert_eq!(parse_view("before"), View::Before);
        assert_eq!(parse_view(""), View::Steady);
        assert_eq!(parse_view("nonsense"), View::Steady);
        // Every view's number is its place in the F4 cycle (the shader reads it).
        assert!(View::ALL.iter().enumerate().all(|(i, v)| *v as usize == i));
        assert_eq!(steady_share(View::Before, 50.0), 1.0);
        if steady_ms() > 0.0 {
            let share = steady_share(View::Steady, 50.0);
            assert!(share > 0.02 && share < 1.0, "{share}");
            assert!(steady_share(View::Steady, 100.0) > share);
        }
    }

    #[test]
    fn checkerboard_resolve_writes_its_light_further_on() {
        assert_eq!(light_at(b"..CS_ScreenProbes_TemporalResolve_CB_1f2e3d4c_Wrapped.."), LIGHT_CHECKERBOARD);
        assert_eq!(light_at(b"..CS_ScreenProbes_TemporalResolve_a911b49c_Wrapped.."), LIGHT);
    }

    #[test]
    fn roles_by_name() {
        assert_eq!(role(b"..CS_ScreenProbes_TemporalResolve_a911b49c_Wrapped.."), Some(Role::Resolve));
        assert_eq!(role(b"..CS_CacheScreenSpaceRadiance_eed2fc35.."), Some(Role::Radiance));
        assert_eq!(role(b"CS_AccumulateLocalLightInscatteringVolume_7e2f5eef"), Some(Role::Air));
        assert_eq!(role(b"CS_TemporalResolve"), None);
        assert_eq!(role(b"..CS_RayMiss_de6b91a6_Wrapped.."), Some(Role::Miss));
        assert_eq!(role(b"..CS_RayMiss_Volumetrics_3c5d8c00_Wrapped.."), None);
        assert_eq!(role(b"..CS_ScreenProbe_RayMiss_80a88544_Wrapped.."), Some(Role::ProbeMiss));
        assert_eq!(role(b"..CS_IrradianceCache_Shade_0a1b2c3d.."), Some(Role::Cache));
        assert_eq!(role(b"..CS_IrradianceCache_ShadeSecondary_0a1b2c3d.."), Some(Role::Cache));
        assert_eq!(role(b"..CS_LightMixer_SampleIrradianceCache_0a1b2c3d.."), Some(Role::Lamps));
        assert_eq!(role(b"..CS_IrradianceCache_ShadowTrace_0a1b2c3d.."), None);
        assert_eq!(role(b"..CS_ResolveScreenSpace_0a1b2c3d.."), Some(Role::Glint));
    }

    /// The memory's rows take a place in the world to where `seen` puts it on
    /// the screen, and back.
    #[test]
    fn the_memory_rows_go_there_and_back() {
        // Looking along +x, right along +y, up along +z.
        let c = Camera { right: [0.0, 1.0, 0.0], up: [0.0, 0.0, 1.0], back: [-1.0, 0.0, 0.0], at: [100.0, -50.0, 20.0], tan_y: 0.5, near: 0.05, aspect: 16.0 / 9.0 };
        let depth_aspect = 960.0 / 544.0;
        let m = rows(&c, depth_aspect);
        let apply = |r: &[[f32; 4]], v: [f32; 3]| [0, 1, 2].map(|i| r[i][0] * v[0] + r[i][1] * v[1] + r[i][2] * v[2] + r[i][3]);
        for w in [[110.0, -48.0, 21.0], [90.0, -60.0, 15.0], [100.0, -50.0, 20.1]] {
            let back = apply(&m[3..], apply(&m[..3], w));
            assert!((0..3).all(|i| (back[i] - w[i]).abs() < 1e-3), "{w:?} -> {back:?}");
        }
        // 10 m ahead and 1 m to the right: on the screen where the camera
        // puts it, at the distance `seen` gives (it takes NEAR, not 0.05).
        let v = apply(&m[..3], [110.0, -49.0, 20.0]);
        let z = 10.0 * NEAR / 0.05;
        assert!((v[2] - z).abs() < 1e-3, "{v:?}");
        let ndc_x = v[0] / (TAN_Y * depth_aspect as f32 * v[2]);
        assert!((ndc_x - 1.0 / (0.5 * 16.0 / 9.0 * 10.0)).abs() < 1e-5, "{ndc_x}");
        assert!(v[1].abs() < 1e-4);
    }

    /// The passes compile with the system's compiler and the host takes them.
    #[test]
    fn the_passes_build() {
        let Some(host) = host() else {
            return;
        };
        let pass =
            make(&host.device, |bytes| host.uav_buffer(crate::hostmem::Pool::RayTracing, bytes)).expect("the passes");
        assert!(pass.lamps.is_some());
    }
}
