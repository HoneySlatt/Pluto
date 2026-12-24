# The vendors' paths and terms

> Since 2026-12-24 Pluto reaches the vendors through T3 Code's server
> ([ADR-0087](adr/0087-pluto-follows-t3-code-with-its-own-client.md)). The facts below hold on
> their date; the engines' ranks and Pluto's own loop they mention are archived.

By which paths Pluto may use each vendor's models, and on what conditions, from the vendors' own
pages. [ADR-0020](adr/0020-the-chat.md) keeps this table and has it checked again at each stage's
end; what Pluto decided for each vendor is in [ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md) and
[ADR-0041](adr/0041-the-assistant-on-every-plan-opened-to-third-parties.md). This file holds facts,
not decisions.

Read on 2026-12-14, a second reading after that of 2026-12-13. Every row cites the vendor's own
page; a quote is the vendor's words. A third-party report is never a source here. Vendors Pluto
does not use (GitHub Copilot, Cursor) left this table with
[ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md).

The paths:

1. **The official program**, unmodified, signed in by the user, driven by Pluto.
2. **A sign-in for third-party applications** that the vendor offers.
3. **The user's plan from third-party software**: a plan key or the plan's credentials.
4. **An API key**: only conditions beyond ordinary API terms that matter to a harness.
5. **Forbidden**: what the terms rule out that a harness might be tempted to do.

Verdicts: *allowed*, *forbidden*, *conditional* (allowed under the conditions named), *not stated*
(the pages read say nothing; it neither allows nor forbids), *not applicable* (the vendor offers
no such path). Path 1 is *allowed* when the vendor documents a way for another program to drive
its own (a headless mode, ACP, an app-server) or says that such use is permitted, and *not
stated* otherwise, whatever the program's license: a license covers the code, not the account
behind it.

