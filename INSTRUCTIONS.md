# Developer Instructions (English)

MJ Fast Get DM is a segmented, resumable download manager written in Rust with a
Tauri 2 desktop UI and a Chromium MV3 browser extension. User-facing docs are in
Uzbek; this file is for contributors.

## Prerequisites

| Tool | Version | Notes |
|---|---|---|
| Rust | ≥ 1.77 (tested 1.97) | `rustup` recommended |
| Tauri CLI | 2.x | `cargo install tauri-cli --version "^2" --locked` |
| Windows | VS 2022 Build Tools (C++), WebView2 | |
| Linux | `libwebkit2gtk-4.1-dev libsoup-3.0-dev librsvg2-dev libxdo-dev libayatana-appindicator3-dev` | |
| macOS | Xcode Command Line Tools | |

No Node.js is required — the UI is plain HTML/CSS/JS served from `app/ui`.

## Workspace layout

```
crates/engine       library + `mjfg-cli` — probe, segmenter, workers, rate limiter, resume, manager
crates/storage      SQLite persistence (jobs, settings)
crates/native_host  `mjfg_ipc` lib (protocol) + `mjfg-native-host` bin (browser bridge)
app/src-tauri       Tauri app: commands, local IPC server, tray, event forwarding
app/ui              frontend (no build step)
extension           Chrome/Edge/Brave MV3 extension
installer           native-host registration scripts, NSIS hooks
scripts             build / dev / check / secret scan
```

`default-members` excludes the Tauri app, so `cargo test` works without WebKit;
use `--workspace` to include it.

## Common tasks

```bash
cargo test --workspace                         # all tests (unit + integration)
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
./scripts/check.sh                             # fmt + clippy + test + secret scan

cargo run -p mjfg-engine --bin mjfg-cli -- <URL> -o ./out -c 8
cd app/src-tauri && cargo tauri dev            # run the desktop app
pwsh scripts/build-windows.ps1                 # NSIS + MSI installers
```

Enable the pre-commit hook: `git config core.hooksPath .githooks`.

## Engineering rules

Read **GENETIC_CODE.md** before changing behaviour. It lists invariants (G-01…G-16),
each guarded by a named test. In short:

- TDD: write the failing test first; every bug fix comes with a regression test.
- `segmenter` stays pure (no IO). Disk/network live in `downloader`/`writer`.
- Never write outside `reserve → write_at → advance`; never mutate `cursor` directly.
- Keep `min_split_bytes ≥ 4 × MAX_WRITE`.
- All filenames go through `filename::sanitize` + `unique_path`.
- No secrets in the repo; the extension `key` is a *public* key.
- UI: `textContent` only, strict CSP, Tauri capability limited to `core:default`.
- Conventional Commits (`feat(engine): …`, `fix(app): …`).

## Integration test server

`crates/engine/tests/common/mod.rs` is a tiny HTTP/1.1 server supporting `Range`,
`ETag`, `Content-Disposition`, deliberate mid-stream disconnects (`drop_first_n`),
throttling (`chunk_delay`) and a no-range mode. Use it for any network behaviour test.

## Releasing

1. Update versions in `Cargo.toml` (workspace), `tauri.conf.json`, `extension/manifest.json`.
2. Add a `CHANGELOG.md` entry.
3. `git tag vX.Y.Z && git push origin vX.Y.Z` — `.github/workflows/release.yml`
   builds Windows installers and the extension zip into a draft release.

## Extension ID

The extension ID `cikgjbnlmhfejcbaaapbhdcknmocfhba` is derived from the public key in
`extension/manifest.json`. The matching private key was intentionally discarded; it is
not needed for unpacked loading. If you publish to the Chrome Web Store, the store
assigns its own key — update `installer/*` and `allowed_origins` accordingly.
