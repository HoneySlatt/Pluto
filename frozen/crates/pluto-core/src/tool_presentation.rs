//! Tool presentation: the T3 tool inventory and its labels
//! (`packages/shared/src/t3McpToolPresentation.ts`), how a tool call is
//! classified and named (`packages/shared/src/toolActivity.ts`), and the
//! T3 result envelope (`client-runtime/src/t3ToolSummary.ts` `readResult`).
//!
//! The labels keep upstream's "T3 thread" wording, as the server fork does.

use serde_json::{Map, Value};

use crate::model::TurnItem;

/// `T3McpToolDefinition`: `labels` are action, running, completed, detail.
#[derive(Debug, PartialEq)]
pub struct T3Tool {
    pub name: &'static str,
    pub labels: [&'static str; 4],
    /// `T3McpToolSummaryAction`.
    pub summary: &'static str,
    /// `t3-code`, `browser`, `device` or `pull-request`.
    pub icon: &'static str,
}

/// `T3_MCP_TOOLS`.
#[rustfmt::skip]
pub const TOOLS: &[T3Tool] = &[
    T3Tool { name: "link_pull_request", labels: ["Link", "Linking", "Linked", "a pull request"], summary: "link-pr", icon: "pull-request" },
    T3Tool { name: "unlink_pull_request", labels: ["Unlink", "Unlinking", "Unlinked", "a pull request"], summary: "unlink-pr", icon: "pull-request" },
    T3Tool { name: "list_thread_pull_requests", labels: ["Check", "Checking", "Checked", "linked pull requests"], summary: "list-prs", icon: "pull-request" },
    T3Tool { name: "watch_pull_request", labels: ["Watch", "Watching", "Watching", "a pull request"], summary: "watch-pr", icon: "pull-request" },
    T3Tool { name: "unwatch_pull_request", labels: ["Stop watching", "Stopping watching", "Stopped watching", "a pull request"], summary: "unwatch-pr", icon: "pull-request" },
    T3Tool { name: "write_pull_request_guides", labels: ["Write", "Writing", "Started", "review guides"], summary: "write-pr-guides", icon: "pull-request" },
    T3Tool { name: "read_pull_request_guide", labels: ["Read", "Reading", "Read", "a review guide"], summary: "read-pr-guide", icon: "pull-request" },
    T3Tool { name: "orchestrator_capabilities", labels: ["Get", "Getting", "Got", "orchestration capabilities"], summary: "capabilities", icon: "t3-code" },
    T3Tool { name: "delegate_task", labels: ["Delegate", "Delegating", "Delegated", "a child task"], summary: "delegate", icon: "t3-code" },
    T3Tool { name: "task_status", labels: ["Get", "Getting", "Got", "delegated task status"], summary: "task-status", icon: "t3-code" },
    T3Tool { name: "task_cancel", labels: ["Cancel", "Canceling", "Requested cancellation of", "delegated task"], summary: "task-cancel", icon: "t3-code" },
    T3Tool { name: "schedule_task", labels: ["Schedule", "Scheduling", "Scheduled", "a task"], summary: "schedule-create", icon: "t3-code" },
    T3Tool { name: "list_scheduled_tasks", labels: ["List", "Listing", "Listed", "scheduled tasks"], summary: "schedule-list", icon: "t3-code" },
    T3Tool { name: "update_scheduled_task", labels: ["Update", "Updating", "Updated", "a scheduled task"], summary: "schedule-update", icon: "t3-code" },
    T3Tool { name: "delete_scheduled_task", labels: ["Delete", "Deleting", "Requested deletion of", "a scheduled task"], summary: "schedule-delete", icon: "t3-code" },
    T3Tool { name: "request_secret", labels: ["Ask for", "Asking for", "Asked for", "a secret"], summary: "secret-request", icon: "t3-code" },
    T3Tool { name: "create_threads", labels: ["Create", "Creating", "Created", "T3 threads"], summary: "thread-create", icon: "t3-code" },
    T3Tool { name: "t3_thread_start", labels: ["Start", "Starting", "Started", "a T3 thread"], summary: "thread-create", icon: "t3-code" },
    T3Tool { name: "t3_thread_list", labels: ["List", "Listing", "Listed", "T3 threads"], summary: "thread-list", icon: "t3-code" },
    T3Tool { name: "t3_thread_read", labels: ["Read", "Reading", "Read", "a T3 thread"], summary: "thread-read", icon: "t3-code" },
    T3Tool { name: "t3_thread_send", labels: ["Send", "Sending", "Sent", "to a T3 thread"], summary: "thread-send", icon: "t3-code" },
    T3Tool { name: "t3_thread_wait", labels: ["Wait", "Waiting", "Waited", "for a T3 thread"], summary: "thread-wait", icon: "t3-code" },
    T3Tool { name: "t3_workflow_stop", labels: ["Stop", "Stopping", "Requested a stop for", "a workflow"], summary: "workflow-stop", icon: "t3-code" },
    T3Tool { name: "t3_thread_interrupt", labels: ["Interrupt", "Interrupting", "Requested an interrupt of", "a T3 thread"], summary: "thread-interrupt", icon: "t3-code" },
    T3Tool { name: "t3_worktree_handoff", labels: ["Hand off", "Handing off", "Handed off", "thread to a git worktree"], summary: "worktree-handoff", icon: "t3-code" },
    T3Tool { name: "t3_worktree_status", labels: ["Get", "Getting", "Got", "thread worktree status"], summary: "worktree-status", icon: "t3-code" },
    T3Tool { name: "preview_status", labels: ["Get", "Getting", "Got", "preview browser status"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_open", labels: ["Open", "Opening", "Opened", "a page in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_navigate", labels: ["Navigate", "Navigating", "Navigated", "the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_dialog", labels: ["Respond", "Responding", "Responded", "to a preview browser dialog"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_snapshot", labels: ["Take a snapshot of", "Taking a snapshot of", "Took a snapshot of", "the preview page"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_click", labels: ["Click", "Clicking", "Clicked", "in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_press", labels: ["Press", "Pressing", "Pressed", "a key in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_type", labels: ["Type", "Typing", "Typed", "in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_hover", labels: ["Hover", "Hovering", "Hovered", "in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_select", labels: ["Choose", "Choosing", "Chose", "an option in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_drag", labels: ["Drag", "Dragging", "Dragged", "in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_upload", labels: ["Upload", "Uploading", "Uploaded", "files to the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_scroll", labels: ["Scroll", "Scrolling", "Scrolled", "the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_resize", labels: ["Resize", "Resizing", "Resized", "the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_evaluate", labels: ["Evaluate", "Evaluating", "Evaluated", "script in the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_wait_for", labels: ["Wait", "Waiting", "Waited", "for the preview page"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_set_appearance", labels: ["Set", "Setting", "Set", "preview browser appearance"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_recording_start", labels: ["Start", "Starting", "Started", "recording the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "preview_recording_stop", labels: ["Stop", "Stopping", "Stopped", "recording the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "device_list", labels: ["List", "Listing", "Listed", "simulators and emulators"], summary: "device", icon: "device" },
    T3Tool { name: "device_open", labels: ["Open", "Opening", "Opened", "a device in the Device panel"], summary: "device", icon: "device" },
    T3Tool { name: "device_screenshot", labels: ["Take a screenshot of", "Taking a screenshot of", "Took a screenshot of", "the device"], summary: "device", icon: "device" },
    T3Tool { name: "device_close", labels: ["Close", "Closing", "Closed", "a device"], summary: "device", icon: "device" },
    T3Tool { name: "run_scheduled_task_now", labels: ["Run", "Running", "Requested a run of", "a scheduled task"], summary: "schedule-run", icon: "t3-code" },
    T3Tool { name: "t3_queue_list", labels: ["List", "Listing", "Listed", "queued messages"], summary: "queue-list", icon: "t3-code" },
    T3Tool { name: "t3_queue_read", labels: ["Read", "Reading", "Read", "a queued message"], summary: "queue-read", icon: "t3-code" },
    T3Tool { name: "t3_queue_edit", labels: ["Edit", "Editing", "Edited", "a queued message"], summary: "queue-edit", icon: "t3-code" },
    T3Tool { name: "t3_queue_cancel", labels: ["Cancel", "Canceling", "Requested cancellation of", "a queued run"], summary: "queue-cancel", icon: "t3-code" },
    T3Tool { name: "t3_queue_reorder", labels: ["Reorder", "Reordering", "Reordered", "a queued run"], summary: "queue-reorder", icon: "t3-code" },
    T3Tool { name: "t3_queue_promote_to_steer", labels: ["Steer with", "Steering with", "Requested steering with", "a queued message"], summary: "queue-steer", icon: "t3-code" },
    T3Tool { name: "t3_pending_request_list", labels: ["List", "Listing", "Listed", "pending questions"], summary: "question-list", icon: "t3-code" },
    T3Tool { name: "t3_pending_request_read", labels: ["Read", "Reading", "Read", "pending questions"], summary: "question-read", icon: "t3-code" },
    T3Tool { name: "t3_pending_request_respond", labels: ["Answer", "Answering", "Answered", "pending questions"], summary: "question-respond", icon: "t3-code" },
    T3Tool { name: "t3_thread_configuration", labels: ["Read", "Reading", "Read", "thread configuration"], summary: "thread-configuration", icon: "t3-code" },
    T3Tool { name: "t3_thread_configure", labels: ["Set", "Setting", "Set", "thread model"], summary: "thread-configure", icon: "t3-code" },
    T3Tool { name: "t3_thread_fork", labels: ["Fork", "Forking", "Requested a fork of", "this thread"], summary: "thread-fork", icon: "t3-code" },
    T3Tool { name: "t3_thread_merge_back", labels: ["Merge", "Merging", "Requested a merge of", "thread context"], summary: "thread-merge", icon: "t3-code" },
    T3Tool { name: "t3_thread_search", labels: ["Search", "Searching", "Searched", "thread content"], summary: "thread-search", icon: "t3-code" },
    T3Tool { name: "t3_thread_transfers", labels: ["Read", "Reading", "Read", "thread transfers"], summary: "thread-transfers", icon: "t3-code" },
    T3Tool { name: "t3_thread_organize", labels: ["Organize", "Organizing", "Organized", "a thread"], summary: "thread-organize", icon: "t3-code" },
    T3Tool { name: "t3_thread_update", labels: ["Update", "Updating", "Updated", "T3 thread metadata"], summary: "thread-update", icon: "t3-code" },
    T3Tool { name: "t3_worktree_list", labels: ["List", "Listing", "Listed", "workspace branches"], summary: "worktree-list", icon: "t3-code" },
    T3Tool { name: "t3_preview_list", labels: ["List", "Listing", "Listed", "preview tabs"], summary: "browser", icon: "browser" },
    T3Tool { name: "t3_preview_close", labels: ["Close", "Closing", "Closed", "a preview tab"], summary: "browser", icon: "browser" },
    T3Tool { name: "t3_environment_read", labels: ["Read", "Reading", "Read", "environment preferences"], summary: "environment-read", icon: "t3-code" },
    T3Tool { name: "t3_environment_preferences_update", labels: ["Update", "Updating", "Updated", "environment preferences"], summary: "environment-update", icon: "t3-code" },
    T3Tool { name: "t3_thread_launch", labels: ["Launch", "Launching", "Launched", "a project thread"], summary: "thread-create", icon: "t3-code" },
    T3Tool { name: "t3_project_list", labels: ["List", "Listing", "Listed", "projects"], summary: "project-list", icon: "t3-code" },
    T3Tool { name: "t3_project_read", labels: ["Read", "Reading", "Read", "a project"], summary: "project-read", icon: "t3-code" },
    T3Tool { name: "t3_project_create", labels: ["Register", "Registering", "Registered", "a project"], summary: "project-create", icon: "t3-code" },
    T3Tool { name: "t3_project_update", labels: ["Update", "Updating", "Updated", "a project"], summary: "project-update", icon: "t3-code" },
    T3Tool { name: "t3_project_delete", labels: ["Delete", "Deleting", "Deleted", "a project"], summary: "project-delete", icon: "t3-code" },
    T3Tool { name: "t3_project_clone", labels: ["Clone", "Cloning", "Cloned", "a repository"], summary: "project-clone", icon: "t3-code" },
    T3Tool { name: "t3_attachment_prepare_upload", labels: ["Prepare", "Preparing", "Prepared", "an attachment upload"], summary: "attachment-prepare", icon: "t3-code" },
    T3Tool { name: "t3_attachment_discard", labels: ["Discard", "Discarding", "Discarded", "a pending attachment"], summary: "attachment-discard", icon: "t3-code" },
    T3Tool { name: "t3_thread_send_attachments", labels: ["Send", "Sending", "Sent", "attachments"], summary: "attachment-send", icon: "t3-code" },
    T3Tool { name: "html_preview", labels: ["Preview", "Previewing", "Previewed", "an HTML page"], summary: "html-preview", icon: "t3-code" },
    T3Tool { name: "html_check", labels: ["Check", "Checking", "Checked", "an HTML page"], summary: "html-preview", icon: "t3-code" },
    T3Tool { name: "html_render", labels: ["Render", "Rendering", "Rendered", "an HTML page"], summary: "html-render", icon: "t3-code" },
    T3Tool { name: "memory_save", labels: ["Save", "Saving", "Saved", "to memory"], summary: "memory-save", icon: "t3-code" },
    T3Tool { name: "memory_update", labels: ["Update", "Updating", "Updated", "a memory"], summary: "memory-update", icon: "t3-code" },
    T3Tool { name: "memory_delete", labels: ["Delete", "Deleting", "Deleted", "a memory"], summary: "memory-delete", icon: "t3-code" },
    T3Tool { name: "code_run", labels: ["Run", "Running", "Ran", "Python"], summary: "code-run", icon: "t3-code" },
    T3Tool { name: "link_pull_requests", labels: ["Link", "Linking", "Linked", "pull requests"], summary: "link-pr", icon: "pull-request" },
    T3Tool { name: "unlink_pull_requests", labels: ["Unlink", "Unlinking", "Unlinked", "pull requests by state"], summary: "unlink-pr", icon: "pull-request" },
    T3Tool { name: "list_issues", labels: ["List", "Listing", "Listed", "issues"], summary: "list-issues", icon: "t3-code" },
    T3Tool { name: "read_issue", labels: ["Read", "Reading", "Read", "an issue"], summary: "read-issue", icon: "t3-code" },
    T3Tool { name: "create_issue", labels: ["File", "Filing", "Filed", "an issue"], summary: "create-issue", icon: "t3-code" },
    T3Tool { name: "comment_on_issue", labels: ["Comment on", "Commenting on", "Commented on", "an issue"], summary: "comment-issue", icon: "t3-code" },
    T3Tool { name: "set_issue_state", labels: ["Change", "Changing", "Changed", "an issue's state"], summary: "set-issue-state", icon: "t3-code" },
    T3Tool { name: "link_issue", labels: ["Link", "Linking", "Linked", "an issue"], summary: "link-issue", icon: "t3-code" },
    T3Tool { name: "unlink_issue", labels: ["Unlink", "Unlinking", "Unlinked", "an issue"], summary: "unlink-issue", icon: "t3-code" },
    T3Tool { name: "list_thread_issues", labels: ["Check", "Checking", "Checked", "linked issues"], summary: "list-thread-issues", icon: "t3-code" },
    T3Tool { name: "pull_request_read", labels: ["Read", "Reading", "Read", "a pull request"], summary: "read-pr", icon: "pull-request" },
    T3Tool { name: "pull_request_list", labels: ["List", "Listing", "Listed", "pull requests"], summary: "list-repo-prs", icon: "pull-request" },
    T3Tool { name: "pull_request_create", labels: ["Open", "Opening", "Opened", "a pull request"], summary: "create-pr", icon: "pull-request" },
    T3Tool { name: "pull_request_update", labels: ["Update", "Updating", "Updated", "a pull request"], summary: "update-pr", icon: "pull-request" },
    T3Tool { name: "pull_request_respond", labels: ["Respond", "Responding", "Responded", "on a pull request"], summary: "respond-pr", icon: "pull-request" },
    T3Tool { name: "pull_request_review", labels: ["Review", "Reviewing", "Reviewed", "a pull request"], summary: "review-pr", icon: "pull-request" },
    T3Tool { name: "ci_logs", labels: ["Read", "Reading", "Read", "CI logs"], summary: "ci-logs", icon: "pull-request" },
    T3Tool { name: "ci_rerun", labels: ["Re-run", "Re-running", "Re-ran", "CI"], summary: "ci-rerun", icon: "pull-request" },
    T3Tool { name: "pull_request_merge", labels: ["Merge", "Merging", "Merged", "a pull request"], summary: "merge-pr", icon: "pull-request" },
    T3Tool { name: "t3_background_wait", labels: ["Update", "Updating", "Updated", "background waits"], summary: "background-wait", icon: "t3-code" },
    T3Tool { name: "t3_thread_force_stop", labels: ["Interrupt", "Interrupting", "Requested an interrupt of", "a T3 thread"], summary: "thread-interrupt", icon: "t3-code" },
    T3Tool { name: "preview_act", labels: ["Use", "Using", "Used", "the preview browser"], summary: "browser", icon: "browser" },
    T3Tool { name: "t3_queue", labels: ["Manage", "Managing", "Managed", "queued messages"], summary: "queue-edit", icon: "t3-code" },
    T3Tool { name: "t3_pending_request", labels: ["Handle", "Handling", "Handled", "pending questions"], summary: "question-respond", icon: "t3-code" },
    T3Tool { name: "t3_workflow", labels: ["Use", "Using", "Used", "workflow runs"], summary: "thread-send", icon: "t3-code" },
    T3Tool { name: "t3_submit_output", labels: ["Submit", "Submitting", "Submitted", "the result"], summary: "thread-send", icon: "t3-code" },
    T3Tool { name: "t3_thread_transfer", labels: ["Use", "Using", "Used", "thread transfers"], summary: "thread-fork", icon: "t3-code" },
    T3Tool { name: "t3_thread_group", labels: ["Organize", "Organizing", "Organized", "a thread"], summary: "thread-organize", icon: "t3-code" },
    T3Tool { name: "t3_thread_handoff", labels: ["Ask", "Asking", "Asked", "to move this thread to another environment"], summary: "thread-update", icon: "t3-code" },
    T3Tool { name: "t3_environment_links", labels: ["List", "Listing", "Listed", "linked environments"], summary: "environment-links", icon: "t3-code" },
    T3Tool { name: "t3_environment_link", labels: ["Ask to link", "Asking to link", "Asked to link", "an environment"], summary: "environment-link", icon: "t3-code" },
    T3Tool { name: "t3_environment_unlink", labels: ["Forget", "Forgetting", "Forgot", "a linked environment"], summary: "environment-unlink", icon: "t3-code" },
    T3Tool { name: "t3_theme_read", labels: ["Read", "Reading", "Read", "themes"], summary: "theme-read", icon: "t3-code" },
    T3Tool { name: "t3_theme_set", labels: ["Set", "Setting", "Set", "the theme"], summary: "theme-set", icon: "t3-code" },
    T3Tool { name: "t3_widget_set", labels: ["Set", "Setting", "Set", "a Home Screen widget"], summary: "widget-set", icon: "t3-code" },
    T3Tool { name: "t3_widget_list", labels: ["List", "Listing", "Listed", "Home Screen widgets"], summary: "widget-list", icon: "t3-code" },
    T3Tool { name: "t3_widget_delete", labels: ["Delete", "Deleting", "Deleted", "a Home Screen widget"], summary: "widget-delete", icon: "t3-code" },
    T3Tool { name: "t3_mcp_servers_read", labels: ["List", "Listing", "Listed", "MCP servers"], summary: "mcp-server-list", icon: "t3-code" },
    T3Tool { name: "t3_mcp_server_update", labels: ["Set up", "Setting up", "Set up", "an MCP server"], summary: "mcp-server-update", icon: "t3-code" },
    T3Tool { name: "t3_thread_import", labels: ["Import", "Importing", "Imported", "a thread from another environment"], summary: "thread-create", icon: "t3-code" },
    T3Tool { name: "send_to_user", labels: ["Send", "Sending", "Sent", "a message"], summary: "send-to-user", icon: "t3-code" },
    T3Tool { name: "t3_feedback", labels: ["Write", "Writing", "Wrote", "T3 feedback"], summary: "feedback", icon: "t3-code" },
    T3Tool { name: "tool_search", labels: ["Search", "Searching", "Searched", "T3 tools"], summary: "tool-search", icon: "t3-code" },
];

/// `pull_request_list` given words to look for, and `t3_mcp_server_update` given no server: T3 names
/// these calls apart.
#[rustfmt::skip]
static PULL_REQUEST_SEARCH: T3Tool = T3Tool { name: "pull_request_list", labels: ["Search", "Searching", "Searched", "pull requests"], summary: "search-repo-prs", icon: "pull-request" };
#[rustfmt::skip]
static MCP_SERVER_REMOVE: T3Tool = T3Tool { name: "t3_mcp_server_update", labels: ["Remove", "Removing", "Removed", "an MCP server"], summary: "mcp-server-remove", icon: "t3-code" };

/// `T3_MCP_SERVER_ALIASES`. Codex reads the tools that it calls outside its scripts from a server of
/// their own, "direct".
const SERVERS: [&str; 5] = [
    "t3-code",
    "t3_code",
    "t3code",
    "t3-code-direct",
    "t3_code_direct",
];

fn known(name: &str) -> Option<&'static T3Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// `normalizeT3McpToolLabel`.
fn normalize_label(value: &str) -> &str {
    let trimmed = value.trim_end();
    let lower = trimmed.to_ascii_lowercase();
    for suffix in ["completed", "complete"] {
        if lower.ends_with(suffix) {
            let rest = &trimmed[..trimmed.len() - suffix.len()];
            if rest.ends_with(char::is_whitespace) {
                return rest.trim();
            }
        }
    }
    trimmed.trim()
}

/// `resolveT3McpToolDefinition`: T3's tool under any provider's spelling
/// (`mcp__t3-code__x`, `t3-code.x`, `t3_code:x`, `t3code/x`,
/// `t3-code · x`, `mcp-t3-code_x`, OpenCode's `t3-code-<thread>_x`, `x`).
pub fn t3_tool(value: &str) -> Option<&'static T3Tool> {
    let label = normalize_label(value);
    let lower = label.to_lowercase();
    if lower.starts_with("mcp__") {
        let rest = &label["mcp__".len()..];
        let (server, tool) = rest.split_once("__")?;
        return SERVERS
            .contains(&server.to_lowercase().as_str())
            .then(|| known(tool))
            .flatten();
    }
    for server in SERVERS {
        if let Some(rest) = lower.strip_prefix(server) {
            let rest_original = &label[server.len()..];
            let separated = rest.starts_with(['.', ':', '/']);
            let dotted = rest.trim_start().starts_with('·');
            if separated {
                return known(&rest_original[1..]);
            }
            if dotted {
                let tool = rest_original
                    .trim_start()
                    .trim_start_matches('·')
                    .trim_start();
                return known(tool);
            }
        }
    }
    // `^(?:mcp[-_]{1,2})?t3[-_ ]?code(?:__|[-_.:/ ])(?<tool>.+)$`.
    let candidate = prefixed_tool(label).unwrap_or(label);
    if let Some(tool) = known(candidate) {
        return Some(tool);
    }
    // OpenCode 2: one server per thread, `t3-code-<thread>_<tool>`; the
    // longest known tool ending the label.
    if !lower.starts_with("t3-code-") {
        return None;
    }
    TOOLS
        .iter()
        .filter(|tool| label.ends_with(&format!("_{}", tool.name)))
        .max_by_key(|tool| tool.name.len())
}

/// `resolveT3McpToolDefinition` of one call: a tool that does several things takes the name of the
/// one that `input` asks for.
pub fn t3_call(name: &str, input: &Value) -> Option<&'static T3Tool> {
    let tool = t3_tool(name)?;
    if !matches!(
        tool.name,
        "preview_act"
            | "t3_queue"
            | "t3_pending_request"
            | "t3_thread_transfer"
            | "t3_thread_configure"
            | "schedule_task"
            | "t3_mcp_server_update"
            | "pull_request_list"
    ) {
        return Some(tool);
    }
    let Some(input) = read_input(input) else {
        return Some(tool);
    };
    let action = input.get("action").and_then(Value::as_str);
    let does = match (tool.name, action) {
        ("preview_act", Some(action)) => known(&format!("preview_{action}")),
        ("t3_queue" | "t3_pending_request", Some(action)) => {
            known(&format!("{}_{action}", tool.name))
        }
        ("t3_thread_transfer", Some("fork")) => known("t3_thread_fork"),
        ("t3_thread_transfer", Some("merge_back")) => known("t3_thread_merge_back"),
        ("t3_thread_transfer", Some("status")) => known("t3_thread_transfers"),
        ("t3_thread_configure", _) if !input.contains_key("modelSelection") => {
            known("t3_thread_configuration")
        }
        ("schedule_task", _) if input.contains_key("scheduledTaskId") => {
            known("update_scheduled_task")
        }
        ("t3_mcp_server_update", _) if input.get("server") == Some(&Value::Null) => {
            Some(&MCP_SERVER_REMOVE)
        }
        ("pull_request_list", _) if id(input.get("query")).is_some() => Some(&PULL_REQUEST_SEARCH),
        _ => None,
    };
    Some(does.unwrap_or(tool))
}

/// What T3's tool `tool` hands back under `key` for the chat to show, once the call completed: from
/// the call itself, or from a script of OpenCode's that made it (`extractHtmlRenderRef`,
/// `sentMessageFromToolItem`).
pub fn published<'a>(item: &'a TurnItem, tool: &str, key: &str) -> Option<&'a Value> {
    let output = item.get("output");
    let shown = &output[key];
    if shown.is_null() || item.kind != "dynamic_tool" || item.status != "completed" {
        return None;
    }
    let name = item.str("toolName")?;
    let called = name == "execute" || t3_tool(name).is_some_and(|t3| t3.name == tool);
    (called && output["isError"] != true).then_some(shown)
}

fn prefixed_tool(label: &str) -> Option<&str> {
    let lower = label.to_ascii_lowercase();
    let mut at = 0;
    if let Some(after) = lower.strip_prefix("mcp") {
        let dashes = after.chars().take_while(|c| matches!(c, '-' | '_')).count();
        if (1..=2).contains(&dashes) {
            at = 3 + dashes;
        }
    }
    let rest = lower.get(at..)?.strip_prefix("t3")?;
    let mut at = label.len() - rest.len();
    let rest = match rest.strip_prefix(['-', '_', ' ']) {
        Some(stripped) => {
            at += 1;
            stripped
        }
        None => rest,
    };
    rest.strip_prefix("code")?;
    at += 4;
    let tail = &label[at..];
    let tool = tail
        .strip_prefix("__")
        .or_else(|| tail.strip_prefix(['-', '_', '.', ':', '/', ' ']))?;
    (!tool.is_empty()).then_some(tool)
}

/// `readResult`: an MCP result envelope's data, and whether it failed.
pub fn read_result(value: &Value) -> (Option<Map<String, Value>>, bool) {
    read_result_at(value, 0)
}

fn read_result_at(value: &Value, depth: usize) -> (Option<Map<String, Value>>, bool) {
    if depth > 4 {
        return (None, false);
    }
    match value {
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(parsed) => read_result_at(&parsed, depth + 1),
            Err(_) => (None, false),
        },
        Value::Array(blocks) => {
            let mut data = None;
            let mut failed = false;
            for block in blocks {
                let text = if block["text"].is_null() {
                    &block["content"]["text"]
                } else {
                    &block["text"]
                };
                let inner = if text["text"].is_null() {
                    text
                } else {
                    &text["text"]
                };
                let (result, block_failed) = read_result_at(inner, depth + 1);
                if data.is_none() {
                    data = result;
                }
                failed |= block_failed;
            }
            (data, failed)
        }
        Value::Object(record) => {
            let failed = record.get("isError") == Some(&Value::Bool(true))
                || record.get("is_error") == Some(&Value::Bool(true))
                || record
                    .get("_tag")
                    .and_then(Value::as_str)
                    .is_some_and(|tag| tag.ends_with("Error") || tag.ends_with("Failure"))
                || record.get("error").is_some_and(|e| !e.is_null());
            match record
                .get("structuredContent")
                .or_else(|| record.get("content"))
            {
                Some(content) => {
                    let (data, inner) = read_result_at(content, depth + 1);
                    (data, failed || inner)
                }
                None => (Some(record.clone()), failed),
            }
        }
        _ => (None, false),
    }
}

/// `readInput`: a call's arguments; Cursor keeps them in its MCP envelope.
pub fn read_input(value: &Value) -> Option<Map<String, Value>> {
    let input = read_result(value).0?;
    if input.get("toolName").is_some_and(Value::is_string) {
        return input.get("args").and_then(Value::as_object).cloned();
    }
    Some(input)
}

/// `t3ToolResultIndicatesFailure`.
pub fn t3_result_failed(output: &Value) -> bool {
    read_result(output).1
}

/// The PR number of a pull or merge request URL (`parseChangeRequestUrl`'s
/// `/pull/N`, `/pulls/N`, `/-/merge_requests/N`, `/pull-requests/N`,
/// `/pullrequest/N`).
pub fn pull_request_number(url: &str) -> Option<u64> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return None;
    }
    let path = url.split(['?', '#']).next()?;
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    segments.windows(2).find_map(|pair| {
        matches!(
            pair[0],
            "pull" | "pulls" | "merge_requests" | "pull-requests" | "pullrequest"
        )
        .then(|| pair[1].parse().ok())
        .flatten()
        .filter(|n| *n > 0)
    })
}

