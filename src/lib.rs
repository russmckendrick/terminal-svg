// GPUI's derive macros name the `gpui` crate; GPUI Kit stands in for it.
#[cfg(all(feature = "app", target_os = "macos"))]
extern crate gpui_kit as gpui;

pub mod anim;
#[cfg(all(feature = "app", target_os = "macos"))]
pub mod app;
pub mod capture;
pub mod cast;
pub mod cli;
pub mod config;
pub mod document;
pub mod edit;
#[cfg(feature = "editor")]
pub mod editor;
pub mod embed;
pub mod font;
pub mod library;
pub mod live;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod options;
pub mod pipeline;
pub mod png;
pub mod render;
pub mod secrets;
pub mod term;
pub mod theme;
pub mod timeline;
