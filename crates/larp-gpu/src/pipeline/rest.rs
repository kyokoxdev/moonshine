//! A host pipeline's PSO, let go and made again while nothing draws with it.
//!
//! NVIDIA's driver puts a PSO's code on the card at its first use and keeps it there as
//! long as the PSO lives: a session that explores ends with over 600 MB of code, most of it
//! for places left behind. It never gives that memory back to the system, but code of a
//! released PSO makes room for the next one's. Identical PSOs share one copy, so a twin made
//! before the release would hold the code; made after it, unused, it holds none.
//! (Measured on an RTX 2050 with 60 and 200 compute PSOs.)
//!
//! So a PSO idle for [`IDLE_FRAMES`] is released, then made again from its blob at once, by
//! one background round at a time (`make::rest_idle`). A draw that wants it in those few
//! milliseconds waits for them.

use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Mutex;
use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering::SeqCst};

use windows::Win32::Graphics::Direct3D12::ID3D12PipelineState;
use windows::core::Interface;

/// Frames without a bind before a PSO is let go: 100 seconds at 30 a second. Frames, not
/// time, so a stall or a suspended PC makes nothing idle.
pub(super) const IDLE_FRAMES: u64 = 3000;

pub(crate) struct Pso<T: Interface = ID3D12PipelineState> {
    /// Owns one reference; null while it is made again.
    raw: AtomicPtr<c_void>,
    /// The frame of the last bind (0: none since it was made).
    used: AtomicU64,
    /// Held while `raw` may be null.
    making: Mutex<()>,
    of: std::marker::PhantomData<fn() -> T>,
}

impl<T: Interface> Pso<T> {
    pub(super) fn new(pso: T) -> Self {
        Self {
            raw: AtomicPtr::new(pso.into_raw()),
            used: AtomicU64::new(0),
            making: Mutex::new(()),
            of: std::marker::PhantomData,
        }
    }

    /// The PSO, out of a slot nothing else has seen.
    pub(super) fn take(mut self) -> Option<T> {
        let raw = std::mem::replace(self.raw.get_mut(), std::ptr::null_mut());
        // SAFETY: the slot's reference, handed on.
        (!raw.is_null()).then(|| unsafe { T::from_raw(raw) })
    }

    /// Its address, 0 while it is made again. To compare, not to use.
    pub(crate) fn raw(&self) -> usize {
        self.raw.load(SeqCst) as usize
    }

    /// The PSO to bind in frame `now`, alive until the caller's list holds it. `None` if it
    /// could not be made again.
    ///
    /// The stamp goes before the read here, and the null before the stamp's check in
    /// [`Self::rest`]: either this sees null, or that sees the stamp and puts the PSO back.
    pub(crate) fn bind(&self, now: u64) -> Option<ManuallyDrop<T>> {
        self.used.store(now.max(1), SeqCst);
        let mut raw = self.raw.load(SeqCst);
        if raw.is_null() {
            let _made = self.making.lock().unwrap_or_else(|e| e.into_inner());
            raw = self.raw.load(SeqCst);
        }
        // SAFETY: the slot's reference, borrowed (never released here).
        (!raw.is_null()).then(|| ManuallyDrop::new(unsafe { T::from_raw(raw) }))
    }

    /// The PSO of a pipeline still private to its maker, which nothing can let go.
    pub(super) fn peek(&self) -> Option<ManuallyDrop<T>> {
        let raw = self.raw.load(SeqCst);
        // SAFETY: as in `bind`.
        (!raw.is_null()).then(|| ManuallyDrop::new(unsafe { T::from_raw(raw) }))
    }

    /// The last bind's frame if it is idle in frame `now`; 0 for one that could not be made
    /// again, to try once more.
    pub(super) fn idle(&self, now: u64) -> Option<u64> {
        let used = self.used.load(SeqCst);
        if self.raw() == 0 {
            return Some(0);
        }
        (used != 0 && now.saturating_sub(used) >= IDLE_FRAMES).then_some(used)
    }