/// `resolveT3McpToolPresentation`'s `displayName`: the tense follows the
/// status; a pull request action names its PR.
pub fn t3_label(tool: &T3Tool, status: &str, input: &Value) -> String {
    let [action, running, completed, detail] = tool.labels;
    let verb = match status {
        "inProgress" => running.to_owned(),
        "completed" => completed.to_owned(),
        "failed" => format!("Failed to {}", action.to_lowercase()),
        "declined" => format!("Declined to {}", action.to_lowercase()),
        "stopped" => format!("Stopped {}", running.to_lowercase()),
        _ => running.to_owned(),
    };
    let pr_action = matches!(
        tool.summary,
        "link-pr" | "unlink-pr" | "watch-pr" | "unwatch-pr"
    );
    let args = read_input(input).unwrap_or_default();
    let number = args
        .get("url")
        .and_then(Value::as_str)
        .and_then(pull_request_number)
        .or_else(|| {
            args.get("number")
                .and_then(Value::as_u64)
                .filter(|n| *n > 0)
        });
    match number.filter(|_| pr_action) {
        Some(number) => format!("{verb} PR #{number}"),
        None => format!("{verb} {detail}"),
    }
}

/// `t3ToolOutcomeLabel`: what a completed call did instead of what its name says, such as a pull
/// request that waits to merge.
pub fn t3_outcome(tool: &T3Tool, input: &Value, output: &Value) -> Option<String> {
    let of_a_list = matches!(tool.summary, "write-pr-guides" | "ci-rerun");
    if !of_a_list && !matches!(tool.summary, "create-pr" | "merge-pr") {
        return None;
    }
    let result = read_result(output).0.unwrap_or_default();
    let list = |key: &str| result.get(key).and_then(Value::as_array);
    let otherwise = match tool.summary {
        "create-pr" => result.get("created") == Some(&Value::Bool(false)),
        "merge-pr" => waits_to_merge(&read_input(input).unwrap_or_default(), &result),
        "write-pr-guides" => {
            list("guides").is_some_and(|guides| guides.iter().any(|g| g["outcome"] == "failed"))
        }
        _ => list("checks").is_some_and(|checks| {
            checks.is_empty() || checks.iter().any(|check| check["rerun"] != true)
        }),
    };
    otherwise.then(|| {
        let call = SummaryCall {
            input: input.clone(),
            output: output.clone(),
            outcome: "completed",
        };
        summarize_t3_calls(tool.summary, &[call]).0
    })
}

