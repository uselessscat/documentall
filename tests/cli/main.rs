//! The `dall` binary, from the outside: one module per command.

#[path = "../common/mod.rs"]
mod common;

mod ack;
mod apply;
mod commands;
mod export;
mod from_export;
mod flag;
mod operations;
mod resolve;
mod schema;
mod search;
mod support;
mod test_links;
mod view_server;
mod yaml;
