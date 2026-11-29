# Changelog

## [1.2.0] - 2026-11-29

- Manual refresh: Ctrl+L or `:refresh` forces one fresh sync round-trip, so
  messages sent from another client show up without waiting on the loop.
- Help is organized into sections (Navigation, Messages, Rooms & sync, Help;
  Sync, Rooms, People, Session for commands) and scrolls with j/k instead of
  overflowing on short terminals.
- Sync status in the chat header: syncing, online with "synced Xs ago",
  stale when no sync has landed for a while, degraded, connecting.
- Failed sends stay in the timeline as undelivered, with `t` to retry and
  `dd` to delete, instead of a popup and a lost message.

## [1.0.2] - 2026-09-19

- Fix macOS release builds by including the URL parsing dependency on every platform.

## [1.0.1] - 2026-09-19

- Add optional captions to file uploads and accept pasted file paths and `file://` URIs.
- Allow pasted or directly typed emoji in the reaction dialog.
- Add a Cachix binary cache and reduce unnecessary inputs to Nix builds.
