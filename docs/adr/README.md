# Architecture decision records

An ADR records one decision: its context, the decision, the alternatives rejected and the
consequences. Once accepted, only its status changes, and its links are repointed when their target
moves.

- A decision changed, even in part, is a new ADR that supersedes the old one and states the whole
  rule then in force on its topic: its status is `Accepted; supersedes NNNN`, the old one's
  `Superseded by NNNN`. One ADR is read for a topic, never a chain of amendments.
- An ADR that holds several topics and changes on one of them alone is superseded in part: the new
  one states that topic's rule whole, `Accepted; supersedes in part NNNN (the topic)`, the old one
  `…; superseded in part by NNNN (the topic)`, and stays in force for the rest.
- An ADR that adds a decision without changing one names the older in its context alone.
- A precision decided while a milestone runs goes in the milestone's plan or in a new ADR, never
  into an older ADR's status.
- Until 2026-11-16 a partial change was written as an amendment (`Accepted; amended by NNNN` on the
  older ADR, `Accepted; amends NNNN (what)` on the newer). Each chain is consolidated by the
  milestone that next decides its topic, as [Stage 1's audit](../audits/2026-11-18-stage-1.md)
  plans it: one ADR per topic supersedes the chain, the rule stated whole.

New ADRs copy [`0000-template.md`](0000-template.md) and take the next free number. The index
below is written by `scripts/adr-index.py --write`; `scripts/check.sh` checks it.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-a-native-client-on-egui-until-uwui.md) | A native client, on egui until uwui | Accepted; amended by 0016, 0038 and 0098 |
| [0002](0002-the-android-app-until-uwui.md) | The Android app, in Kotlin until uwui | Accepted; amended by 0018 and 0038 |
| [0003](0003-what-pluto-is-to-become.md) | What Pluto is to become | Accepted; superseded in part by 0062, 0079, 0087 and 0088; amended by 0011, 0016, 0018, 0019, 0020, 0022, 0030 and 0040 |
| [0004](0004-plutos-own-server-in-rust.md) | Pluto's own server, in Rust, in front of the frozen fork | Superseded by 0038 |
| [0005](0005-plutos-own-typed-protocol.md) | Pluto's own typed protocol | Superseded by 0067; amended by 0033 |
| [0006](0006-agents-drivers.md) | Agents' drivers | Superseded by 0062; amended by 0011, 0021 and 0031 |
| [0007](0007-several-servers-and-a-relay.md) | Several servers in one view, and a relay of Pluto's own | Accepted; amended by 0018 and 0117 |
| [0008](0008-storage-and-the-history-moved.md) | The server's storage, and the history moved from the fork | Accepted; amended by 0033 |
| [0009](0009-secrets-privacy-and-the-sandbox.md) | Secrets, privacy and the agents' sandbox | Superseded by 0072; amended by 0016, 0018, 0019, 0022, 0035 and 0040 |
| [0010](0010-todays-features-triaged.md) | Today's features triaged, and the egui client frozen | Accepted; superseded in part by 0084 and 0087; amended by 0021 and 0038 |
| [0011](0011-plutos-own-harness-minimal-and-measured.md) | Pluto's own harness, minimal and measured | Superseded by 0032; amends 0003 and 0006 |
| [0012](0012-the-checks-and-ci.md) | The checks in one script, run by CI in the Nix shell | Superseded by 0056; superseded in part by 0049; amended by 0025 |
| [0013](0013-plutos-logo.md) | Pluto's logo | Accepted; superseded in part by 0084 |
| [0014](0014-how-today-is-measured.md) | How today is measured | Accepted; amended by 0026 |
| [0015](0015-the-budgets-set-from-todays-figures.md) | The budgets set from today's figures | Accepted; superseded in part by 0047; amended by 0017 and 0026 |
| [0016](0016-uwuis-decisions-of-2026-11-07-taken-by-pluto.md) | uwui's decisions of 2026-11-07, taken by Pluto | Accepted; superseded in part by 0072 and 0073; amends 0001, 0003 and 0009; amended by 0017 and 0098 |
| [0017](0017-pluto-measured-against-the-market.md) | Pluto measured against the market | Accepted; amends 0015 and 0016; amended by 0022, 0026, 0027, 0037 and 0039 |
| [0018](0018-the-markets-features-and-the-triage.md) | The market's features, and the triage by family | Accepted; superseded in part by 0047, 0072 and 0118; amends 0002, 0003, 0007 and 0009; amended by 0022, 0117 and 0119 |
| [0019](0019-a-code-editor-in-pluto.md) | A code editor in Pluto | Accepted; superseded in part by 0072; amends 0003 and 0009; amended by 0040 |
| [0020](0020-the-chat.md) | The chat | Accepted; superseded in part by 0047, 0052, 0062, 0115, 0116 and 0127; amends 0003; amended by 0040 |
| [0021](0021-deepseek-harness-in-todays-pluto.md) | DeepSeek Harness in today's Pluto | Superseded by 0112; amends 0006 and 0010 |
| [0022](0022-the-triage-row-by-row.md) | The triage, row by row | Accepted; superseded in part by 0072, 0088, 0089 and 0108; amends 0003, 0009, 0017 and 0018; amended by 0024 and 0040 |
| [0023](0023-the-specification-accepted.md) | The specification accepted | Accepted |
| [0024](0024-cuts-kept-in-the-egui-client-until-uwui.md) | Cuts kept in the egui client until uwui | Accepted; amends 0022 |
| [0025](0025-agents-sessions-recorded-and-replayed.md) | Agents' sessions recorded and replayed | Accepted; superseded in part by 0047 and 0088; amends 0012 |
| [0026](0026-the-rivals-measured-how.md) | How the rivals are measured | Accepted; amends 0014, 0015 and 0017; amended by 0028 |
| [0027](0027-the-rivals-measures-set-aside.md) | The rivals' measures set aside until the owner's go | Accepted; amends 0017; amended by 0039 |
| [0028](0028-the-open-rivals-and-the-web-chats-measured.md) | How the open rivals and the web chats are measured | Accepted; amends 0026; amended by 0029 |
| [0029](0029-the-benchs-tools-and-what-a-rivals-figure-holds.md) | The bench's tools for the six, and what a rival's figure holds | Accepted; amends 0028 |
| [0030](0030-pluto-becomes-a-harness.md) | Pluto becomes a harness: one kernel, two products | Superseded by 0087; superseded in part by 0079; amends 0003; amended by 0041 and 0042 |
| [0031](0031-three-kinds-of-engine.md) | Three kinds of engine under one thread model | Superseded by 0062; superseded in part by 0052; amends 0006 |
| [0032](0032-plutos-loop-and-its-provider-clients.md) | Pluto's loop and its own provider clients | Superseded by 0062; supersedes 0011 |
| [0033](0033-one-pluto-agent-process-per-session.md) | One `pluto-agent` process per session, its log on disk | Accepted; superseded in part by 0043, 0047, 0067 and 0080; amends 0005 and 0008; amended by 0042 |
| [0034](0034-the-methods-mechanisms-native.md) | The method's mechanisms native, the method itself in text | Accepted; superseded in part by 0073 and 0077 |
| [0035](0035-the-sandbox-and-the-vault.md) | The sandbox after Codex's, with a vault | Superseded by 0072; amends 0009 |
| [0036](0036-the-inspector-appends-by-default.md) | The inspector appends by default | Accepted |
| [0037](0037-how-the-harness-is-judged.md) | How the harness is judged | Superseded by 0082; amends 0017 |
| [0038](0038-a-new-foundation-beside-the-fork.md) | A new foundation beside the frozen fork, in the same repository | Superseded by 0087; supersedes 0004; superseded in part by 0083; amends 0001, 0002 and 0010 |
| [0039](0039-the-order-of-the-stages.md) | The order of the stages, and Stage 1 closed | Accepted; superseded in part by 0083; amends 0017 and 0027; amended by 0042 |
| [0040](0040-out-of-the-plan.md) | Out of the plan: the editor, office editors, calls and the smart home | Accepted; superseded in part by 0072; amends 0003, 0009, 0019, 0020 and 0022 |
| [0041](0041-the-assistant-on-every-plan-opened-to-third-parties.md) | The assistant on every plan opened to third-party applications | Superseded by 0126; amends 0030 |
| [0042](0042-a-cli-first-the-tui-with-the-assistant.md) | A command line at Stage 3, a light TUI with the assistant | Accepted; superseded in part by 0043; amends 0030, 0033 and 0039 |
| [0043](0043-each-session-in-its-own-unit.md) | Each session in its own unit; an agent approves only what its brief grants | Accepted; supersedes in part 0033 and 0042; superseded in part by 0073 |
| [0044](0044-five-platforms-at-going-public.md) | Five platforms, the three new ones at going public, the core portable now | Accepted |
| [0045](0045-features-from-other-harnesses-add-ons.md) | Features from other harnesses' add-ons, adapted, never installed | Accepted |
| [0046](0046-what-pluto-loads-from-files.md) | What Pluto loads from files: pinned, gated, layered, inventoried | Superseded by 0074 |
| [0047](0047-stage-numbers-in-adrs-before-the-reordering.md) | Stage numbers in ADRs written before the stages were reordered | Accepted; supersedes in part 0015, 0018, 0020, 0025 and 0033 |
| [0048](0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md) | Fuzzing with cargo-fuzz, what it finds replayed as tests | Accepted; superseded in part by 0053 |
| [0049](0049-the-android-app-checked-in-ci.md) | The Android app checked in CI, when what it is built from changes and weekly | Superseded by 0056; supersedes in part 0012 |
| [0050](0050-a-watch-of-what-is-new-at-each-stages-audit.md) | A watch of what is new, at each stage's audit and at each major release | Accepted |
| [0051](0051-agents-pages-and-mcp-apps-under-a-default-deny-policy.md) | Agents' pages and MCP apps under a default-deny Content-Security-Policy | Accepted; superseded in part by 0073 and 0106 |
| [0052](0052-gemini-through-the-official-antigravity-cli.md) | Gemini through the official Antigravity CLI, an engine like Claude Code and Codex | Superseded by 0062; supersedes in part 0020 and 0031 |
| [0053](0053-the-frozen-code-in-a-workspace-of-its-own.md) | The frozen code in a workspace of its own, under `frozen/` | Accepted; supersedes in part 0048 |
| [0054](0054-the-root-workspaces-rules.md) | The root workspace's rules: lints, toolchain, shared versions, and jiff for time | Accepted |
| [0055](0055-outside-contributions-under-a-dco.md) | Outside contributions under the Developer Certificate of Origin | Accepted |
| [0056](0056-the-checks-and-ci.md) | The checks in one script over both workspaces; CI on Linux, Windows, macOS and Android | Accepted; supersedes 0012 and 0049 |
| [0057](0057-the-new-foundations-crates-in-five-checked-layers.md) | The new foundation's crates, in five checked layers | Accepted; superseded in part by 0083 |
| [0058](0058-tokio-at-the-edges-a-pure-core.md) | tokio at the edges, a pure core | Accepted |
| [0059](0059-ownership-cancellation-and-limits.md) | Who owns each state, how work is stopped, and every queue bounded | Accepted |
| [0060](0060-errors-with-stable-string-codes-and-diagnostics.md) | Errors with stable string codes, and diagnostics that stay on the machine | Accepted |
| [0061](0061-the-interfaces-languages.md) | The interface's languages: English until going public, messages from the first screen | Accepted |
| [0062](0062-engines-plutos-loop-and-their-seams.md) | The engines, Pluto's loop, and the contracts to add an engine, a provider or a tool | Superseded by 0079; supersedes 0006, 0031, 0032 and 0052; supersedes in part 0003 and 0020; superseded in part by 0075 |
| [0063](0063-plutos-name-and-its-data-folders.md) | Pluto keeps its name; its data in each platform's folders | Accepted; superseded in part by 0071 |
| [0064](0064-identifiers-uuid-v7.md) | Identifiers are UUID v7, made in the core from inputs | Accepted |
| [0065](0065-the-session-logs-lasting-rules.md) | The session log's lasting rules | Accepted |
| [0066](0066-the-durable-write-and-the-one-writer-lock.md) | One durable write and one writer's lock, on every platform | Accepted |
| [0067](0067-plutos-protocol.md) | Pluto's protocol: typed once, negotiated at connection, JSON-RPC | Accepted; supersedes 0005; supersedes in part 0033 |
| [0068](0068-the-command-line-and-pluto-agent.md) | The command line reaches `pluto-agent` by its socket, and follows it by its log | Accepted; superseded in part by 0073 and 0078 |
| [0069](0069-authentication-and-authorization.md) | Who may connect: sockets on the machine, keys between devices, no secret in the environment | Accepted |
| [0070](0070-updates-and-migrations.md) | No updater of Pluto's own; logs never migrated, the rest migrated with a way back | Accepted |
| [0071](0071-the-data-layouts-compatibility.md) | The data root's layout names the oldest version it stays compatible with | Accepted; supersedes in part 0063 |
| [0072](0072-privacy-secrets-and-the-sandbox.md) | Privacy, secrets and the sandbox: an empty root, nothing of the session reachable | Accepted; supersedes 0009 and 0035; supersedes in part 0016, 0018, 0019, 0022 and 0040; superseded in part by 0077, 0081 and 0121 |
| [0073](0073-permissions-approvals-and-provenance.md) | Permissions as typed actions, who approves them, and the provenance of content | Accepted; supersedes in part 0016, 0034, 0043, 0051 and 0068; superseded in part by 0081 |
| [0074](0074-what-pluto-loads-and-the-trust-gate.md) | What Pluto loads: a trust gate engines included, few sources in a fixed order, hooks that fail closed | Accepted; supersedes 0046 |
| [0075](0075-plutos-nix-packages-and-the-engines-clis.md) | Pluto's Nix packages and module, and its own pinned copy of each engine's CLI | Accepted; supersedes in part 0062; superseded in part by 0083 |
| [0076](0076-the-session-logs-format.md) | The session log's format: checksummed JSON Lines, one entry per finished block | Accepted; superseded in part by 0085 |
| [0077](0077-the-benchs-tasks-runs-models-and-budget.md) | The bench's tasks, kinds of work, runs, models and budget | Accepted; supersedes in part 0034, 0072 and 0082 |
| [0078](0078-commands-recognised-for-24-hours.md) | A command's id is recognised for 24 hours | Accepted; supersedes in part 0068 |
| [0079](0079-pluto-drives-the-vendors-agents-first.md) | Pluto drives the vendors' agents first; its own loop comes second, measured | Superseded by 0087; supersedes 0062; supersedes in part 0003 and 0030 |
| [0080](0080-a-vendors-session-resumes-from-its-own-file.md) | A vendor's session resumes from its own file; the log stays the record | Accepted; supersedes in part 0033 |
| [0081](0081-the-engines-sandboxes-and-what-leaves-the-machine.md) | The engines' sandboxes, and what leaves the machine | Accepted; supersedes in part 0072 and 0073 |
| [0082](0082-what-the-bench-is-for.md) | What the bench is for: the vendors' versions gated, the engines chosen, the loop measured | Superseded by 0087; supersedes 0037; superseded in part by 0077 |
| [0083](0083-the-order-of-the-stages-from-stage-2.md) | The order of the stages from Stage 2: the vendors' agents before Pluto's loop | Superseded by 0087; supersedes in part 0038, 0039, 0057 and 0075 |
| [0084](0084-carbonfox-and-the-amber-logo-in-the-frozen-apps.md) | Carbonfox and the amber logo in the frozen apps | Accepted; supersedes in part 0010 and 0013 |
| [0085](0085-a-torn-tail-is-a-last-line-never-finished.md) | A torn tail is a last line never finished; any other bad line is damage | Accepted; supersedes in part 0076 |
| [0086](0086-probe-deepseek-harness-compatibility.md) | Probe DeepSeek Harness compatibility rather than pin its version | Superseded by 0112 |
| [0087](0087-pluto-follows-t3-code-with-its-own-client.md) | Pluto follows T3 Code's server, with a client of its own | Accepted; supersedes 0030, 0038, 0079, 0082 and 0083; supersedes in part 0003 and 0010; amended by 0090, 0092 and 0097 |
| [0088](0088-grok-through-t3s-grok-build.md) | Grok runs through T3's Grok Build | Accepted; supersedes in part 0003, 0022 and 0025 |
| [0089](0089-the-pull-request-in-the-right-panel.md) | The pull request comes back to the right panel | Accepted; supersedes in part 0022 |
| [0090](0090-the-android-app-stays-plutos-own.md) | The Android app stays Pluto's own, and catches up later | Accepted; amends 0087; amended by 0094 |
| [0091](0091-workflows-issues-and-webhooks-wait-for-uwui.md) | Workflows, issues and webhook tasks wait for uwui; no 1Password | Superseded by 0092 |
| [0092](0092-workflows-issues-and-webhooks-before-uwui.md) | Everything but 1Password before uwui | Accepted; supersedes 0091; amends 0087; amended by 0093 |
| [0093](0093-no-guest-links.md) | No guest links | Accepted; amends 0092 |
| [0094](0094-the-android-app-moves-to-uwui-too.md) | The Android app moves to uwui too | Accepted; amends 0090; amended by 0098 and 0119 |
| [0095](0095-dictation-follows-the-languages-spoken.md) | Dictation follows the languages spoken, and says where the sound goes | Accepted |
| [0096](0096-the-images-of-a-pull-request.md) | The images of a pull request: its forge's load, the others wait | Accepted |
| [0097](0097-the-interface-stays-in-english.md) | The interface stays in English | Accepted; amends 0087 |
| [0098](0098-the-heavy-components-are-plutos-own-on-uwui.md) | The heavy components are Pluto's own, on uwui | Accepted; amends 0001, 0016 and 0094 |
| [0099](0099-the-servers-keys-live-in-the-keyring.md) | The servers' keys live in the system's keyring | Accepted |
| [0100](0100-of-the-agents-t3-lacks-mistral-vibe-stays.md) | Kimi Code and Z Code leave the server; Mistral Vibe stays | Accepted; superseded in part by 0112 |
| [0101](0101-ctrl-tab-goes-to-the-thread-used-last.md) | Ctrl+Tab goes to the thread used last | Accepted |
| [0102](0102-stage-b-ends-when-the-inventory-is-empty.md) | Stage B ends when the inventory is empty | Accepted; superseded in part by 0107 |
| [0103](0103-issues-come-from-the-git-hosts-alone.md) | Issues come from the git hosts alone | Accepted |
| [0104](0104-mathematics-are-drawn-through-ratex.md) | Mathematics are drawn through RaTeX | Accepted |
| [0105](0105-the-phone-scans-the-pairing-code-itself.md) | The phone scans the pairing code itself | Accepted |
| [0106](0106-agents-pages-reach-a-short-list-of-hosts.md) | Agents' pages reach a short list of hosts | Accepted; supersedes in part 0051 |
| [0107](0107-the-essentials-of-design-and-web-before-uwui.md) | The essentials of Design and Web are built before uwui | Accepted; supersedes in part 0102; superseded in part by 0114 |
| [0108](0108-one-browser-profile-for-the-owner.md) | One browser profile for the owner | Accepted; supersedes in part 0022; superseded in part by 0123; amended by 0111 |
| [0109](0109-one-chromium-a-closed-proxy-for-pages.md) | One Chromium for pages and tabs, a closed proxy for the pages | Accepted |
| [0110](0110-several-servers-wait-for-uwui.md) | Several servers on screen wait for uwui; the core is ready for them | Accepted |
| [0111](0111-agents-may-look-at-the-owners-tabs.md) | Agents may look at the owner's browser tabs, and act only in one handed over | Accepted; amends 0108 |
| [0112](0112-deepseek-mistral-and-local-models-through-opencode.md) | DeepSeek, Mistral and local models go through OpenCode; T3's releases are taken monthly | Accepted; supersedes 0021 and 0086; supersedes in part 0100; superseded in part by 0115 |
| [0113](0113-answers-are-read-aloud-by-the-systems-programs.md) | Answers are read aloud by the system's programs, off until a voice is chosen | Accepted |
| [0114](0114-the-chats-foundations-before-uwui.md) | The chat's foundations are built before uwui | Accepted; supersedes in part 0107; superseded in part by 0120; amended by 0119 |
| [0115](0115-one-memory-its-traces-and-who-receives-it.md) | One memory: the server writes it, shows it, and says who receives it | Accepted; supersedes in part 0020 and 0112; superseded in part by 0123 |
| [0116](0116-what-a-chats-agent-is-given.md) | What a chat's agent is given | Accepted; supersedes in part 0020 |
| [0117](0117-how-the-phone-reaches-the-computer.md) | How the phone reaches the computer from outside | Accepted; amends 0007 and 0018 |
| [0118](0118-the-phones-notifications-are-pushed.md) | The phone's notifications are pushed by the server, without a kept connection | Accepted; supersedes in part 0018 |
| [0119](0119-what-the-phone-gains-before-uwui.md) | What the phone gains before uwui, and in which order | Accepted; superseded in part by 0126; amends 0018, 0094 and 0114 |
| [0120](0120-the-assistant-on-the-screen-waits-for-yuna-and-hollow.md) | The assistant on the screen: voice and eyes first, once Yuna and Hollow are there | Accepted; supersedes in part 0114 |
| [0121](0121-an-agent-acts-on-the-owners-desktop-under-a-lasting-leave.md) | An agent acts on the owner's desktop under a lasting leave, application by application | Accepted; supersedes in part 0072 |
| [0122](0122-an-agent-beside-the-owner-has-a-lasting-space-of-its-own.md) | An agent that works beside the owner has a lasting space of its own | Accepted |
| [0123](0123-a-profile-is-a-server-of-its-own.md) | A profile is a server of its own | Accepted; supersedes in part 0108 and 0115 |
| [0124](0124-the-desktops-interface-on-uwui.md) | The desktop's interface: one direction, drawn once, on uwui | Accepted |
| [0125](0125-how-a-request-is-answered-and-where-it-shows.md) | How a request is answered, and where it shows | Accepted |
| [0126](0126-the-bot-in-two-steps.md) | The Bot, in two steps: watches before uwui, the rest after | Accepted; supersedes 0041; supersedes in part 0119 |
| [0127](0127-images-are-drawn-by-the-agents-plans.md) | Images are drawn through the agents' plans, a key is only an option | Accepted; supersedes in part 0020 |
