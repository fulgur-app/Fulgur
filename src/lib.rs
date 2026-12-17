//! Fulgur library
//!
//! This module exposes the Fulgur application's internal modules for testing
//! and potential library usage.

#![recursion_limit = "512"]

// Embeds `locales/*.yml`; must sit at the crate root, where `t!` looks up its backend.
rust_i18n::i18n!("locales", fallback = "en");

pub mod fulgur;

#[cfg(any(test, feature = "gpui-test-support"))]
pub mod test_support;

#[cfg(all(test, feature = "gpui-test-support"))]
mod workflow_tests;
