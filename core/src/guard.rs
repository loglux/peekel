//! What the readers of files that may be made to hurt do the same way: one error for "this cannot be read", a limit on the size
//! that is read, little-endian numbers read without a panic, and a thread of its own with a large stack on which a panic is an
//! error and not the end of the caller.

use std::path::Path;

use crate::decode::DecodeError;

/// How many threads to share `work` pieces of work out among (rows of a picture, items of a book): as many as the system says can
/// run now (`available_parallelism`, asked each time: Android takes cores away and gives an app in the background only its slow
/// ones), no more than the pieces, and at least one. No fixed number: on the SM-T580 (8 cores, 32-bit Android) a book's items read
/// on 8 threads opened it 25 to 50 % sooner than on 2 (docs/internal/layout.md, "Reading by parts", the threads); a piece of work
/// is handed to the next thread free, so slow and fast cores even out.
pub fn threads(work: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    // work no one waits for leaves a core to what is waited for (`in_background`)
    let cores = if BACKGROUND.with(std::cell::Cell::get) {
        cores.saturating_sub(1)
    } else {
        cores
    };
    cores.min(work).max(1)
}

/// What a thread does first when it begins work no one waits for (`in_background`): the app lowers its priority there (Android's
/// `THREAD_PRIORITY_BACKGROUND`, nice 10: a system call the core, which has no unsafe code, leaves to the app). The threads it
/// starts take its priority with them.
static BACKGROUND_START: std::sync::RwLock<Option<fn()>> = std::sync::RwLock::new(None);

/// Sets what a thread does first when it begins work no one waits for (`in_background`).
pub fn set_background_start(start: fn()) {
    if let Ok(mut slot) = BACKGROUND_START.write() {
        *slot = Some(start);
    }
}

thread_local! {
    /// This thread does work no one waits for just now (`in_background`).
    static BACKGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `work`, on a thread of its own, as work no one waits for just now (the rest of a book read while its page is shown), as
/// Android asks of such work (developer.android.com, "Better performance through threading"): the thread's priority lowered first
/// (`set_background_start`), and the threads it shares its work out among (`threads`) a core fewer than there are, so that the page
/// being laid out and drawn meanwhile keeps a core of its own and is not slowed.
pub fn in_background<T>(work: impl FnOnce() -> T) -> T {
    if let Some(start) = BACKGROUND_START.read().ok().and_then(|s| *s) {
        start();
    }
    BACKGROUND.with(|b| b.set(true));
    let out = work();
    BACKGROUND.with(|b| b.set(false));
    out
}

/// The stack of the thread a drawing runs on (a table inside a table inside ... as deep as the parser lets).
pub const STACK: usize = 128 * 1024 * 1024;

/// The stacks such a thread is asked for, the largest first: a 32-bit device whose memory is in pieces may have no room for 128
/// MiB in one (the SM-T580, 14 December 2026: a book refused with "Try again (os error 11)" after many files opened), and the readers
/// keep their depth within limits a few MiB hold (their tests run on threads of 2 MiB).
const STACKS: [usize; 3] = [STACK, STACK / 4, STACK / 16];

/// The stacks of a thread among several sharing one piece of work out (`spawn_scoped_worker`: a book's parts read, a drawing's
/// bands): the readers' and the drawing's depth within limits a few MiB hold, and as many such threads as there are cores, each
/// of 128 MiB, took a 32-bit process's room (the SM-T580, 17 December 2026: two books opened one after the other, the rest of the
/// first still read, 8 parts' threads and 8 bands' asked for some 2 GiB of stacks; a band then found no memory and the app ended).
const WORKER_STACKS: [usize; 2] = [16 * 1024 * 1024, 4 * 1024 * 1024];

/// The most of the address space the stacks of the threads alive take together: a 32-bit process has some 3 GiB for everything,
/// its libraries, its heap and the pictures in it; a 64-bit one, room for any number. A thread that would take more is given a
/// smaller stack, or none (`reserve`).
const STACK_BUDGET: usize = if cfg!(target_pointer_width = "32") {
    768 * 1024 * 1024
} else {
    usize::MAX / 4
};

/// The bytes of stacks reserved by the threads alive (`reserve`, `Reserved`).
static RESERVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A stack of `bytes` taken from `STACK_BUDGET` while it lives: given back when it is dropped (the thread ends, or was not made).
struct Reserved(usize);

impl Drop for Reserved {
    fn drop(&mut self) {
        RESERVED.fetch_sub(self.0, std::sync::atomic::Ordering::AcqRel);
    }
}

/// `bytes` of stack taken from what is left of `STACK_BUDGET`, if that much is left.
fn reserve(bytes: usize) -> Option<Reserved> {
    use std::sync::atomic::Ordering;
    RESERVED
        .try_update(Ordering::AcqRel, Ordering::Acquire, |taken| {
            taken.checked_add(bytes).filter(|&sum| sum <= STACK_BUDGET)
        })
        .ok()
        .map(|_| Reserved(bytes))
}

/// A thread called `name` running `work` on a large stack: the largest of `STACKS` the system gives. `None` from it only if the
/// work was gone, which a thread that started never finds. The error of the last refusal when none is given.
pub fn spawn_large<T, F>(name: &str, work: F) -> std::io::Result<std::thread::JoinHandle<Option<T>>>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    spawn_on(&STACKS, name, work)
}

