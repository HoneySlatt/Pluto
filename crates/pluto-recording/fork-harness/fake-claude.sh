#!/bin/sh
# Stands for the Claude CLI: saves the conversation the real one saves, then runs the command it is
# given, which plays a recording (`harness.ts`, `wrapperForReplay`; `scripts/record-session.sh`).
#
#   fake-claude.sh path/to/pluto-replay-agent ITS-OPTIONS -- THE-CLI'S-ARGUMENTS
#
# A recording holds what the CLI said, not the files it left, and the fork refuses to resume a
# session that left no conversation. One message is enough: the fork looks for one, and never shows
# it (its own replays do the same, `writeReplayResumedSessions` in `ClaudeAdapter.testkit.ts`). The
# real CLI never runs through this script, so one that saved nothing still fails.
set -eu

for argument in "$@"; do
  case "$argument" in
    --session-id=*)
      session=${argument#--session-id=}
      project="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/replay"
      mkdir -p "$project"
      printf '{"type":"user","message":{"role":"user","content":"replay"},"sessionId":"%s"}\n' \
        "$session" >"$project/$session.jsonl"
      ;;
  esac
done

exec "$@"