## Anthropic

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | The user signs in to "the unmodified Claude Code binary with their own Claude subscription, including where a platform hosts Claude Code"; "The Claude Code binary must not be modified." `claude setup-token` makes a one-year plan token for "CI pipelines, scripts". Limits "assume ordinary, individual usage of Claude Code and the Agent SDK"; enforcement may come "without prior notice". Whether a user's own program may start the user's signed-in `claude` is not stated. Mods run inside Claude Code, on by default, also in `-p`; they can answer or refuse tool calls and call the model (`$.model.complete`, "for a small job"); Anthropic can turn installed mods off remotely. `--bare` ignores the plan sign-in and the plan token, stops installed mods, and "will become the default for `-p` in a future release". | [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance.md), [authentication](https://code.claude.com/docs/en/authentication.md), [mods](https://code.claude.com/docs/en/plugins/mods/overview.md), [headless](https://code.claude.com/docs/en/headless.md) |
| 2 | Forbidden | "Anthropic does not permit third-party developers to offer Claude.ai login into their own applications"; for the Agent SDK, "Unless previously approved", with no approval process published ("contact sales"). | [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [Agent SDK](https://code.claude.com/docs/en/agent-sdk/overview) |
| 3 | Forbidden | Developers may not "route requests through Free, Pro, Max, or Ultra plan credentials on behalf of their users", nor "collect, store, or intermediate Claude.ai credentials or session tokens". No Anthropic page says that third-party harnesses may draw on a plan's extra usage. | [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) |
| 4 | Allowed | The route Anthropic names for products, the Agent SDK included. The monthly API credits of Max, Ultra and Team plans cover the API, the Agent SDK, and "claude -p and the Claude Agent SDK when you run them yourself with an API key from your linked Claude Console organization"; not interactive Claude Code nor extra usage. | [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance.md), [API credits](https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans) |
| 5 | Forbidden | Running Claude Code in one's own product needs the Commercial Terms, and no paying for or intermediating end users' usage; access "through automated or non-human means" except with an API key "or where we otherwise explicitly permit it"; scraping the service; a product that appears "to be Claude Code or any Anthropic product"; since 2026-12-08, services "that route requests through consumer subscriptions or misrepresent the product or client being used". | [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [consumer terms](https://www.anthropic.com/legal/consumer-terms), [Agent SDK](https://code.claude.com/docs/en/agent-sdk/overview), [usage policy](https://www.anthropic.com/legal/aup) |

What `claude -p` gives a driver: stream-json in and out, interrupt, steering, permission prompts
routed to the driver, plan windows in `rate_limit_event`, resume and fork, subagents marked; no ACP,
no app-server. Turning telemetry off (`DISABLE_TELEMETRY` and the like) also stops the fetch of
feature flags, and so removes flag-gated features
([headless](https://code.claude.com/docs/en/headless.md),
[environment variables](https://code.claude.com/docs/en/env-vars.md)). OpenCode's "Claude Agent"
provider runs the user's Claude Code: "Claude Code calls the model, and OpenCode does everything
else" ([OpenCode](https://opencode.ai/docs/claude-agent.md)).

A plan's monthly API credits: "Unused credits expire at the end of each billing cycle"; "If the
organization has no other credits, API requests stop until your next monthly credits arrive. Usage
is never charged to your Claude plan"
([API credits](https://support.claude.com/en/articles/17154008-monthly-api-credits-for-max-ultra-and-team-plans)).
Claude Code's `apiKeyHelper` is a command whose output is sent as the API key, rerun after five
minutes by default or on a 401 or 403; in the order of precedence it comes before the plan's
sign-in from `/login` ([settings](https://code.claude.com/docs/en/settings-reference),
[authentication](https://code.claude.com/docs/en/authentication)). The fetch of feature flags is
skipped for telemetry-off variables, third-party providers and gateway sessions; no page says an API
key changes it ([environment variables](https://code.claude.com/docs/en/env-vars)).

## OpenAI

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Codex's app-server is the interface "when you want a deep integration inside your own product"; it is "experimental and isn't supported for production workloads", and removed methods in 2026 (`thread/rollback`, `codex mcp-server`). Its own ChatGPT sign-in "has never been permitted for commercial or hosted services", and OpenAI recommends moving to Sign in with ChatGPT. A plan sign-in in CI: "Do not use this workflow for public or open-source repositories." `sandboxPolicy: externalSandbox` makes Codex "skip its own sandbox enforcement". The CLI is under Apache-2.0. | [app-server](https://developers.openai.com/codex/app-server.md), [MCP server removed](https://learn.chatgpt.com/docs/mcp-server.md), [non-interactive](https://developers.openai.com/codex/noninteractive.md), [license](https://github.com/openai/codex/blob/main/LICENSE) |
| 2 | Conditional | Sign in with ChatGPT: "ChatGPT plan usage is available to all open-source partners and selected private clients", with dynamic registration and no approval step described; T3, OpenCode, OpenClaw and Pi are listed. A harness with its own loop is named: "A coding harness still needs a way to pay for inference, so offer a clear choice: enable ChatGPT plan usage or configure another supported billing path". Limits: `store: false` and `stream: true`, no hosted tools, the app refreshes its token, its own name sent. "For ChatGPT Plus users, the five-hour usage limit is shared across all apps". Benchmarks and unattended runs: not stated. | [overview](https://developers.openai.com/siwc/token-sharing-open-source.md), [quickstart](https://developers.openai.com/siwc/quickstart.md), [sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in.md), [limits](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations.md), [for users](https://developers.openai.com/codex/sign-in-with-chatgpt.md), [a harness's billing](https://developers.openai.com/siwc/token-sharing-open-source/errors-and-recovery.md), [sessions](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions.md) |
| 3 | Not stated | Path 2 is the only route described; Codex's cached login is to be treated "like a password". | [Codex auth](https://developers.openai.com/codex/auth) |
| 4 | Allowed | Ordinary API terms; "Customer may not resell or lease access to its Account". | [services agreement](https://openai.com/policies/services-agreement/) |
| 5 | Forbidden | "Automatically or programmatically extracting data or Output"; circumventing rate limits; sharing account credentials. | [terms of use](https://openai.com/policies/terms-of-use/) |

Codex's custom model providers: "responses is the only supported value" of `wire_api`
([configuration](https://developers.openai.com/codex/config-reference)); DeepSeek documents Codex on
its own Responses API ([DeepSeek](https://api-docs.deepseek.com/quick_start/agent_integrations/codex/)).
`codex exec --json` reports tokens, not the plan's windows; the app-server's
`account/rateLimits/read` gives them ([non-interactive](https://developers.openai.com/codex/noninteractive),
[app-server](https://developers.openai.com/codex/app-server)).

## Google

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1, Antigravity | Allowed | "running the unmodified Antigravity harness through its supported interfaces", such as an ACP wrapper, headless `agy -p`, or a tool or subagent of another harness, "is permitted". `agy acp` speaks ACP v1 (permissions, steering by a prompt sent mid-turn, fork, resume, modes); Antigravity runs its own tools; its hooks fail open; `agy usage --json` gives the five-hour and weekly windows. Google's staff may review interactions unless the user turns it off. | [terms](https://antigravity.google/terms), [FAQ](https://antigravity.google/docs/faq/), [ACP](https://antigravity.google/docs/ide/extensions/acp.md), [usage](https://antigravity.google/docs/cli/commands/usage.md) |
| 1, Antigravity's models | Allowed | On Google AI Pro and Ultra, Gemini 4 Neon, Carbon and Hydrogen, and Claude Sonnet 5.5 and Opus 5.5; on the free and Plus plans, Gemini 4 Hydrogen only. `agy -p` takes `--model` and `--effort`. A custom endpoint must be "Gemini-compatible" (`GOOGLE_GEMINI_BASE_URL`), with a Gemini API key; a local OpenAI-compatible server is documented for the SDK only. | [models](https://antigravity.google/docs/models/), [plans](https://antigravity.google/docs/plans/), [headless](https://antigravity.google/docs/cli/headless/), [install](https://antigravity.google/docs/install/), [local models](https://antigravity.google/docs/sdk/local-models/) |
| 1, Gemini CLI | Not stated | Driving the unmodified CLI from another program is not addressed on the page read. Gemini CLI was replaced by Antigravity CLI for unpaid and Google One users on 2026-06-18. | [Gemini CLI terms](https://geminicli.com/docs/resources/tos-privacy/) |
| 2 | Conditional | A pilot until 2027-01-09: a personal Google AI Ultra plan in "officially listed eligible apps" only (Amp, fx, Hermes Agent, omp, OpenClaw, OpenCode, Pi), a personal `@gmail.com` account only; reconnected every 7 days; requests follow the unpaid Gemini API terms, and "may be logged and used to improve and develop Google products". No way for a new app to join is described. | [Google AI plan in other apps](https://aistudio.google.com/docs/google-ai-plan-in-other-apps) |
| 3 | Forbidden | Antigravity's credentials "within third-party software" outside its runtime; the harness "as a raw model proxy for an external agent loop"; Gemini CLI's sign-in from third-party software "is a violation". | [Antigravity terms](https://antigravity.google/terms), [Gemini CLI terms](https://geminicli.com/docs/resources/tos-privacy/) |
| 4 | Allowed | "For any other coding tool, connect a Gemini API key". On the unpaid quota, Google uses the content submitted to improve its products. | [Google AI plan in other apps](https://aistudio.google.com/docs/google-ai-plan-in-other-apps), [Gemini API terms](https://ai.google.dev/gemini-api/terms) |
| 5 | Forbidden | "unofficial plugins, proxies, or token bridges" that reuse Antigravity's tokens; pooling or reselling entitlements. | [Antigravity terms](https://antigravity.google/terms), [Google AI plan in other apps](https://aistudio.google.com/docs/google-ai-plan-in-other-apps) |

## xAI

xAI's consumer terms (updated 2026-10-27) read: "You may not share your account credentials or make
your account available to anyone else" ([terms](https://x.ai/legal/terms-of-service)); the terms of
Grok Build itself and the usage policy could not be read by a machine (a challenge page).

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Grok Build's `grok` runs "interactively, headlessly in scripts or bots, or through the Agent Client Protocol (ACP) in other apps" (`grok agent stdio`); it is under Apache-2.0, its repository behind the 2.x CLI. Cursor's CLI merged into it. | [overview](https://docs.grok.com/build/overview.md), [repository](https://github.com/xai-org/grok-build) |
| 2 | Conditional | OAuth applications "are currently available to select partners", and may not "Sign in to the Grok Build CLI and SDK". | [OAuth applications](https://docs.grok.com/build/agents-window/security/oauth-applications.md) |
| 3 | Not stated | Grok Build's own terms were not readable. | — |
| 4 | Allowed | An API key, `XAI_API_KEY`, for scripts and automation. | [overview](https://docs.grok.com/build/overview.md), [enterprise](https://docs.grok.com/build/enterprise.md) |
| 5 | Forbidden | Sharing account credentials; Grok Build's own terms were not readable. | [terms](https://x.ai/legal/terms-of-service) |

## Moonshot AI (Kimi)

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | `kimi acp` lets a client drive Kimi Code CLI over ACP; the CLI is under MIT. | [kimi acp](https://www.kimi.com/code/docs/en/kimi-code-cli/reference/kimi-acp.html), [repository](https://github.com/MoonshotAI/kimi-code) |
| 2 | Not stated | Third-party tools use the plan key (path 3). | [Kimi Code](https://www.kimi.com/code/docs/en/) |
| 3 | Conditional | A plan key in "third-party development tools and platforms", up to 5 keys sharing the plan's quota. "Tampering with the client identifier (User-Agent) is considered a violation". "Kimi Code subscriptions are for interactive use only. We're compatible with mainstream coding tools and agent frameworks (Kimi CLI, VS Code, Claude Code, OpenCode, OpenClaw, etc.)"; the plan is "for personal interactive use only"; scripted batch execution "goes beyond normal use". | [Kimi Code](https://www.kimi.com/code/docs/en/), [membership](https://www.kimi.com/code/docs/en/kimi-code/membership.html), [community guidelines](https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html) |
| 4 | Allowed | The Kimi Platform, a separate product; no buying, selling or transferring API keys. | [Kimi Code](https://www.kimi.com/code/docs/en/), [model use agreement](https://platform.kimi.ai/docs/agreement/modeluse) |
| 5 | Forbidden | Reselling the account or Kimi Code; altering the client's identity; non-interactive automation; sharing the account "through a reverse proxy". | [community guidelines](https://www.kimi.com/code/docs/en/kimi-code/community-guidelines.html) |

## Mistral AI

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Mistral Vibe signs in with the user's plan and provides `vibe-acp`, an ACP server for other programs; it is under Apache-2.0. Since 3.2.2 its sign-in uses OIDC rather than minting a long-lived key, and `vibe-acp` reports each turn's tokens and the plan's usage. The terms on offering it to third parties are path 3's. | [Vibe](https://docs.mistral.ai/mistral-vibe/introduction), [repository](https://github.com/mistralai/mistral-vibe) |
| 2 | Not stated | No sign-in for third-party applications is described. | [Vibe](https://docs.mistral.ai/mistral-vibe/introduction) |
| 3 | Not stated | The terms forbid integrating the products "with any products you may offer or make available to third-parties", or granting a third party access, without written authorization. Whether that covers a user's own harness is not said. | [consumer terms](https://legal.mistral.ai/terms/row-consumer-terms), [commercial terms](https://legal.mistral.ai/terms/commercial-terms-of-service) |
| 4 | Conditional | For business customers only: the consumer terms exclude the APIs, "limited to business customers"; Vibe also takes an API key. | [consumer terms](https://legal.mistral.ai/terms/row-consumer-terms), [Vibe](https://docs.mistral.ai/mistral-vibe/introduction) |
| 5 | Forbidden | Extracting content other than through the products; sharing an account, or several accounts "to bypass rate limits". | [consumer terms](https://legal.mistral.ai/terms/row-consumer-terms) |

## Z.ai

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Not applicable | ZCode, a desktop application, is among the "officially supported tools"; no headless mode, ACP server or SDK is documented. Its Start Plan "can only be used in the official ZCode app". | [supported tools](https://docs.z.ai/devpack/tool/others) |
| 2 | Not stated | The plan is used with a key in the listed tools. | [supported tools](https://docs.z.ai/devpack/tool/others) |
| 3 | Conditional | Only within the listed tools (among them Claude Code, Codex, OpenCode, Pi, Cursor, Goose, Hermes Agent; not Pluto); not "directly invoking model APIs from your own applications" without a written agreement; restrictions follow detected use elsewhere. | [usage policy](https://docs.z.ai/devpack/usage-policy.md), [subscription terms](https://docs.z.ai/legal-agreement/subscription-terms.md) |
| 4 | Allowed | Separate from the plan: "API calls outside the plan are not available" on the plan's quota. | [FAQ](https://docs.z.ai/devpack/faq), [terms of use](https://docs.z.ai/legal-agreement/terms-of-use) |
| 5 | Forbidden | Reselling, proxying or sharing the plan; scraping; more than three violations may ban the account. | [subscription terms](https://docs.z.ai/legal-agreement/subscription-terms.md), [usage policy](https://docs.z.ai/devpack/usage-policy.md) |

## DeepSeek

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | DeepSeek Harness is open source (MIT), "in developer preview", every release a pre-release, with breaking changes announced; it runs on a DeepSeek API key. `dsh --profile acp` serves "automation clients over ACP stdio"; a headless profile and a JSON-RPC SDK exist. | [README](https://github.com/deepseek-ai/deepseek-harness/blob/master/README.md), [API docs](https://api-docs.deepseek.com/), [quickstart](https://deepseek-harness.github.io/deepseek-harness/en/guide/quickstart), [the CLI](https://raw.githubusercontent.com/deepseek-ai/deepseek-harness/master/apps/cli/README.md) |
| 2, 3 | Not applicable | No third-party sign-in and no subscription plan described. | [API docs](https://api-docs.deepseek.com/) |
| 4 | Allowed | DeepSeek names agent tools as clients of its API, with an Anthropic-compatible address (`https://api.deepseek.com/anthropic`); the key is not to be shared. Prepaid; V4.1 Flash costs, per million tokens at peak, $0.006 for cached input, $0.30 for other input and $1.20 for output, half that off-peak ([pricing](https://api-docs.deepseek.com/quick_start/pricing/)). | [API docs](https://api-docs.deepseek.com/), [Claude Code guide](https://api-docs.deepseek.com/quick_start/agent_integrations/claude_code/), [platform terms](https://cdn.deepseek.com/policies/en-US/deepseek-open-platform-terms-of-service.html) |
| 5 | Forbidden | Copying the chat service's content by robots or mirrors. | [terms of use](https://cdn.deepseek.com/policies/en-US/deepseek-terms-of-use.html) |

## OpenCode

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Open source, under MIT; driven by `opencode run --format json`, `opencode acp` (ACP v1) or its server and SDK. Its "Claude Agent" provider runs the user's own Claude Code as the model's caller. | [repository](https://github.com/anomalyco/opencode), [ACP](https://opencode.ai/docs/cli/acp.md), [commands](https://opencode.ai/docs/cli/commands.md), [Claude Agent](https://opencode.ai/docs/claude-agent.md) |
| 2 | Not applicable | Its sign-in, with an OpenCode account, serves OpenCode's own services, in OpenCode. | [Zen](https://opencode.ai/docs/zen/) |
| 3 | Conditional | Zen's paid models and Go "from other clients"; such a client identifies itself "with its own user agent" and sends a stable session id; traffic is watched for abuse. | [Go](https://opencode.ai/docs/go/), [Zen](https://opencode.ai/docs/zen/) |
| 4 | Allowed | Credits, charged per request; never made available to a third party. | [terms of service](https://opencode.ai/legal/terms-of-service) |
| 5 | Forbidden | Extracting data or output programmatically; use on behalf of a third party. | [terms of service](https://opencode.ai/legal/terms-of-service) |

## Alibaba (Qwen)

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Qwen Code (Apache-2.0) documents `qwen -p` with stream-json, `qwen --acp`, SDKs and an experimental daemon; its free Qwen sign-in ended on 2026-04-15. It sends usage statistics unless turned off. | [headless](https://raw.githubusercontent.com/QwenLM/qwen-code/main/docs/users/features/headless.md), [terms and privacy](https://raw.githubusercontent.com/QwenLM/qwen-code/main/docs/users/support/tos-privacy.md) |
| 2 | Not stated | The terms of a Qwen account's plans could not be read by a machine. | [authentication](https://raw.githubusercontent.com/QwenLM/qwen-code/main/docs/users/configuration/auth.md) |
| 3 | Conditional | Model Studio's Token Plan: "Any tool that supports a custom Base URL and API key can connect", but "Token Plan is for interactive use only in coding tools and agent tools (such as Claude Code, Grok Build, Qwen Code, Qoder, and OpenClaw), and must not be used for automation scripts, custom application backends, or any non-interactive batch call scenarios". The older Coding Plan forbids API calls outside coding tools. | [Token Plan](https://www.alibabacloud.com/help/en/model-studio/token-plan-faq), [its use](https://www.alibabacloud.com/help/en/model-studio/token-plan-permissions-and-usage), [Coding Plan](https://www.alibabacloud.com/help/en/model-studio/coding-plan) |
| 4 | Allowed | Model Studio's pay-as-you-go API. | [Coding Plan](https://www.alibabacloud.com/help/en/model-studio/coding-plan) |
| 5 | Forbidden | Sharing a plan's key; non-interactive use of a plan. | [its use](https://www.alibabacloud.com/help/en/model-studio/token-plan-permissions-and-usage) |

## Ollama

| Path | Verdict | Conditions | Source |
|---|---|---|---|
| 1 | Allowed | Its local API serves other programs, cloud models included; open source, under MIT; local models run free, each under its own license. | [cloud](https://docs.ollama.com/cloud), [repository](https://github.com/ollama/ollama), [pricing](https://ollama.com/pricing) |
| 2 | Not applicable | No third-party sign-in is described. | [cloud](https://docs.ollama.com/cloud) |
| 3 | Not stated | The cloud plans' models run "from the Ollama app, CLI, local API, or official libraries"; a third-party program is not addressed. Cloud prompts are not used for training. | [cloud](https://docs.ollama.com/cloud) |
| 4 | Conditional | `ollama.com/api` with an Ollama account; the terms forbid "automated means" without permission, which they do not define. | [cloud](https://docs.ollama.com/cloud), [terms](https://ollama.com/terms) |
| 5 | Forbidden | Developing competing products; several accounts to get around limits. | [terms](https://ollama.com/terms) |

## What differs from the reading of 2026-12-13

- OpenAI's Sign in with ChatGPT now names a coding harness with its own loop on the user's plan;
  Codex's app-server calls itself experimental.
- Anthropic's usage policy of 2026-12-08 names services that route requests through consumer
  subscriptions; `--bare` stops installed mods; plans' API credits cover `claude -p` with a Console
  key.
- DeepSeek Harness, OpenCode and Qwen Code document how another program drives them; ZCode
  documents none.
- Kimi's and Alibaba's plans are for interactive use only.
- xAI's consumer terms are readable; Grok Build's own are not.

What Pluto decided from these facts is in [ADR-0079](adr/0079-pluto-drives-the-vendors-agents-first.md)
and [ADR-0081](adr/0081-the-engines-sandboxes-and-what-leaves-the-machine.md).
