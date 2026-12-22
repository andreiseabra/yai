//! Model Context Protocol (`docs/plano/04-agente.md` §9): the servers a
//! `mcp.json` names, and their tools. Everything a server says is untrusted.

mod client;
mod config;
mod elicit;
mod http;
mod server;
mod template;

pub use client::{Client, Tool};
pub use config::{ConfigError, ServerConfig, add, read, remove, tool_name};
pub use elicit::{Reply, Request};
pub use server::{Call, serve, serve_stdio};
pub use template::{Kind, create, example};
