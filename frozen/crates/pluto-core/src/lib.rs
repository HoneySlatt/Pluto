//! What the Pluto clients share: the server connection (`protocol`), the
//! conversation model it fills (`model`) and the timeline built from it
//! (`timeline`, with the published pages, MCP apps and generated images
//! it places).

use std::sync::Arc;
use std::time::Duration;

pub mod access;
pub mod agent_names;
pub mod agent_requests;
pub mod background_tasks;
pub mod change_request;
pub mod chat_files;
pub mod chat_requests;
pub mod clone_address;
pub mod command_output;
pub mod commands;
pub mod context;
pub mod diagnostics;
pub mod diff;
pub mod durable;
pub mod forge;
#[cfg(any(test, feature = "fuzzing"))]
pub mod fuzzing;
pub mod generated_images;
pub mod html_render;
pub mod http;
pub mod issues;
mod listing;
pub mod local_servers;
pub mod mcp_app;
pub mod mcp_servers;
pub mod media;
pub mod merged_threads;
pub mod model;
pub mod notifications;
pub mod order_keys;
pub mod pasted_secrets;
pub mod peer_links;
pub mod projects;
pub mod protocol;
pub mod provider_setup;
pub mod pull_requests;
pub mod read_aloud;
pub mod repositories;
pub mod requests;
pub mod scheduled_tasks;
pub mod secret_requests;
pub mod server_link;
pub mod server_settings;
pub mod snooze_presets;
pub mod spaces;
pub mod terminal_output;
pub mod text_generators;
pub mod thread_groups;
pub mod thread_handoff;
pub mod thread_tags;
pub mod timeline;
pub mod tool_presentation;
pub mod undrawn;
pub mod usage_access;
pub mod version;
pub mod voice;
pub mod waiting_list;
pub mod wake;
pub mod webhook_tasks;
pub mod workflows;
pub mod worktree_layout;
pub mod worktree_setup;

/// Asks the client's interface to redraw, now or after a delay; the
/// connection worker calls it when an event arrives.
#[derive(Clone)]
pub struct Repaint(Arc<dyn Fn(Option<Duration>) + Send + Sync>);

impl Repaint {
    pub fn new(redraw: impl Fn(Option<Duration>) + Send + Sync + 'static) -> Self {
        Self(Arc::new(redraw))
    }

    pub fn now(&self) {
        (self.0)(None);
    }

    pub fn after(&self, delay: Duration) {
        (self.0)(Some(delay));
    }
}
