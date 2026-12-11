# Premium Wide native interface

The Wide Edition uses the native Windows title bar and egui for its toolbar, explorer, timer and session history, inspector, and settings drawer. The default client area is 1200 × 683 logical pixels. Windows adds the native title bar and frame. At narrow widths the toolbar can reopen the inspector. Pane widths remain adjustable while the app is open.

## Implementation map

- `src/app/dashboard.rs` draws the panes, clock card, timer controls, and real session history.
- `src/app/digital.rs` draws the timer mesh, reflection, digits, and checkpoint indicator. Animation reads the timer and does not change elapsed time.
- `src/app/theme.rs`, `widgets.rs`, and `overlays.rs` handle palettes, Windows fonts, native control feedback, modal actions, and the settings drawer. The backdrop uses dimming and the clock uses a mesh approximation of the reference’s perspective.
- `src/app/inspector.rs`, `icons.rs`, and `src/platform_icons.rs` display app totals and individual window titles separately. A bounded worker queries Windows icons with a short window-message timeout and an installed executable fallback. It frees temporary GDI handles and keeps paths and pixels in memory.

## Compatibility and testing

The app uses the original profile directory, settings table, and SQLite schema. The new drawer reads previous dark/light values and the draft branch’s Platinum preference. Reduced motion follows Windows until explicitly changed in Settings. Historical windows remain viewable with activity collection turned off. An executable path known from a live sample or a locally resolved installation can supply an icon. Unknown or removed applications use the generic window glyph.

Use a new directory in `RAJON_RUST_DATA_DIR` for manual verification, including recording. Run the formatting, Clippy, tests and startup commands in the README. Run the optional FFmpeg synthetic test and the Windows workflow release build. Verify screen recording only with explicit confirmation for that session.
