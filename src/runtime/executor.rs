use std::any::Any;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Dyn-safe execution strategy supporting deterministic index-ordered work and per-worker
/// reusable scratch state.
pub trait Executor: Send + Sync {
    fn threads(&self) -> usize;

    fn execute(&self, len: usize, work: &(dyn Fn(usize) + Sync)) {
        execute_indexed_void(len, self.threads(), work);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SerialExecutor;

impl Executor for SerialExecutor {
    fn threads(&self) -> usize {
        1
    }

    fn execute(&self, len: usize, work: &(dyn Fn(usize) + Sync)) {
        for index in 0..len {
            work(index);
        }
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
}

impl Default for ParallelExecutor {
    fn default() -> Self {
        Self::new(available_parallelism())
    }
}

impl Executor for ParallelExecutor {
    fn threads(&self) -> usize {
        self.threads
    }
}

pub fn available_parallelism() -> usize {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn sysconf(name: i32) -> isize;
        }
        #[cfg(target_os = "linux")]
        const SC_NPROCESSORS_ONLN: i32 = 84;
        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd"
        ))]
        const SC_NPROCESSORS_ONLN: i32 = 58;
        #[cfg(not(any(
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd"
        )))]
        const SC_NPROCESSORS_ONLN: i32 = 84;

        // SAFETY: `sysconf(_SC_NPROCESSORS_ONLN)` is a pure POSIX query with no memory hazards.
        let count = unsafe { sysconf(SC_NPROCESSORS_ONLN) };
        if count > 0 {
            return count as usize;
        }
    }
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
}

/// Runs `work(0..len)` across up to `threads` worker threads and returns results in
/// deterministic input order `0..len`.
pub fn execute_indexed<R, F>(len: usize, threads: usize, work: F) -> Vec<R>
where
    R: Send,
    F: Fn(usize) -> R + Sync,
{
    execute_indexed_with_scratch(len, threads, || (), |index, _| work(index))
}

/// Runs `work(index, &mut scratch)` across up to `threads` worker threads, creating ONE
/// reusable `S` per worker thread (zero per-item scratch allocations) and returning results in
/// deterministic input order `0..len`.
pub fn execute_indexed_with_scratch<R, S, Init, F>(
    len: usize,
    threads: usize,
    init_scratch: Init,
    work: F,
) -> Vec<R>
where
    R: Send,
    Init: Fn() -> S + Sync,
    F: Fn(usize, &mut S) -> R + Sync,
{
    if len == 0 {
        return Vec::new();
    }
    // Dynamic thread capping: avoid spawning excess idle threads on tiny workloads.
    let worker_count = threads.max(1).min(len);
    if worker_count <= 1 {
        let mut scratch = init_scratch();
        return (0..len).map(|index| work(index, &mut scratch)).collect();
    }

    #[cfg(unix)]
    {
        execute_unix_pthreads(len, worker_count, &init_scratch, &work)
    }

    #[cfg(not(unix))]
    {
        execute_std_scope(len, worker_count, &init_scratch, &work)
    }
}

fn execute_indexed_void(len: usize, threads: usize, work: &(dyn Fn(usize) + Sync)) {
    let _ = execute_indexed(len, threads, |idx| {
        work(idx);
    });
}

struct SyncSlots<R> {
    slots: Vec<UnsafeCell<Option<R>>>,
}

// SAFETY: Each slot index `0..len` is claimed by at most one worker via monotonic
// `AtomicUsize::fetch_add` and slots are only read after every spawned thread has been joined.
unsafe impl<R: Send> Sync for SyncSlots<R> {}

impl<R> SyncSlots<R> {
    fn new(len: usize) -> Self {
        let mut slots = Vec::with_capacity(len);
        for _ in 0..len {
            slots.push(UnsafeCell::new(None));
        }
        Self { slots }
    }

    #[inline]
    fn write(&self, index: usize, value: R) {
        // SAFETY: Caller guarantees unique ownership of `index`.
        unsafe {
            *self.slots[index].get() = Some(value);
        }
    }

    fn into_vec(self) -> Vec<R> {
        self.slots
            .into_iter()
            .map(|cell| cell.into_inner().expect("all work slots populated"))
            .collect()
    }
}