    /// Lets the PSO go if it is idle, and puts in its place what `again` makes.
    pub(super) fn rest(&self, now: u64, again: impl FnOnce() -> Option<T>) -> bool {
        let _making = self.making.lock().unwrap_or_else(|e| e.into_inner());
        if self.idle(now).is_none() {
            return false;
        }
        let used = self.used.load(SeqCst);
        let old = self.raw.swap(std::ptr::null_mut(), SeqCst);
        if !old.is_null() {
            if self.used.load(SeqCst) != used {
                self.raw.store(old, SeqCst);
                return false;
            }
            // SAFETY: the slot's reference. No bind has read it since it was idle, and a
            // list that still names it has its own.
            drop(unsafe { T::from_raw(old) });
        }
        let Some(new) = again() else { return false };
        // A bind waiting for the lock has stamped it already: that stamp stays.
        let _ = self.used.compare_exchange(used, 0, SeqCst, SeqCst);
        self.raw.store(new.into_raw(), SeqCst);
        true
    }
}

impl<T: Interface> Drop for Pso<T> {
    fn drop(&mut self) {
        let raw = *self.raw.get_mut();
        if !raw.is_null() {
            // SAFETY: the slot's reference, released once.
            drop(unsafe { T::from_raw(raw) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;
    use windows::core::IUnknown;

    /// A COM object that only counts its references.
    #[repr(C)]
    struct Counted(*const Methods, AtomicU32);
    #[repr(C)]
    struct Methods(usize, unsafe extern "system" fn(*const Counted) -> u32, unsafe extern "system" fn(*const Counted) -> u32);
    // SAFETY (both): called by `IUnknown` on the object it was made from.
    unsafe extern "system" fn add(this: *const Counted) -> u32 {
        unsafe { (*this).1.fetch_add(1, SeqCst) + 1 }
    }
    unsafe extern "system" fn release(this: *const Counted) -> u32 {
        unsafe { (*this).1.fetch_sub(1, SeqCst) - 1 }
    }
    static METHODS: Methods = Methods(0, add, release);

    /// One with a reference, and its count.
    fn object() -> (IUnknown, &'static AtomicU32) {
        let o: &'static Counted = Box::leak(Box::new(Counted(&METHODS, AtomicU32::new(1))));
        // SAFETY: laid out as a COM object with the three methods of `IUnknown`.
        (unsafe { IUnknown::from_raw(std::ptr::from_ref(o).cast_mut().cast()) }, &o.1)
    }

    #[test]
    fn only_an_idle_pso_is_released_and_before_the_next_is_made() {
        let ((first, first_refs), (second, second_refs)) = (object(), object());
        let slot = Pso::new(first);
        let never = || -> Option<IUnknown> { panic!("not idle") };
        assert!(!slot.rest(u64::MAX, never), "never bound: no code on the card");
        assert!(slot.bind(10).is_some());
        assert!(!slot.rest(9 + IDLE_FRAMES, never));
        assert_eq!(first_refs.load(SeqCst), 1);

        // Making it again fails: a bind gets nothing, and the next round tries again.
        assert!(!slot.rest(10 + IDLE_FRAMES, || {
            assert_eq!(first_refs.load(SeqCst), 0, "released before its twin is made");
            None
        }));
        assert_eq!((slot.raw(), slot.idle(0)), (0, Some(0)));
        assert!(slot.bind(20).is_none());
        assert!(slot.rest(21, || Some(second)));
        assert_eq!(slot.idle(u64::MAX), None, "unused again");
        assert!(slot.bind(30).is_some());
        drop(slot);
        assert_eq!(second_refs.load(SeqCst), 0);
    }

    #[test]
    fn a_bind_while_it_is_made_again_waits_and_keeps_its_stamp() {
        let slot = Pso::new(object().0);
        slot.bind(1);
        std::thread::scope(|s| {
            let now = 1 + IDLE_FRAMES;
            let slot = &slot;
            assert!(slot.rest(now, || {
                s.spawn(move || assert!(slot.bind(now).is_some()));
                while slot.used.load(SeqCst) != now {
                    std::thread::yield_now();
                }
                Some(object().0)
            }));
        });
        assert_eq!(slot.idle(1 + 2 * IDLE_FRAMES), Some(1 + IDLE_FRAMES));
    }
}
