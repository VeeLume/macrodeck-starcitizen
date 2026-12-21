//! Work that would block a hook, on a thread of its own.

use macrodeck_lib::prelude::*;
use tracing::warn;

/// Run `f` on a new thread called `name`.
pub fn spawn(cx: &Context, name: &str, f: impl FnOnce(&Context) + Send + 'static) {
    let cx = cx.clone();
    let spawned = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || f(&cx));
    if let Err(e) = spawned {
        warn!("could not start {name}: {e}");
    }
}
