//! Permissions.
//!
//! A Windows low-level keyboard hook needs no user grant and no special
//! privilege, so the whole prompt-and-poll flow collapses to "ready". These
//! functions keep the settings UI and the lifecycle host platform-neutral.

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
