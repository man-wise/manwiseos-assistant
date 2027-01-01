//! The screen UI of manwiseOS: a full-screen console UI (no graphics system
//! needed, so the image stays small). For now it has the setup wizard; the
//! take-control screen comes later.

mod setup;

pub use setup::{SetupChoice, run_setup};
