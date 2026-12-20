use std::any::Any;
use std::cell::UnsafeCell;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

pub trait Executor: Send + Sync {
    fn execute_indexed<R, F>(&self, len: usize, work: F) -> Vec<R>
    where
        R: Send,
        F: Fn(usize) -> R + Sync;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SerialExecutor;

impl Executor for SerialExecutor {
    fn execute_indexed<R, F>(&self, len: usize, work: F) -> Vec<R>
    where
        R: Send,
        F: Fn(usize) -> R + Sync,
    {
        (0..len).map(work).collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ParallelExecutor {
    threads: usize,
}

impl ParallelExecutor {
    pub fn new(threads: usize) -> Self {
        Self {
            threads: threads.max(1),
        }
    }

    pub fn threads(&self) -> usize {
        self.threads
    }
}

impl Executor for ParallelExecutor {
    fn execute_indexed<R, F>(&self, len: usize, work: F) -> Vec<R>
    where
        R: Send,
        F: Fn(usize) -> R + Sync,
    {
        execute_indexed(len, self.threads, work)
    }
}

pub fn available_parallelism() -> usize {
    #[cfg(unix)]
    {
        // _SC_NPROCESSORS_ONLN: 84 on Linux, 58 on macOS.
        #[cfg(target_os = "linux")]
        const SC_NPROCESSORS_ONLN: i32 = 84;
        #[cfg(target_os = "macos")]
        const SC_NPROCESSORS_ONLN: i32 = 58;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        const SC_NPROCESSORS_ONLN: i32 = 84;

        unsafe extern "C" {
            fn sysconf(name: i32) -> isize;
        }
        // SAFETY: sysconf with _SC_NPROCESSORS_ONLN has no pointer arguments or aliasing preconditions.
        let count = unsafe { sysconf(SC_NPROCESSORS_ONLN) };
        if count > 0 {
            return count as usize;
        }
        1
    }
    #[cfg(not(unix))]
    {
        std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
    }
}

/// Runs `work(0..len)` across up to `threads` worker threads and returns results in
/// deterministic input order `0..len`.
///
/// On Unix this uses POSIX `pthread_create`/`pthread_join` directly so parallel execution
/// works both under BLAZE 2026-10-27 (whose `std::thread` fails to link `static MIN`) and
/// standard `rustc`.
pub fn execute_indexed<R, F>(len: usize, threads: usize, work: F) -> Vec<R>
where
    R: Send,
    F: Fn(usize) -> R + Sync,
{
    if len == 0 {
        return Vec::new();
    }
    let worker_count = threads.max(1).min(len);
    if worker_count <= 1 {
        return (0..len).map(work).collect();
    }

    #[cfg(unix)]
    {
        execute_unix_pthreads(len, worker_count, &work)
    }
    #[cfg(not(unix))]
    {
        execute_std_scope(len, worker_count, &work)
    }
}

struct SyncSlots<R> {
    slots: Vec<UnsafeCell<Option<R>>>,
}

// SAFETY: Each slot index `0..len` is claimed by at most one worker via monotonic `AtomicUsize::fetch_add`
// and slots are only read after every spawned thread has been joined.
unsafe impl<R: Send> Sync for SyncSlots<R> {}

impl<R> SyncSlots<R> {
    fn new(len: usize) -> Self {
        let mut slots = Vec::with_capacity(len);
        for _ in 0..len {
            slots.push(UnsafeCell::new(None));
        }
        Self { slots }
    }

    unsafe fn write(&self, index: usize, value: R) {
        // SAFETY: Caller guarantees unique ownership of `index`.
        unsafe {
            *self.slots[index].get() = Some(value);
        }
    }

    fn into_vec(self) -> Vec<R> {
        self.slots
            .into_iter()
            .map(|cell| cell.into_inner().expect("every indexed slot was populated"))
            .collect()
    }
}

#[cfg(unix)]
fn execute_unix_pthreads<R, F>(len: usize, worker_count: usize, work: &F) -> Vec<R>
where
    R: Send,
    F: Fn(usize) -> R + Sync,
{
    use std::ffi::c_void;
    use std::ptr;

    unsafe extern "C" {
        fn pthread_create(
            thread: *mut usize,
            attr: *const c_void,
            start_routine: extern "C" fn(*mut c_void) -> *mut c_void,
            arg: *mut c_void,
        ) -> i32;
        fn pthread_join(thread: usize, retval: *mut *mut c_void) -> i32;
    }

    struct Shared<'a, R, F> {
        len: usize,
        next: AtomicUsize,
        slots: SyncSlots<R>,
        work: &'a F,
        first_panic: Mutex<Option<Box<dyn Any + Send>>>,
    }

    fn run_worker<R: Send, F: Fn(usize) -> R + Sync>(shared: &Shared<'_, R, F>) {
        loop {
            let index = shared.next.fetch_add(1, Ordering::Relaxed);
            if index >= shared.len {
                break;
            }
            match panic::catch_unwind(AssertUnwindSafe(|| (shared.work)(index))) {
                Ok(value) => {
                    // SAFETY: `index < shared.len` and unique across all workers.
                    unsafe {
                        shared.slots.write(index, value);
                    }
                }
                Err(payload) => {
                    let mut guard = shared
                        .first_panic
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    if guard.is_none() {
                        *guard = Some(payload);
                    }
                    shared.next.store(shared.len, Ordering::Relaxed);
                    break;
                }
            }
        }
    }

    extern "C" fn trampoline<R: Send, F: Fn(usize) -> R + Sync>(arg: *mut c_void) -> *mut c_void {
        // SAFETY: `arg` points to `Shared` on the caller stack which outlives all joined pthreads.
        let shared = unsafe { &*(arg as *const Shared<'_, R, F>) };
        run_worker(shared);
        ptr::null_mut()
    }

    let shared = Shared {
        len,
        next: AtomicUsize::new(0),
        slots: SyncSlots::new(len),
        work,
        first_panic: Mutex::new(None),
    };

    // Spawn worker_count - 1 background pthreads; the caller thread participates as worker 0.
    let spawn_count = worker_count - 1;
    let mut handles = Vec::with_capacity(spawn_count);
    let shared_ptr = (&shared as *const Shared<'_, R, F>) as *mut c_void;
    for _ in 0..spawn_count {
        let mut tid: usize = 0;
        // SAFETY: `trampoline` never unwinds across FFI and all spawned threads are joined below.
        let rc = unsafe { pthread_create(&mut tid, ptr::null(), trampoline::<R, F>, shared_ptr) };
        if rc == 0 {
            handles.push(tid);
        } else {
            break;
        }
    }

    run_worker(&shared);

    for tid in handles {
        // SAFETY: Every handle in `handles` came from a successful `pthread_create`.
        let _ = unsafe { pthread_join(tid, ptr::null_mut()) };
    }

    if let Some(payload) = shared
        .first_panic
        .into_inner()
        .unwrap_or_else(|poison| poison.into_inner())
    {
        panic::resume_unwind(payload);
    }

    shared.slots.into_vec()
}

#[cfg(not(unix))]
fn execute_std_scope<R, F>(len: usize, worker_count: usize, work: &F) -> Vec<R>
where
    R: Send,
    F: Fn(usize) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let slots = SyncSlots::new(len);
    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= len {
                    break;
                }
                let value = work(index);
                unsafe {
                    slots.write(index, value);
                }
            });
        }
    });
    slots.into_vec()
}