/// Whether a call of `pull_request_merge` left its pull request waiting for its checks.
fn waits_to_merge(input: &Map<String, Value>, output: &Map<String, Value>) -> bool {
    match output.get("state") {
        Some(state) => state != "merged",
        None => input.get("auto") == Some(&Value::Bool(true)),
    }
}

/// `ToolActivityAction`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Command,
    Read,
    FileChange,
    Search,
    Other,
}

/// `toolNameToken`: server-prefixed names are never local reads or searches.
fn tool_token(value: Option<&str>) -> Option<String> {
    let trimmed = value.map(str::trim).filter(|v| !v.is_empty())?;
    if trimmed.contains("__") || trimmed.contains(['.', '/']) {
        return None;
    }
    Some(
        trimmed
            .chars()
            .filter(|c| !matches!(c, '_' | '-') && !c.is_whitespace())
            .collect::<String>()
            .to_lowercase(),
    )
}

/// `classifyToolActivity`.
pub fn classify(
    item_type: Option<&str>,
    request_kind: Option<&str>,
    kind: Option<&str>,
    tool_name: Option<&str>,
) -> Activity {
    let request_kind = request_kind.map(|k| k.trim().to_lowercase());
    let kind = kind.map(|k| k.trim().to_lowercase());
    let (request_kind, kind) = (request_kind.as_deref(), kind.as_deref());
    let tool = tool_token(tool_name);
    let tool = tool.as_deref();
    match item_type {
        Some("command_execution") => return Activity::Command,
        Some("image_view") => return Activity::Read,
        Some("file_change") => return Activity::FileChange,
        Some("web_search") => return Activity::Search,
        _ => {}
    }
    if request_kind == Some("command") || kind == Some("execute") {
        Activity::Command
    } else if request_kind == Some("file-change")
        || matches!(kind, Some("edit" | "move" | "delete" | "write"))
    {
        Activity::FileChange
    } else if kind == Some("search") || matches!(tool, Some("find" | "grep" | "glob" | "rg" | "ls"))
    {
        Activity::Search
    } else if request_kind == Some("file-read") || kind == Some("read") {
        Activity::Read
    } else if matches!(tool, Some("terminal" | "bash" | "shell")) {
        Activity::Command
    } else if matches!(tool, Some("read" | "readfile")) {
        Activity::Read
    } else {
        Activity::Other
    }
}

