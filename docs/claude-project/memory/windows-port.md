---
name: Windows port of snapmark
description: Read before any Windows build, packaging or testing work on snapmark
---
- 2026-12-15 Max said start; he has no Windows machine, someone else will test. Keep it labelled EXPERIMENTAL (README, windows/README.md, release notes) until a Windows tester confirms. Don't merge PR #3 until then unless Max says otherwise.
- Design: src/platform/windows/ (GDI BitBlt capture, tray app + global hotkey default ctrl+shift+2, each capture is `snapmark --shot` like macOS, clipboard PNG + CF_DIB on white, notify-rust toasts show as "Windows PowerShell"). platform/layout.rs maps Windows pixel monitor positions to logical units and maps drag pointer through pixels. build.rs embeds windows/snapmark.ico (needs a Windows host). Unsigned: SmartScreen "More info → Run anyway".
- 2026-12-15 Max wants a Windows tester to test from a GitHub download. release.yml now makes a prerelease for tags with a suffix (v0.3.0-rc.1, Cargo version bumped on PR #3's branch). Cloud can't create tags (API refs write blocked too); Max pushed v0.3.0-rc.1 (8b361c1); prerelease published with the Windows exe for the Windows tester. After PR #7 (combined macOS/settings/updates) reaches main: merge main into PR #3, add tray "Settings…" (spawn --settings, reload config + hotkey on exit) and "Check for updates" (reuse src/updates.rs, open release page on Windows, check_for_updates key).
- 2026-12-16 Max: "Works beautifully on windows". Experimental label dropped (9d0f474); Max asked to fast-forward main to 9d0f474 from his machine.
- CI: workflow "Windows (experimental)" on windows-2025 uploads Snapmark-windows-x64.exe; release.yml attaches it on v* tags. Container can cross-check with `cargo clippy --target x86_64-pc-windows-msvc` (and aarch64-apple-darwin for macOS).
