# WikiCraft Build Log

## 2026-12-22 -- v0.4.2 (pre-release)

- **Gates** (`scripts/release.ps1`, clean clone): fmt, clippy `-D warnings`, 217 tests passed, 0 failed.
- **Checks on the shipped files**: checksums, MCP `initialize` and `tools/list`, window started and looked at. The installer was only listed, not run: WikiCraft is installed on the build machine.
- **Found**: the window never painted its background, so light mode depended on the skin. Fixed before publishing.
- **Failed first run**: a `CARGO_TARGET_DIR` left over from another build sent the exes elsewhere, while this script expects `target\release`. Do not set that variable for this repo.
- **Result**: GitHub release v0.4.2; asset digests on GitHub match the local files.