/// `isJavaScriptReplTool`.
pub fn is_js_repl(tool_name: Option<&str>) -> bool {
    matches!(tool_name, Some("js" | "cua_repl.js" | "node_repl.js"))
}

fn trimmed(value: &Value) -> Option<&str> {
    value.as_str().map(str::trim).filter(|v| !v.is_empty())
}

/// `dynamicToolSurface`: computer use, before any result says so.
pub fn dynamic_tool_surface(tool_name: Option<&str>, input: &Value) -> Option<&'static str> {
    if tool_name == Some("cua_repl.js") {
        return Some("computer");
    }
    let code = input["code"].as_str()?;
    let sky = code.match_indices("sky").any(|(at, _)| {
        let before = code[..at].chars().next_back();
        let word_start = !before.is_some_and(|c| c.is_alphanumeric() || c == '_');
        word_start && code[at + 3..].trim_start().starts_with('.')
    });
    (is_js_repl(tool_name) && (sky || code.contains("\"@oai/sky\"") || code.contains("'@oai/sky'")))
        .then_some("computer")
}

/// `dynamicToolTitle`: a REPL's title, or the skill a Claude `Skill` loads.
pub fn dynamic_tool_title(
    tool_name: Option<&str>,
    input: &Value,
    retained: Option<&str>,
) -> Option<String> {
    if is_js_repl(tool_name) {
        let title = retained.map(str::trim).filter(|t| {
            !t.is_empty()
                && !t.eq_ignore_ascii_case("js")
                && !tool_name.is_some_and(|n| t.eq_ignore_ascii_case(n))
        });
        return Some(
            trimmed(&input["title"])
                .or(title)
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    if dynamic_tool_surface(tool_name, input) == Some("computer") {
                        "Computer use".into()
                    } else {
                        "Run JavaScript".into()
                    }
                }),
        );
    }
    claude_skill(tool_name, input).map(|(name, _)| format!("Skill: {name}"))
}

