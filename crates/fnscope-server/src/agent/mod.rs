//! Agent harness transport, persistence and workspace adapters.
//!
//! P0 ships the durable scope/event projection. Later stack layers add the pure
//! engine crate, the server loop, permissions, mutation tools and delegation.

pub mod store;
