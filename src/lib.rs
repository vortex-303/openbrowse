//! OpenBrowse browser engine.
//!
//! Extracted from Parity's browser layer: one set of page tools written on top of the
//! Chrome DevTools Protocol, working over two backends — an isolated Chrome launched
//! with its own profile, or the user's own Chrome through the OpenBrowse Browser Bridge
//! extension — plus an MCP stdio server so any agent (OpenCode, Claude Code, etc.) can
//! use the same engine.

pub mod browser;
pub mod chrome_native;
pub mod config;
pub mod image_fit;
pub mod ocr;