/// `claudeSkillInvocation`: the skill a Claude `Skill` call loads, and its
/// arguments.
pub fn claude_skill<'a>(
    tool_name: Option<&str>,
    input: &'a Value,
) -> Option<(&'a str, Option<&'a str>)> {
    if tool_name != Some("Skill") {
        return None;
    }
    Some((trimmed(&input["skill"])?, trimmed(&input["args"])))
}

const PATH_KEYS: [&str; 8] = [
    "path",
    "filePath",
    "file_path",
    "relativePath",
    "filename",
    "fileName",
    "newPath",
    "oldPath",
];

/// `collectToolFilePaths`: structured paths, never file bodies; at most 8.
pub fn collect_file_paths(value: &Value) -> Vec<String> {
    fn walk(value: &Value, paths: &mut Vec<String>, depth: usize) {
        if depth > 4 || paths.len() >= 8 {
            return;
        }
        if let Some(list) = value.as_array() {
            for entry in list {
                walk(entry, paths, depth + 1);
                if paths.len() >= 8 {
                    return;
                }
            }
            return;
        }
        let Some(record) = value.as_object() else {
            return;
        };
        for key in PATH_KEYS {
            if let Some(path) = record.get(key).and_then(trimmed)
                && !paths.iter().any(|p| p == path)
            {
                paths.push(path.to_owned());
                if paths.len() >= 8 {
                    return;
                }
            }
        }
        for nested in [
            "locations",
            "item",
            "input",
            "result",
            "rawInput",
            "data",
            "changes",
        ] {
            if let Some(value) = record.get(nested) {
                walk(value, paths, depth + 1);
                if paths.len() >= 8 {
                    return;
                }
            }
        }
    }
    let mut paths = Vec::new();
    walk(value, &mut paths, 0);
    paths
}

fn first_string<'a>(record: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| trimmed(&record[*key]))
}

/// `formatSearchToolLabel`: "Searched files *.{ts,tsx} in pluto".
pub fn search_label(data: &Value) -> Option<String> {
    let has_keys = |v: &Value| v.as_object().is_some_and(|o| !o.is_empty());
    let input = [&data["rawInput"], &data["input"], &data["item"]["input"]]
        .into_iter()
        .find(|v| has_keys(v))
        .unwrap_or(data);
    let query = first_string(
        input,
        &["pattern", "query", "searchTerm", "regex", "grep", "needle"],
    );
    let glob = first_string(
        input,
        &[
            "glob",
            "globPattern",
            "glob_pattern",
            "include",
            "filePattern",
            "file_pattern",
        ],
    );
    let target = first_string(
        input,
        &[
            "path",
            "target_directory",
            "targetDirectory",
            "directory",
            "cwd",
            "root",
        ],
    )
    .and_then(|t| t.split(['/', '\\']).rfind(|p| !p.is_empty() && *p != "."));
    Some(match (query, glob, target) {
        (Some(q), _, Some(t)) => format!("Searched {q} in {t}"),
        (None, Some(g), Some(t)) => format!("Searched files {g} in {t}"),
        (None, Some(g), None) => format!("Searched files {g}"),
        (Some(q), _, None) => format!("Searched {q}"),
        (None, None, Some(t)) => format!("Searched in {t}"),
        (None, None, None) => return None,
    })
}

/// `formatReadToolLabel`: the verb and the path, never the path alone.
pub fn read_label(path: &str, extra: usize) -> String {
    let suffix = if extra > 0 {
        format!(" +{extra} more")
    } else {
        String::new()
    };
    match path.trim() {
        "" => format!("Read file{suffix}"),
        path => format!("Read {path}{suffix}"),
    }
}

/// `T3ToolSummaryCall`: `outcome` is `completed`, `failed` or `unfinished`.
pub struct SummaryCall {
    pub input: Value,
    pub output: Value,
    pub outcome: &'static str,
}

fn id(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .map(str::to_owned)
}

/// `countEntities`: distinct known ids, plus every unknown one.
fn count_entities(ids: &[Option<String>]) -> usize {
    let known: std::collections::HashSet<&String> = ids.iter().flatten().collect();
    known.len() + ids.iter().filter(|i| i.is_none()).count()
}

fn quantity(count: usize, noun: &str, plural: Option<&str>) -> String {
    if count == 1 {
        format!("{count} {noun}")
    } else {
        format!(
            "{count} {}",
            plural.map_or_else(|| format!("{noun}s"), str::to_owned)
        )
    }
}

