---
name: brigada
description: Install, diagnose, configure and test the Brigada Linux fork of Herdr. Use for Brigada launchers, agent sessions, sidebar integrations or isolated checks in a Brigada checkout.
---

# Brigada

Read the checkout's AGENTS.md first. Run commands from the repository root.
Use the Brigada launcher for live operations. The inherited Herdr distribution
and its update commands target a different installation.

## Clean installation

Run `scripts/brigada/manage.py doctor --build`. Check the JSON `missing`
array. Missing optional tools disable individual integrations. For a requested
new installation run `scripts/brigada/manage.py install`, or supply
`--binary target/release/herdr` for a trusted build from this checkout.
If a destination exists inspect it and preserve the existing installation.
Use the absolute command path returned in JSON if PATH omits ~/.local/bin.
Run `brigada doctor` and `brigada config check` before attachment.

## Configuration

- Inspect `brigada config show` and `brigada config defaults`. For full
  settings use `brigada config export FILE` with a fresh private filename.
  Never paste exports, credentials or backups into logs.
- Edit the exported copy, run `brigada config apply FILE`, check the JSON
  result and keep its backup path. Verify with `brigada config check`.
  To undo use `brigada config restore BACKUP`. For station JSON add
  `--player` to show, export, apply or restore. Export before first creation.
- See scripts/brigada/README.md for reload effects, optional tools and
  environment overrides. BRIGADA.md inventories the fork changes.

## Sessions and verification

Inspect `brigada reload-ui --status`, `brigada status server --json` and
`brigada pane list` before any authorized client reload. Compare server
and terminal identities afterward. Preserve active work. Closing panes,
replacing conversations, server restarts and live handoff require explicit
authorization for the specific operation. A fresh preview uses `brigada fresh`
inside the calling agent. A failed transfer can leave both panes open.

Use `scripts/brigada/dev.py status` to inspect build limits. Test an existing
release build with `python3 -B scripts/brigada/test-manage.py` and
`scripts/brigada/test-install.sh`. Use `scripts/brigada/dev.py ui-check`
for client changes and `scripts/brigada/dev.py check` before commits.
Report incomplete gates separately. Keep release and publication decisions
with the owner.
