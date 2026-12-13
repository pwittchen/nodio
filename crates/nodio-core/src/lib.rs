//! nodio-core — everything about notes that doesn't need Tauri (SPEC §11): the note model,
//! the preview render pipeline, tables as text, tasks, images and the workspace index.

pub mod autolink;
pub mod check;
pub mod groups;
pub mod highlight;
pub mod images;
pub mod index;
pub mod links;
pub mod markdown;
pub mod notes;
pub mod patch;
pub mod sanitize;
pub mod tables;
pub mod tasks;
pub mod templates;

pub use markdown::{RenderOptions, Rendered, render};
pub use patch::Patch;
