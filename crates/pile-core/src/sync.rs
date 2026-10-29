//! The thread primitives the writer channel is built on (`writer.rs`): std's and parking_lot's in
//! every build of pile, Shuttle's when built with `--cfg shuttle`, so `tests/writer_shuttle.rs`
//! runs the real channel code under Shuttle's schedulers. In pile's builds these are plain
//! re-exports: nothing is wrapped and nothing costs more.
//!
//! Under Shuttle, `Mutex` and `Condvar` are thin wrappers giving Shuttle's std-shaped locks
//! parking_lot's shape (no poisoning; `Condvar::wait` takes the guard by `&mut`), so the writer's
//! code is the same text in both builds.

#[cfg(not(shuttle))]
pub(crate) use parking_lot::{Condvar, Mutex};
#[cfg(not(shuttle))]
pub(crate) use std::sync::mpsc;
#[cfg(not(shuttle))]
pub(crate) use std::thread;

#[cfg(shuttle)]
pub(crate) use shuttle::{sync::mpsc, thread};
#[cfg(shuttle)]
pub(crate) use shuttled::{Condvar, Mutex};

#[cfg(shuttle)]
mod shuttled {
    use std::ops::{Deref, DerefMut};
    use std::sync::PoisonError;

    #[derive(Default)]
    pub(crate) struct Mutex<T>(shuttle::sync::Mutex<T>);

    impl<T> Mutex<T> {
        pub(crate) fn new(value: T) -> Mutex<T> {
            Mutex(shuttle::sync::Mutex::new(value))
        }

        pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
            MutexGuard(Some(
                self.0.lock().unwrap_or_else(PoisonError::into_inner),
            ))
        }
    }

    /// Always `Some` but inside `Condvar::wait`, which hands the guard to Shuttle and back.
    pub(crate) struct MutexGuard<'a, T>(Option<shuttle::sync::MutexGuard<'a, T>>);

    impl<T> Deref for MutexGuard<'_, T> {
        type Target = T;
        fn deref(&self) -> &T {
            self.0.as_ref().expect("held")
        }
    }

    impl<T> DerefMut for MutexGuard<'_, T> {
        fn deref_mut(&mut self) -> &mut T {
            self.0.as_mut().expect("held")
        }
    }

    #[derive(Default)]
    pub(crate) struct Condvar(shuttle::sync::Condvar);

    impl Condvar {
        pub(crate) fn wait<T>(&self, guard: &mut MutexGuard<'_, T>) {
            let held = guard.0.take().expect("held");
            guard.0 = Some(self.0.wait(held).unwrap_or_else(PoisonError::into_inner));
        }

        pub(crate) fn notify_all(&self) {
            self.0.notify_all();
        }
    }
}