#[cfg(unix)]
fn execute_unix_pthreads<R, S, Init, F>(
    len: usize,
    worker_count: usize,
    init_scratch: &Init,
    work: &F,
) -> Vec<R>
where
    R: Send,
    Init: Fn() -> S + Sync,
    F: Fn(usize, &mut S) -> R + Sync,
{
    use std::ffi::c_void;
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

    type PthreadT = usize;

    #[repr(C)]
    struct PthreadAttr {
        _opaque: [u64; 8],
    }

    unsafe extern "C" {
        fn pthread_attr_init(attr: *mut PthreadAttr) -> i32;
        fn pthread_attr_setstacksize(attr: *mut PthreadAttr, stacksize: usize) -> i32;
        fn pthread_attr_destroy(attr: *mut PthreadAttr) -> i32;
        fn pthread_create(
            thread: *mut PthreadT,
            attr: *const PthreadAttr,
            start_routine: extern "C" fn(*mut c_void) -> *mut c_void,
            arg: *mut c_void,
        ) -> i32;
        fn pthread_join(thread: PthreadT, retval: *mut *mut c_void) -> i32;
    }

    struct Shared<'a, R, S, Init, F> {
        next: AtomicUsize,
        len: usize,
        slots: SyncSlots<R>,
        init_scratch: &'a Init,
        work: &'a F,
        panic: Mutex<Option<Box<dyn Any + Send + 'static>>>,
        _marker: std::marker::PhantomData<fn() -> S>,
    }

    fn run_worker<R, S, Init, F>(shared: &Shared<'_, R, S, Init, F>)
    where
        R: Send,
        Init: Fn() -> S + Sync,
        F: Fn(usize, &mut S) -> R + Sync,
    {
        let mut scratch = (shared.init_scratch)();
        loop {
            let index = shared.next.fetch_add(1, Ordering::Relaxed);
            if index >= shared.len {
                break;
            }
            match catch_unwind(AssertUnwindSafe(|| (shared.work)(index, &mut scratch))) {
                Ok(value) => shared.slots.write(index, value),
                Err(payload) => {
                    let mut guard = shared.panic.lock().unwrap_or_else(|e| e.into_inner());
                    if guard.is_none() {
                        *guard = Some(payload);
                    }
                    shared.next.store(shared.len, Ordering::Relaxed);
                    break;
                }
            }
        }
    }

    extern "C" fn worker_trampoline<R, S, Init, F>(arg: *mut c_void) -> *mut c_void
    where
        R: Send,
        Init: Fn() -> S + Sync,
        F: Fn(usize, &mut S) -> R + Sync,
    {
        // SAFETY: `arg` points to `Shared` which stays pinned on the caller's stack until
        // every spawned thread is joined before returning.
        let shared = unsafe { &*(arg as *const Shared<'_, R, S, Init, F>) };
        run_worker(shared);
        std::ptr::null_mut()
    }

    let shared = Shared {
        next: AtomicUsize::new(0),
        len,
        slots: SyncSlots::new(len),
        init_scratch,
        work,
        panic: Mutex::new(None),
        _marker: std::marker::PhantomData,
    };

    // 2 MiB explicit stack per worker (4x leaner than Linux's 8 MiB default, plenty for JSX/TS).
    const WORKER_STACK_BYTES: usize = 2 * 1024 * 1024;
    let mut attr = PthreadAttr { _opaque: [0; 8] };
    // SAFETY: `attr` is initialized and destroyed within this scope.
    let attr_ready = unsafe {
        pthread_attr_init(&mut attr) == 0
            && pthread_attr_setstacksize(&mut attr, WORKER_STACK_BYTES) == 0
    };
    let attr_ptr = if attr_ready {
        &attr as *const PthreadAttr
    } else {
        std::ptr::null()
    };

    let spawn_count = worker_count - 1;
    let mut handles: Vec<PthreadT> = Vec::with_capacity(spawn_count);
    let shared_ptr = (&shared as *const Shared<'_, R, S, Init, F>) as *mut c_void;

    for _ in 0..spawn_count {
        let mut handle: PthreadT = 0;
        // SAFETY: `shared_ptr` remains valid until all created threads are joined below.
        let rc = unsafe {
            pthread_create(
                &mut handle,
                attr_ptr,
                worker_trampoline::<R, S, Init, F>,
                shared_ptr,
            )
        };
        if rc == 0 {
            handles.push(handle);
        } else {
            break;
        }
    }

    if attr_ready {
        // SAFETY: `attr` was successfully initialized above.
        unsafe {
            pthread_attr_destroy(&mut attr);
        }
    }

    run_worker(&shared);

    for handle in handles {
        // SAFETY: Each `handle` was returned by a successful `pthread_create`.
        unsafe {
            pthread_join(handle, std::ptr::null_mut());
        }
    }

    if let Some(payload) = shared.panic.into_inner().unwrap_or_else(|e| e.into_inner()) {
        resume_unwind(payload);
    }

    shared.slots.into_vec()
}

#[cfg(not(unix))]
fn execute_std_scope<R, S, Init, F>(
    len: usize,
    worker_count: usize,
    init_scratch: &Init,
    work: &F,
) -> Vec<R>
where
    R: Send,
    Init: Fn() -> S + Sync,
    F: Fn(usize, &mut S) -> R + Sync,
{
    let next = AtomicUsize::new(0);
    let slots = SyncSlots::new(len);

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| {
                let mut scratch = init_scratch();
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= len {
                        break;
                    }
                    slots.write(index, work(index, &mut scratch));
                }
            });
        }
    });

    slots.into_vec()
}
