//! The `dall` binary, from the outside: one module per command.

#[path = "../common/mod.rs"]
mod common;

mod ack;
mod apply;
mod commands;
mod export;
mod flag;
mod support;
mod view_server;
