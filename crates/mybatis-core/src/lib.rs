//! Platform-independent MyBatis models and text tools.
pub mod java;
pub mod mapper;
pub mod text;
pub mod text_engine;

pub const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
