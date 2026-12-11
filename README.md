# Rajon Tracker for Windows

Rajon Tracker records project and exam time in a local SQLite database. This Rust desktop port follows [Rajon Tracker 2.0](https://github.com/AzizulHakim00/Rajon-Tracker-2.0).

- Create and search projects, link local files, and view session history.
- Start, pause, resume, and finish a timer. The timer pauses when Windows is idle and checkpoints active time every five seconds for crash recovery.
- Use an exam project to lock the timer after the exam is finished. An interrupted exam can be continued.
- Enable foreground activity in Settings to save app names and visible window titles while a timer runs. The dashboard summarizes recorded activity by app.
- Export project reports to Excel or PDF. Use Settings to back up your database.
- Start screen recording from a running session. Each capture requires confirmation and saves a local H.264 MP4 without audio. Pausing or ending the timer stops capture.

## Wide Edition

The native dashboard uses three resizable panes. The project explorer stays on the left, the session clock and history share the center, and the inspector shows recorded applications, individual window titles, or linked files. At narrow widths, use **Inspector** in the toolbar to reopen the right pane.

Use **Appearance** or **Settings** to preview Obsidian, Porcelain, or Platinum. Save applies the selected palette and settings. Cancel restores the previous preference. Older dark and light profiles open in Obsidian and Porcelain respectively. Reduced motion follows Windows until you set a preference in the app.

The inspector uses installed Windows icons. It resolves historical application names when the corresponding executable is available and otherwise shows a generic window icon. Paths and icon pixels stay in memory. Foreground activity remains optional, and reports store existing session and activity data in their original format.

## Run from source

Use Windows 11 x64, Rust stable, and the MSVC C++ build tools.

```powershell
cargo run --locked
```

Download the portable x64 executable from the successful Windows checks run under **Artifacts**, or run `cargo build --locked --release` to build `target/release/rajon-tracker.exe`. The Windows checks workflow also uploads the executable after a successful run.

Screen recording requires FFmpeg with the `gdigrab` input and `libx264` encoder. Put `ffmpeg.exe` alongside the tracker, make it available on PATH, or set `RAJON_TRACKER_FFMPEG` to its absolute path. [FFmpeg downloads](https://ffmpeg.org/download.html#build-windows)

## Local data and migration

The Rust edition uses `%LOCALAPPDATA%\Rajon Tracker Rust`. Set `RAJON_RUST_DATA_DIR` to choose a different directory.

To bring over projects, settings, and history, use **Back up database** in the Python app. With the Rust edition closed, copy the backup to the Rust data directory as `rajon_tracker.db`. If the Rust profile already has sessions, back it up before replacing its database. Linked files keep their original paths. Existing exports and recordings can be copied separately.

Foreground activity is off for new profiles. Reports include recorded window titles. AI-related labels are based on app names and titles.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --self-test
```

For interactive checks, set `RAJON_RUST_DATA_DIR` to a new empty directory in the same PowerShell session before running the executable. The self-test uses a temporary profile and exercises the timer and both export formats. Regression tests cover exam completion, foreground activity, crash recovery, and database migration. With FFmpeg available, run `cargo test --locked saves_synthetic_video -- --ignored` to exercise video finalization using generated frames.
