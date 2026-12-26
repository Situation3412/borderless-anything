//! Platform-independent logic for Borderless.
//!
//! Everything that touches real windows goes through the [`platform::WindowApi`]
//! trait (think of it as a C# interface). The real Win32 implementation only
//! compiles on Windows; an in-memory fake lets the logic be unit-tested on Linux.

pub mod command;
pub mod diag;
pub mod engine;
pub mod geom;
pub mod geometry;
pub mod platform;
pub mod session;
pub mod settings;
pub mod startup;
pub mod store;
pub mod styler;
pub mod update;

pub use engine::{Engine, Notice, Outcome, SessionSummary, Skip, WindowInfo};
pub use geom::Rect;
pub use platform::{ApiError, WindowApi, WindowId};
pub use settings::{Action, Settings};