/// `spawn_large` with the stacks `stacks` tried in turn.
fn spawn_on<T, F>(stacks: &[usize], name: &str, work: F) -> std::io::Result<std::thread::JoinHandle<Option<T>>>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(work)));
    let mut refused = std::io::Error::other("no room for a thread's stack");
    for &stack in stacks {
        let Some(reserved) = reserve(stack) else { continue };
        let taken = std::sync::Arc::clone(&slot);
        match std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(stack)
            .spawn(move || {
                let _reserved = reserved;
                run(&taken)
            }) {
            Ok(handle) => return Ok(handle),
            Err(e) => refused = e,
        }
    }
    Err(refused)
}

/// `spawn_large` in a scope (`std::thread::scope`): the work may borrow from it.
pub fn spawn_scoped_large<'scope, 'env, T, F>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    name: &str,
    work: F,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, Option<T>>>
where
    T: Send + 'scope,
    F: FnOnce() -> T + Send + 'scope,
{
    spawn_scoped_on(&STACKS, scope, name, work)
}

/// A thread of a scope among several sharing a piece of work out (`threads` of them: a book's parts, a drawing's bands), on a
/// stack of `WORKER_STACKS`; refused when none is left in `STACK_BUDGET`, and then its share is the caller's to do.
pub fn spawn_scoped_worker<'scope, 'env, T, F>(
    scope: &'scope std::thread::Scope<'scope, 'env>,
    name: &str,
    work: F,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, Option<T>>>
where
    T: Send + 'scope,
    F: FnOnce() -> T + Send + 'scope,
{
    spawn_scoped_on(&WORKER_STACKS, scope, name, work)
}

/// A thread of a scope on the first of `stacks` the budget and the system give.
fn spawn_scoped_on<'scope, 'env, T, F>(
    stacks: &[usize],
    scope: &'scope std::thread::Scope<'scope, 'env>,
    name: &str,
    work: F,
) -> std::io::Result<std::thread::ScopedJoinHandle<'scope, Option<T>>>
where
    T: Send + 'scope,
    F: FnOnce() -> T + Send + 'scope,
{
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(work)));
    let mut refused = std::io::Error::other("no room for a thread's stack");
    for &stack in stacks {
        let Some(reserved) = reserve(stack) else { continue };
        let taken = std::sync::Arc::clone(&slot);
        match std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(stack)
            .spawn_scoped(scope, move || {
                let _reserved = reserved;
                run(&taken)
            }) {
            Ok(handle) => return Ok(handle),
            Err(e) => refused = e,
        }
    }
    Err(refused)
}

