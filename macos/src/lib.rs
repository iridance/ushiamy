//! macOS 輸入法（InputMethodKit）。查碼引擎與設定和 Windows 版共用。
#![cfg(target_os = "macos")]

pub mod controller;
pub mod files;
pub mod input_source;
pub mod keys;
mod menu;
pub mod panel;
pub mod state;
