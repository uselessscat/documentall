//! Adapters: concrete infrastructure (filesystem, clock, workspace, loopback
//! HTTP and the embedded viewer build).

pub mod clock;
pub mod fs_store;
pub mod http;
pub mod runner;
pub mod viewer_assets;
pub mod workspace;
