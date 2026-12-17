# Handoff: Snapmark Claude project (2026-12-17)

This folder carries a Claude project over to a new login. [INSTRUCTIONS.md](INSTRUCTIONS.md)
holds the project instructions (none were set) and [memory/](memory/) is a copy of the
project's memory files as of 2026-12-17, with a few personal details (local paths,
machine and people descriptions, a private link) reworded for this public repo. Memory notes are working notes: some lines are
dated and now out of date (for example the "open PRs" line in MEMORY.md); this file says
what is current.

## Done

- **Linux (COSMIC/Wayland)**: region capture, in-place annotation editor, per-tool
  colour and size, left-hand shortcuts with a `left_handed` mirror and a `[keys]` table,
  `.deb` packaging with `linux/install.sh`, update check (`--check-updates`).
- **macOS**: native backend (ScreenCaptureKit, menu-bar agent, global hotkey), universal
  `.app` built by the "macOS app" workflow, self-signed with repo secrets
  `MACOS_SIGN_P12_BASE64` / `MACOS_SIGN_P12_PASSWORD`, styled DMG, Sparkle 2 updates
  (repo secret `SPARKLE_ED_PRIVATE_KEY`, appcast made on `v*` tags), macOS 26 icon format,
  notifications from Snapmark itself with a thumbnail.
- **Windows 10/11**: tray app with a global shortcut (Ctrl+Shift+2), unsigned
  `Snapmark-windows-x64.exe` from CI. Tested on real Windows ("works beautifully");
  experimental label dropped.
- **Settings window** on all platforms (`snapmark --settings`), editing config.toml in
  place.
- **Released**: v0.3.0 (main at `d1b5eca`, "Release 0.3.0"). Earlier tags: v0.2.0, v0.2.1,
  v0.3.0-rc.1 to rc.3. Merged PRs: 2 to 8 (2, 4, 5, 6 were folded into 7; 8 is macOS
  notifications).

## In progress

- **Windows tray "Settings…" and "Check for updates"** (PR 9, branch
  `claude/project-thread-0do2lx`, 2 commits on top of main, reviewed and fixed). Needs a
  test on a Windows machine, then a merge (see "How to merge" below).
- No Claude threads were running at handoff, so there is no other uncommitted work.

## Open PRs

From `gh pr list` on 2026-12-17:

- **PR 9**: Windows tray Settings… and Check for updates (see above).
- **This PR** (`claude-handoff`): these handoff docs.

## Shared project files

Everything from the Claude project's shared folder that is safe for a public repo is in
[files/](files/):

- `files/snapmark-icon/`: the app icon (1024 px and preview) and the four colourful
  options (mint, ocean, paper, sunrise; SVG + 1024 px PNG, light and dark sheets). The
  shipped icon is already in `macos/` and `linux/`.
- `files/snapmark-icon-preview-macos26.png`: how the icon looks on macOS 26.
- `files/snapmark/handoff.md`: the earlier handoff notes (Linux decisions, session log).
- `files/screenshots/`: some of the bug-report screenshots Max sent during the work.

Left out on purpose:

- `mac-signing/` (signing .p12, its password and the Sparkle EdDSA private key). The repo
  is public. Their values already live in the repo's Actions secrets
  (`MACOS_SIGN_P12_BASE64`, `MACOS_SIGN_P12_PASSWORD`, `SPARKLE_ED_PRIVATE_KEY`), which
  can't be read back, so keep a private copy outside GitHub: without the Sparkle key, no
  future macOS update can be signed for existing installs.
- `snapmark/snapmark-clean.bundle`: a git bundle of the rewritten history (`master-clean`,
  9ee26f0), which is already part of main.
- The patch and bundle of this branch: they are this PR.
- The other screenshots, which showed unrelated personal details.

## Next steps

1. Test PR 9 on Windows, then merge it and tag a release (v0.3.1 or v0.4.0).
2. Delete merged `claude/*` branches (all but `claude/project-thread-0do2lx` are
   already in main).
3. Still open from earlier notes: monitors at non-100% scale or rotated are not supported
   on Linux (crops would be misplaced); large regions re-render on every drag frame
   (cache the static layer if dragging lags); the libcosmic Wayland key-code bug
   (`keys::PhysicalFix`) is not yet reported upstream.
4. Re-add the repo in the new Claude login, connect GitHub and install the Claude GitHub
   App on `other-max/snapmark` so cloud sessions can push branches.

## How to work on this repo (from memory, still current)

- Never merge through the GitHub API or web UI: GitHub then authors or commits the merge
  with Max's primary email. Build the merge commit locally as
  `Max <223002376+other-max@users.noreply.github.com>` and push it to main from Max's
  machine. Cloud sessions can't push main or tags.
- Commits are authored as `Max <223002376+other-max@users.noreply.github.com>`.
- Max develops locally in his own clone of the repo; prefer running code
  sessions there.
- Before reporting work done, run an adversarial review; the project is meant as OSS, so
  simplicity, best practices and docs matter.
- Max tests; Claude merges once a PR is tested and reviewed.
- Secret values are never committed. The signing and Sparkle secrets are already set as
  repo secrets.
