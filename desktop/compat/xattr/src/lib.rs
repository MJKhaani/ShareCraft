//! Compatibility facade for the xattr 0.2 API used by zed-async-tar.
//! Reuses the maintained implementation instead of pinning an obsolete libc.
//! No change to ShareCraft's receive-file metadata policy.
pub use xattr_current::*;
