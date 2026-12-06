//! Windows needs no accessibility grant for a low-level keyboard hook.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PermissionState {
    Ready,
    NeedsGrant,
}

pub fn state() -> PermissionState {
    PermissionState::Ready
}

pub fn prompt() {}

pub fn offer_stale_reset() {}
