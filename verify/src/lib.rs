//! Compiles and runs every ```rust block of the tutorial as a doctest: first the
//! English text (authoritative), then its Chinese translation.
#![doc = include_str!("../../tutorial.md")]

// Chinese translation; `tests/translation_sync.rs` keeps it structurally in sync with the English text.
#[doc = include_str!("../../tutorial.zh-CN.md")]
pub mod zh_cn {}
