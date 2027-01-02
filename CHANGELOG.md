# Changelog

All notable changes to Tactus are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

Each release's notes are generated from its commits by `cargo xtask bump`; `cargo xtask changelog` previews the next one.

## [0.7.0] - 2027-01-02

### App

#### Added

- Name downloads per kind, keep playlists in their own folder and cancel downloads

### Winamp plugins

#### Added

- Set download quality, file names and parallel downloads
- Cancel downloads, say their status and download a whole list

## [0.6.0] - 2027-01-01

### App

#### Added

- Show the release date of albums
- Name history days and count every section of a page

### Winamp plugins

#### Added

- Browse for the download folder

#### Fixed

- Play the chosen song when another one is paused
- Select the place of the page the browser reopens on
- Stop announcing a place the browser has moved away from

## [0.5.0] - 2026-12-31

### App

#### Added

- Show the song an FM station plays and open station links

#### Fixed

- Play HLS segments of packed ADTS audio
- Start lossless MP4 tracks without waiting for the whole file

## [0.4.0] - 2026-12-31

### App

#### Breaking changes

- Request real 320 kbps and drop the yandex-music crate

#### Added

- Report plays through /plays with their context
- Sync podcast and audiobook progress with the account
- Bookshelf, continue listening and about texts for spoken word
- Kids catalogue under Podcasts
- Playlist covers and playlist order
- Search inside a playlist
- Liked waves
- Album and podcast charts
- Search history from the account
- Waves and concerts in search results
- Share waves by link
- List joint wave rooms
- Home page from the landing skeleton
- Album, artist and For You extras
- Edit the title and artist of uploaded tracks
- Account details and family invites
- Create, join, rename and leave joint waves
- Read the yearly recap as text
- Spin the wheel of waves
- Unique menu access keys and a Wave menu
- Key hints in context menus and account keys in the keymap
- Dislike toggles
- Fuller player and tray menus
- Announcement kinds for accounts, updates and the clipboard
- Show the playback speed in the player bar
- Voice model changes wait for OK
- Warn about global hotkey conflicts
- Recent places and number keys that jump in the track
- Live HLS with AAC, master playlists and bounded memory
- FM radio stations and their live streams
- FM radio in the app
- Ynison v2 with v1 fallback, full remote controls and handover
- Show the notes of every skipped release

#### Fixed

- Read My Wave presets from the result wrapper
- Send like and dislike requests ourselves
- Play lossless tracks served as FLAC in MP4
- Save lossless downloads as native FLAC
- Keep changes made while Settings is open
- Upload tracks without the sign-in token
- Report unreadable responses instead of empty pages
- Align play reports, wave feedback and queues with api.
- Keep long streams on disk instead of in memory
- Refuse stub files from the download-info fallback
- Don't announce empty download batches
- Wait for the stream length before opening MP4 audio
- Parent child dialogs to the Settings window
- Report failures to open files and change system settings
- Unique access key for Settings in the Russian Winamp menu
- Seek on the audio thread instead of the UI thread

#### Performance

- Read library marks from library/all-ids
- Render the tray icon once
- Write settings at most every two seconds
- Update only changed list rows
- Clone settings once per change
- Show the window before the rest of startup

### Winamp plugins

#### Added

- 24-bit output for 24-bit lossless tracks
- More places, forward and the Enter hint in the browser
- Filter, recent places and remembered page in the browser
- Lyrics and credits in file info
- Add to playlist from the browser
- My Wave settings
- Several accounts with switching
- Copy and show the current track from the menu and hotkeys
- Copy link, pin and presave in the browser menu
- Resume podcasts and audiobooks where they stopped
- Downloads from the browser, the menu and hotkeys
- About this page in the browser
- Say the item count when a page loads
- FM radio in the music browser

#### Fixed

- Stop playback without freezing Winamp
- Keep panics from taking Winamp down
- Unload the plugins cleanly
- Stop aliasing the dialog page during nested messages
- Stop parallel enqueues from overwriting each other
- Send My Wave feedback with each track's own batch
- Play generated music stations
- Honour SOCKS5 in Winamp's proxy setting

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

[0.7.0]: https://github.com/25k1/tactus/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/25k1/tactus/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/25k1/tactus/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/25k1/tactus/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/25k1/tactus/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/25k1/tactus/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/25k1/tactus/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/25k1/tactus/releases/tag/v0.1.0
