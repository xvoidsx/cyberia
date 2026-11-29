# Changelog

## [1.3.0] - 2026-11-29

- The wired, all over: eleven effects in the nightshadeNeon register —
  room-enter glitch (messages resolve out of scrambled katakana),
  channel-change static (one frame of TV static on room switch), a
  katakana rain sweep on room switch, decrypt-resolve (an encrypted
  message lands as scrambling glyphs settling into plaintext), a send
  transmit pulse, mention flare (the room name flares pink for a
  second when someone @s you), shimmering borders on the command
  palette and help popup, a breathing sync light, a typing waveform
  instead of dots, idle rain after 60s with no input, and a short
  "connecting to the wired" boot sequence on launch.
- Every effect is garnish, never a gate: they touch only the rendered
  frame, never the message buffer, and are grapheme-aware — a wide
  char is never split, and the exact original text always comes back
  when the effect ends. `:effects` or `effects = false` in config.toml
  turns them all off (default on).
- Fix signing in after `:logout`: the data dir is now created in the
  login path, so sign-in no longer fails with "No such file or
  directory", and a failed sign-in returns to the sign-in form instead
  of a blank screen.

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
