//! The thread every decoded program lives on.

use super::{printable, Fault};
use std::any::Any;
use std::panic::{self, AssertUnwindSafe};

/// The stack of the thread [`guarded`] runs its closure on. Reserved lazily:
/// only the pages a deep program touches are ever committed.
const GUARDED_STACK_BYTES: usize = 1 << 30;

/// Runs `f` on a thread with a 1 GiB stack under catch_unwind. A panic is
/// `Fault::Panicked` (its first line, at most 200 printable characters); a
/// thread that cannot start is `Fault::Spawn`.
pub fn guarded<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Fault> {
    let handle = std::thread::Builder::new()
        .name("uplc-guarded".into())
        .stack_size(GUARDED_STACK_BYTES)
        .spawn(move || panic::catch_unwind(AssertUnwindSafe(f)))
        .map_err(|e| Fault::Spawn(printable(&e.to_string())))?;
    match handle.join() {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(payload)) | Err(payload) => {
            let message = panic_message(payload.as_ref());
            Err(Fault::Panicked(printable(
                message.lines().next().unwrap_or(""),
            )))
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "a panic without a message".to_string()
    }
}
