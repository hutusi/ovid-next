//! Earlier versions of the pieces, in `ovid_library::versions`.

use gpui::Global;
use ovid_library::versions::Versions;
use std::io;

/// Where Ovid keeps them.
pub struct Store(pub Versions);

impl Global for Store {}

/// Go on without a version that couldn't be kept: what is being written matters more.
pub(crate) fn tell(kept: io::Result<()>) {
    if let Err(e) = kept {
        eprintln!("ovid: couldn’t keep an earlier version: {e}");
    }
}