/// The work left in `slot` run, if it is there (a thread refused leaves it for the next).
fn run<T, F: FnOnce() -> T>(slot: &std::sync::Mutex<Option<F>>) -> Option<T> {
    let work = slot.lock().ok().and_then(|mut w| w.take());
    work.map(|w| w())
}

/// An error that says what could not be read.
pub fn unreadable(e: impl std::fmt::Display) -> DecodeError {
    DecodeError::Unreadable(e.to_string())
}

/// Whether the name of `path` ends in `.ext`, in any case.
pub fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// The bytes of `path`; a file bigger than `max` is refused before it is read.
pub fn read_limited(path: &Path, max: u64) -> Result<Vec<u8>, DecodeError> {
    if std::fs::metadata(path).map_err(unreadable)?.len() > max {
        return Err(DecodeError::FileTooLarge(max));
    }
    std::fs::read(path).map_err(unreadable)
}

/// Runs `work` on a thread called `name` with a large stack; a panic of it is the error `failure`.
pub fn draw_on_thread<T, F>(name: &str, failure: &str, work: F) -> Result<T, DecodeError>
where
    T: Send,
    F: FnOnce() -> Result<T, DecodeError> + Send,
{
    std::thread::scope(|scope| {
        spawn_scoped_large(scope, name, work)
            .map_err(unreadable)?
            .join()
            .ok()
            .flatten()
            .unwrap_or_else(|| Err(unreadable(failure)))
    })
}

/// The little-endian `u16` at `at`, if the data reaches that far.
pub fn le_u16(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

/// The little-endian `u32` at `at`, if the data reaches that far.
pub fn le_u32(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its file should stop at once
mod tests {
    use super::*;

    /// A stack the system will not give is followed by a smaller one, and the work runs once, on it.
    #[test]
    fn a_thread_refused_its_stack_is_started_on_a_smaller_one() {
        let ran = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = std::sync::Arc::clone(&ran);
        let handle = spawn_on(&[usize::MAX / 2, 256 * 1024], "test", move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            7
        })
        .expect("started on the smaller stack");
        assert_eq!(handle.join().expect("joined"), Some(7));
        assert_eq!(ran.load(std::sync::atomic::Ordering::SeqCst), 1);
        // none given: the last refusal is the error, and the work never runs
        assert!(spawn_on(&[usize::MAX / 2], "test", || 1).is_err());
    }

    #[test]
    fn a_file_over_its_limit_is_refused_with_the_limit_of_bytes_not_of_pixels() {
        let path = std::env::temp_dir().join(format!("peekel-guard-{}.bin", std::process::id()));
        std::fs::write(&path, vec![0u8; 1024 * 1024 + 1]).expect("makes the file");
        let refused = read_limited(&path, 1024 * 1024);
        let _ = std::fs::remove_file(&path);
        let Err(e) = refused else {
            panic!("a file over the limit was read");
        };
        assert!(matches!(e, DecodeError::FileTooLarge(1_048_576)));
        assert_eq!(e.to_string(), "the file is too large (over 1 MB)");
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // a test that cannot make its fixture should stop at once
mod stack_tests {
    use super::*;

    /// A stack is taken from the budget while it lives and given back after; one larger than the budget is refused; a worker thread
    /// runs its work and gives its stack back when it ends.
    #[test]
    fn stacks_are_taken_from_the_budget_and_given_back() {
        assert!(reserve(STACK_BUDGET + 1).is_none());
        let taken = reserve(1024).expect("room for a small stack");
        assert!(RESERVED.load(std::sync::atomic::Ordering::Acquire) >= 1024);
        drop(taken);
        let out = std::thread::scope(|scope| {
            spawn_scoped_worker(scope, "test worker", || 2 + 2)
                .expect("a worker")
                .join()
                .ok()
                .flatten()
        });
        assert_eq!(out, Some(4));
    }
}
