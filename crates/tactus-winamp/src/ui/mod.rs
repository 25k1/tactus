#![expect(
    clippy::not_unsafe_ptr_arg_deref,
    reason = "HWND is a raw pointer, and user32 validates window handles itself"
)]

pub mod controls;
pub mod dialog;
pub mod folder;
