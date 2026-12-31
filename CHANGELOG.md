# Changelog

All notable changes to Tactus are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

Each release's notes are generated from its commits by `cargo xtask bump`; `cargo xtask changelog` previews the next one.

## [0.3.0] - 2026-11-07

### App

#### Added

- Add proxy support
- Try to fix Ynison
- Add My Wave settings, last wave, mood waves and generated music
- Add artist discography, concerts, similar artists and social links
- Add labels, concerts, genre artists and playlists, and paged landing lists
- Add presaves, wave pins, collective invites, trailers and similar sections
- Show credits, ISRC, disclaimers, chart positions and episode dates
- Resume dropped audio streams when network is lost
- Split Yandex provider into its own crate
- Make account and playlist identifiers provider-neutral
- Support several signed-in accounts per provider
- Show release notes in a read-only editbox when offering an update

#### Fixed

- Fix reporting plays to Yandex Music

### Winamp plugins

#### Added

- Add Yandex Music plugins for Winamp

## [0.2.1] - 2026-10-24

No user-facing changes.

## [0.2.0] - 2026-10-24

### App

#### Added

- Add Stop and My Wave keys
- Add a theme setting
- Capture shortcuts and hotkeys by pressing them
- Add a collapsible player, player menu and mini player
- Add book and podcast genres
- Open Yandex Music links in Tactus

## [0.1.0] - 2026-10-24

First release.

[0.3.0]: https://github.com/25k1/tactus/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/25k1/tactus/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/25k1/tactus/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/25k1/tactus/releases/tag/v0.1.0