/// `summarizeT3ToolCalls`: a T3 group's label, counting what succeeded
/// apart from failed or unfinished calls, and how many failed.
pub fn summarize_t3_calls(action: &str, calls: &[SummaryCall]) -> (String, usize) {
    struct Call {
        input: Map<String, Value>,
        output: Map<String, Value>,
        outcome: &'static str,
    }
    let results: Vec<Call> = calls
        .iter()
        .map(|call| {
            let (output, failed) = read_result(&call.output);
            Call {
                input: read_input(&call.input).unwrap_or_default(),
                output: output.unwrap_or_default(),
                outcome: if failed { "failed" } else { call.outcome },
            }
        })
        .collect();
    let completed: Vec<&Call> = results
        .iter()
        .filter(|c| c.outcome == "completed")
        .collect();
    let mut failed_count = results.iter().filter(|c| c.outcome == "failed").count();
    let selected: Vec<&Call> = if completed.is_empty() {
        results.iter().collect()
    } else {
        completed.clone()
    };
    let times = quantity(selected.len(), "time", None);
    let any_completed = !completed.is_empty();
    let phrase = |past: &str, infinitive: &str, object: &str| {
        if any_completed {
            format!("{past} {object}")
        } else {
            format!("Tried to {infinitive} {object}")
        }
    };
    let entity_ids = |key: &str| -> Vec<Option<String>> {
        selected
            .iter()
            .map(|c| id(c.output.get(key)).or_else(|| id(c.input.get(key))))
            .collect()
    };
    let counted = |key: &str, noun: &str, plural: Option<&str>| {
        quantity(count_entities(&entity_ids(key)), noun, plural)
    };
    let project_ids: Vec<Option<String>> = selected
        .iter()
        .map(|c| {
            id(c.output.get("id"))
                .or_else(|| id(c.output.get("projectId")))
                .or_else(|| id(c.input.get("projectId")))
        })
        .collect();
    let thread_ids: Vec<Option<String>> = selected
        .iter()
        .map(|c| {
            id(c.output.get("threadId"))
                .or_else(|| id(c.output.get("thread").and_then(|t| t.get("threadId"))))
                .or_else(|| id(c.input.get("threadId")))
        })
        .collect();
    let targets_known = thread_ids.iter().all(Option::is_some);
    let distinct_threads = thread_ids
        .iter()
        .collect::<std::collections::HashSet<_>>()
        .len();
    let threads = |ids: &[Option<String>]| quantity(count_entities(ids), "thread", None);
    let each = |past: &str, infinitive: &str, noun: &str| {
        phrase(past, infinitive, &quantity(selected.len(), noun, None))
    };
    let again = |past: &str, infinitive: &str, object: &str| {
        phrase(past, infinitive, &format!("{object} {times}"))
    };
    // `pullRequestCount`: a call names one pull request, or says how many it found; a result too
    // long to keep lost its count.
    let pull_requests = |past: &str, infinitive: &str, key: &str| {
        let named =
            |call: &Call| call.input.contains_key("url") || call.input.contains_key("number");
        let count = selected.iter().map(|call| match call.output.get(key) {
            Some(Value::Number(count)) => count.as_u64(),
            _ => named(call).then_some(1),
        });
        let count: Option<u64> = count.sum();
        let object = count.map_or("pull requests".to_owned(), |count| {
            quantity(
                usize::try_from(count).unwrap_or(usize::MAX),
                "pull request",
                None,
            )
        });
        phrase(past, infinitive, &object)
    };
    // One server per environment and project: the same name elsewhere is another.
    let mcp_servers = || {
        let ids: Vec<Option<String>> = selected
            .iter()
            .map(|call| {
                let part = |key: &str| id(call.input.get(key)).unwrap_or_default();
                id(call.input.get("name"))
                    .map(|name| format!("{}\n{}\n{name}", part("environmentId"), part("projectId")))
            })
            .collect();
        quantity(count_entities(&ids), "MCP server", None)
    };
    let label = match action {
        "thread-send" => {
            let messages = count_entities(
                &selected
                    .iter()
                    .map(|c| id(c.output.get("messageId")))
                    .collect::<Vec<_>>(),
            );
            let object = if !targets_known {
                quantity(messages, "message", None)
            } else if messages == distinct_threads && messages > 1 {
                format!("messages to {}", quantity(distinct_threads, "thread", None))
            } else {
                format!(
                    "{} to {}",
                    quantity(messages, "message", None),
                    quantity(distinct_threads, "thread", None)
                )
            };
            phrase("Sent", "send", &object)
        }
        "thread-create" => {
            let mut created: Vec<String> = Vec::new();
            let known = any_completed
                && completed.iter().all(|call| {
                    let list = match call.output.get("threads").and_then(Value::as_array) {
                        Some(list) => list.clone(),
                        None => vec![Value::Object(call.output.clone())],
                    };
                    list.iter().all(|thread| {
                        if thread["status"] == "rolled_back" {
                            return true;
                        }
                        match id(thread.get("threadId")) {
                            Some(thread_id) => {
                                created.push(thread_id);
                                true
                            }
                            None => false,
                        }
                    })
                });
            if known {
                created.sort();
                created.dedup();
                format!("Created {}", quantity(created.len(), "thread", None))
            } else {
                format!("Requested thread creation {times}")
            }
        }
        "delegate" => phrase("Delegated", "delegate", &counted("taskId", "task", None)),
        "thread-read" | "thread-wait" => {
            let targets = if targets_known {
                quantity(distinct_threads, "thread", None)
            } else {
                format!("threads {times}")
            };
            if action == "thread-read" {
                phrase("Read", "read", &targets)
            } else {
                phrase("Waited on", "wait on", &targets)
            }
        }
        "thread-list" => phrase("Listed", "list", &format!("threads {times}")),
        "thread-interrupt" => phrase(
            "Requested interrupts for",
            "interrupt",
            &threads(&thread_ids),
        ),
        "workflow-stop" => phrase(
            "Requested stops for",
            "stop",
            &counted("subagentId", "workflow", None),
        ),
        "task-status" => phrase("Checked", "check", &format!("task status {times}")),
        "task-cancel" => phrase(
            "Requested cancellation of",
            "cancel",
            &counted("taskId", "task", None),
        ),
        "schedule-create" => phrase(
            "Scheduled",
            "schedule",
            &counted("scheduledTaskId", "task", None),
        ),
        "schedule-list" => phrase("Listed", "list", &format!("scheduled tasks {times}")),
        "schedule-update" => phrase(
            "Updated",
            "update",
            &counted("scheduledTaskId", "scheduled task", None),
        ),
        "schedule-delete" => phrase(
            "Requested deletion of",
            "delete",
            &counted("scheduledTaskId", "scheduled task", None),
        ),
        "schedule-run" => phrase(
            "Requested",
            "request",
            &quantity(selected.len(), "scheduled task run", None),
        ),
        "thread-configuration" => {
            phrase("Checked", "check", &format!("thread configuration {times}"))
        }
        "thread-configure" => phrase("Set", "set", &format!("thread model {times}")),
        "thread-fork" => phrase(
            "Requested",
            "request",
            &quantity(selected.len(), "thread fork", None),
        ),
        "thread-merge" => phrase(
            "Requested",
            "request",
            &quantity(selected.len(), "context merge", None),
        ),
        "thread-search" => phrase("Searched", "search", &format!("threads {times}")),
        "thread-transfers" => phrase("Checked", "check", &format!("thread transfers {times}")),
        "thread-organize" => phrase("Organized", "organize", &format!("threads {times}")),
        "thread-update" => phrase("Updated", "update", &threads(&thread_ids)),
        "queue-list" => phrase("Listed", "list", &format!("queued messages {times}")),
        "queue-read" => phrase(
            "Read",
            "read",
            &counted("queuedRunId", "queued message", None),
        ),
        "queue-edit" => phrase(
            "Edited",
            "edit",
            &counted("queuedRunId", "queued message", None),
        ),
        "queue-cancel" => phrase(
            "Requested cancellation of",
            "cancel",
            &counted("queuedRunId", "queued run", None),
        ),
        "queue-reorder" => phrase(
            "Reordered",
            "reorder",
            &counted("queuedRunId", "queued run", None),
        ),
        "queue-steer" => phrase(
            "Requested steering with",
            "steer with",
            &counted("queuedRunId", "queued message", None),
        ),
        "question-list" => phrase("Listed", "list", &format!("pending questions {times}")),
        "question-read" => phrase(
            "Read",
            "read",
            &counted("requestId", "pending question request", None),
        ),
        "question-respond" => phrase(
            "Answered",
            "answer",
            &counted("requestId", "pending question request", None),
        ),
        "secret-request" => phrase(
            "Asked for",
            "ask for",
            &quantity(selected.len(), "secret", None),
        ),
        "worktree-handoff" => phrase(
            "Handed off to",
            "hand off to",
            &counted("worktreePath", "worktree", None),
        ),
        "worktree-list" => phrase("Listed", "list", &format!("workspace branches {times}")),
        "worktree-status" => phrase("Checked", "check", &format!("worktree status {times}")),
        "project-list" => phrase("Listed", "list", &format!("projects {times}")),
        "project-read" => phrase(
            "Read",
            "read",
            &quantity(count_entities(&project_ids), "project", None),
        ),
        "project-create" => phrase(
            "Registered",
            "register",
            &quantity(count_entities(&project_ids), "project", None),
        ),
        "project-update" => phrase(
            "Updated",
            "update",
            &quantity(count_entities(&project_ids), "project", None),
        ),
        "project-delete" => phrase(
            "Deleted",
            "delete",
            &quantity(count_entities(&project_ids), "project", None),
        ),
        "project-clone" => phrase(
            "Cloned",
            "clone",
            &counted("cwd", "repository", Some("repositories")),
        ),
        "environment-read" => phrase(
            "Checked",
            "check",
            &format!("environment preferences {times}"),
        ),
        "environment-update" => phrase(
            "Updated",
            "update",
            &format!("environment preferences {times}"),
        ),
        "attachment-prepare" => phrase(
            "Prepared",
            "prepare",
            &counted("attachmentId", "attachment upload", None),
        ),
        "attachment-discard" => phrase(
            "Discarded",
            "discard",
            &counted("attachmentId", "pending attachment", None),
        ),
        "attachment-send" => {
            // A message can hold several attachments: retries count once,
            // by message.
            let mut messages: Vec<(String, &Call)> = Vec::new();
            for (index, call) in selected.iter().enumerate() {
                let key =
                    id(call.output.get("messageId")).unwrap_or_else(|| format!("call-{index}"));
                match messages.iter_mut().find(|(k, _)| *k == key) {
                    Some(entry) => entry.1 = call,
                    None => messages.push((key, call)),
                }
            }
            let attachments = |call: &Call| {
                call.input
                    .get("attachments")
                    .and_then(Value::as_array)
                    .map(Vec::len)
            };
            let count: usize = messages.iter().filter_map(|(_, c)| attachments(c)).sum();
            let known = messages
                .iter()
                .all(|(_, c)| attachments(c).is_some_and(|n| n > 0));
            let targets = if targets_known {
                format!(" to {}", quantity(distinct_threads, "thread", None))
            } else {
                String::new()
            };
            phrase(
                "Sent",
                "send",
                &if known {
                    format!("{}{targets}", quantity(count, "attachment", None))
                } else {
                    format!("attachments{targets} {times}")
                },
            )
        }
        "link-pr" => pull_requests("Linked", "link", "linkedCount"),
        "unlink-pr" => pull_requests("Unlinked", "unlink", "unlinkedCount"),
        "read-pr" => each("Read", "read", "pull request"),
        "list-repo-prs" => again("Listed", "list", "pull requests"),
        "search-repo-prs" => again("Searched", "search", "pull requests"),
        "update-pr" => each("Updated", "update", "pull request"),
        "respond-pr" => again("Responded", "respond", "on pull requests"),
        "review-pr" => each("Reviewed", "review", "pull request"),
        "create-pr" => {
            let found = |c: &&&Call| c.output.get("created") == Some(&Value::Bool(false));
            let found = completed.iter().filter(found).count();
            let opened = selected.len() - found;
            match (opened, found) {
                (_, 0) => each("Opened", "open", "pull request"),
                (0, _) => format!("Found {}", quantity(found, "open pull request", None)),
                _ => format!(
                    "Opened {}, found {found} open",
                    quantity(opened, "pull request", None)
                ),
            }
        }
        "merge-pr" => {
            let waits = |c: &&&Call| waits_to_merge(&c.input, &c.output);
            let queued = completed.iter().filter(waits).count();
            let merged = selected.len() - queued;
            match (merged, queued) {
                (_, 0) => each("Merged", "merge", "pull request"),
                (0, _) => format!("Queued {} to merge", quantity(queued, "pull request", None)),
                _ => format!(
                    "Merged {}, queued {queued}",
                    quantity(merged, "pull request", None)
                ),
            }
        }
        "ci-logs" => again("Read", "read", "CI logs"),
        "ci-rerun" => {
            // A host can refuse a check, such as one outside its CI.
            let checks = |c: &&&Call| c.output.get("checks").and_then(Value::as_array).cloned();
            let lists: Vec<Vec<Value>> = completed.iter().filter_map(|c| checks(&c)).collect();
            let all = lists.iter().map(Vec::len).sum::<usize>();
            let rerun = lists
                .iter()
                .flatten()
                .filter(|c| c["rerun"] == true)
                .count();
            let refused = all - rerun;
            failed_count += refused;
            match (rerun, refused) {
                (0, 0) if lists.is_empty() => again("Re-ran", "re-run", "CI"),
                (0, 0) => "Found no failed checks to re-run".to_owned(),
                (0, _) => format!("Could not re-run {}", quantity(refused, "check", None)),
                (_, 0) => format!("Re-ran {}", quantity(rerun, "check", None)),
                _ => format!(
                    "Re-ran {}, {refused} refused",
                    quantity(rerun, "check", None)
                ),
            }
        }
        "list-issues" => again("Listed", "list", "issues"),
        "read-issue" => each("Read", "read", "issue"),
        "create-issue" => each("Filed", "file", "issue"),
        "comment-issue" => each("Commented on", "comment on", "issue"),
        "set-issue-state" => each("Changed the state of", "change the state of", "issue"),
        "link-issue" => each("Linked", "link", "issue"),
        "unlink-issue" => each("Unlinked", "unlink", "issue"),
        "list-thread-issues" if selected.len() == 1 => phrase("Checked", "check", "linked issues"),
        "list-thread-issues" => again("Checked", "check", "linked issues"),
        "watch-pr" => phrase(
            "Watching",
            "watch",
            &quantity(selected.len(), "pull request", None),
        ),
        "unwatch-pr" => phrase(
            "Stopped watching",
            "stop watching",
            &quantity(selected.len(), "pull request", None),
        ),
        "list-prs" => phrase(
            "Checked",
            "check",
            &if selected.len() == 1 {
                "linked pull requests".to_owned()
            } else {
                format!("linked pull requests {times}")
            },
        ),
        "write-pr-guides" => {
            // One call writes many guides and reports a refusal per guide.
            let outcomes: Vec<Option<&str>> = selected
                .iter()
                .flat_map(|c| {
                    c.output
                        .get("guides")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|g| g["outcome"].as_str())
                })
                .collect();
            let started = outcomes.iter().filter(|o| **o != Some("failed")).count();
            let failed = outcomes.len() - started;
            failed_count += failed;
            if !outcomes.is_empty() && started == 0 {
                format!("Could not start {}", quantity(failed, "review guide", None))
            } else {
                phrase(
                    "Started",
                    "start",
                    &if outcomes.is_empty() {
                        format!("review guides {times}")
                    } else if failed > 0 {
                        format!(
                            "{}, {failed} failed",
                            quantity(started, "review guide", None)
                        )
                    } else {
                        quantity(started, "review guide", None)
                    },
                )
            }
        }
        "read-pr-guide" => phrase(
            "Read",
            "read",
            &quantity(selected.len(), "review guide", None),
        ),
        "browser" => phrase("Used", "use", &format!("browser {times}")),
        "device" => phrase("Used", "use", &format!("device controls {times}")),
        "html-preview" => phrase(
            "Previewed",
            "preview",
            &quantity(selected.len(), "HTML page", None),
        ),
        "html-render" => phrase(
            "Rendered",
            "render",
            &quantity(selected.len(), "HTML page", None),
        ),
        "capabilities" => phrase(
            "Checked",
            "check",
            &format!("orchestration capabilities {times}"),
        ),
        "memory-save" => phrase(
            "Saved",
            "save",
            &quantity(selected.len(), "memory", Some("memories")),
        ),
        "memory-update" => phrase(
            "Updated",
            "update",
            &quantity(selected.len(), "memory", Some("memories")),
        ),
        "memory-delete" => phrase(
            "Deleted",
            "delete",
            &quantity(selected.len(), "memory", Some("memories")),
        ),
        "code-run" => phrase("Ran", "run", &format!("Python {times}")),
        "send-to-user" => each("Sent", "send", "message"),
        "feedback" => each("Wrote", "write", "T3 feedback report"),
        "tool-search" => again("Searched", "search", "T3 tools"),
        "background-wait" => again("Updated", "update", "background waits"),
        "theme-read" => again("Checked", "check", "themes"),
        "theme-set" => again("Set", "set", "the theme"),
        "widget-list" => again("Listed", "list", "Home Screen widgets"),
        "widget-set" | "widget-delete" => {
            let widgets = match selected.len() {
                1 => "a Home Screen widget",
                _ => "Home Screen widgets",
            };
            match action {
                "widget-set" => again("Set", "set", widgets),
                _ => again("Deleted", "delete", widgets),
            }
        }
        "mcp-server-list" => again("Checked", "check", "MCP servers"),
        "mcp-server-update" => phrase("Set up", "set up", &mcp_servers()),
        "mcp-server-remove" => phrase("Removed", "remove", &mcp_servers()),
        "environment-links" => again("Listed", "list", "linked environments"),
        "environment-link" => each("Asked to link", "ask to link", "environment"),
        "environment-unlink" => phrase(
            "Forgot",
            "forget",
            &counted("environmentId", "linked environment", None),
        ),
        _ => phrase("Used", "use", &format!("tools {times}")),
    };
    (label, failed_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_t3_tools_under_every_spelling() {
        for name in [
            "mcp__t3-code__delegate_task",
            "t3-code.delegate_task",
            "t3_code:delegate_task",
            "t3code/delegate_task",
            "t3-code · delegate_task",
            "mcp-t3-code_delegate_task",
            "t3-code-thread_1_delegate_task",
            "delegate_task",
            "delegate_task completed",
        ] {
            assert_eq!(
                t3_tool(name).map(|t| t.name),
                Some("delegate_task"),
                "{name}"
            );
        }
        assert!(t3_tool("mcp__github__delegate_task").is_none());
        assert!(t3_tool("read_file").is_none());
        assert_eq!(TOOLS.len(), 132);
    }

    #[test]
    fn labels_follow_the_status_and_name_the_pull_request() {
        let link = t3_tool("link_pull_request").unwrap();
        let input = json!({"url": "https://github.com/a/b/pull/12"});
        assert_eq!(t3_label(link, "completed", &input), "Linked PR #12");
        assert_eq!(
            t3_label(link, "failed", &json!({})),
            "Failed to link a pull request"
        );
        let delegate = t3_tool("delegate_task").unwrap();
        assert_eq!(
            t3_label(delegate, "inProgress", &json!({})),
            "Delegating a child task"
        );
        assert_eq!(
            t3_label(t3_tool("code_run").unwrap(), "completed", &json!({})),
            "Ran Python"
        );
        assert!(t3_result_failed(
            &json!({"content": [{"type": "text", "text": "{\"error\": \"no\"}"}]})
        ));
        assert!(!t3_result_failed(
            &json!({"content": [{"type": "text", "text": "ok"}]})
        ));
    }

    /// Every tool that T3 v0.1.17 gives its agents (`T3_MCP_TOOL_DEFINITIONS`), beside those of the
    /// servers before it: none shows as `mcp__t3-code__ci_logs`.
    #[test]
    fn every_tool_of_the_server_has_a_name() {
        let nameless: Vec<&str> = [
            "ci_logs",
            "ci_rerun",
            "comment_on_issue",
            "create_issue",
            "link_issue",
            "link_pull_requests",
            "list_issues",
            "list_thread_issues",
            "preview_act",
            "pull_request_create",
            "pull_request_list",
            "pull_request_merge",
            "pull_request_read",
            "pull_request_respond",
            "pull_request_review",
            "pull_request_update",
            "read_issue",
            "send_to_user",
            "set_issue_state",
            "t3_background_wait",
            "t3_environment_link",
            "t3_environment_links",
            "t3_environment_unlink",
            "t3_feedback",
            "t3_mcp_server_update",
            "t3_mcp_servers_read",
            "t3_pending_request",
            "t3_queue",
            "t3_submit_output",
            "t3_theme_read",
            "t3_theme_set",
            "t3_thread_force_stop",
            "t3_thread_group",
            "t3_thread_handoff",
            "t3_thread_import",
            "t3_thread_transfer",
            "t3_widget_delete",
            "t3_widget_list",
            "t3_widget_set",
            "t3_workflow",
            "tool_search",
            "unlink_issue",
            "unlink_pull_requests",
        ]
        .into_iter()
        .filter(|name| t3_tool(&format!("mcp__t3-code__{name}")).is_none())
        .collect();
        assert!(
            nameless.is_empty(),
            "{} without a name: {nameless:?}",
            nameless.len()
        );
    }

    /// A group of any of them says what they did, not "Used tools 2 times".
    #[test]
    fn every_tool_has_words_for_a_group() {
        let calls = [(); 2].map(|()| SummaryCall {
            input: json!({}),
            output: json!({}),
            outcome: "completed",
        });
        let wordless =
            |tool: &&T3Tool| summarize_t3_calls(tool.summary, &calls).0 == "Used tools 2 times";
        let wordless: Vec<&str> = TOOLS
            .iter()
            .filter(wordless)
            .map(|tool| tool.name)
            .collect();
        assert!(wordless.is_empty(), "{wordless:?}");
    }

    #[test]
    fn summarizes_t3_calls_by_effect() {
        let call = |input: Value, output: Value, outcome| SummaryCall {
            input,
            output,
            outcome,
        };
        let sends = [
            call(
                json!({"threadId": "a"}),
                json!({"messageId": "m1"}),
                "completed",
            ),
            call(
                json!({"threadId": "b"}),
                json!({"messageId": "m2"}),
                "completed",
            ),
        ];
        assert_eq!(
            summarize_t3_calls("thread-send", &sends).0,
            "Sent messages to 2 threads"
        );
        let failed = [call(json!({}), json!({"isError": true}), "completed")];
        assert_eq!(
            summarize_t3_calls("delegate", &failed),
            ("Tried to delegate 1 task".into(), 1)
        );
        let created = [call(
            json!({}),
            json!({"threads": [{"threadId": "x"}, {"threadId": "y"}]}),
            "completed",
        )];
        assert_eq!(
            summarize_t3_calls("thread-create", &created).0,
            "Created 2 threads"
        );
        let memories = [
            call(json!({}), json!({}), "completed"),
            call(json!({}), json!({}), "completed"),
        ];
        assert_eq!(
            summarize_t3_calls("memory-save", &memories).0,
            "Saved 2 memories"
        );
    }

    #[test]
    fn classifies_and_names_tool_calls() {
        assert_eq!(classify(None, None, None, Some("Grep")), Activity::Search);
        assert_eq!(
            classify(None, None, None, Some("github.read_file")),
            Activity::Other
        );
        assert_eq!(classify(None, None, None, Some("Read")), Activity::Read);
        assert_eq!(
            classify(None, None, Some("execute"), None),
            Activity::Command
        );
        let search = json!({"input": {"pattern": "fn main", "path": "/src/pluto/"}});
        assert_eq!(
            search_label(&search).as_deref(),
            Some("Searched fn main in pluto")
        );
        assert_eq!(read_label("", 2), "Read file +2 more");
        assert_eq!(
            collect_file_paths(&json!({"input": {"file_path": "/a.rs", "content": "x"}})),
            ["/a.rs"]
        );
        assert_eq!(
            dynamic_tool_title(
                Some("js"),
                &json!({"code": "await sky.click()"}),
                Some("js")
            )
            .as_deref(),
            Some("Computer use")
        );
        assert_eq!(
            dynamic_tool_title(Some("Skill"), &json!({"skill": "review"}), None).as_deref(),
            Some("Skill: review")
        );
    }
}
