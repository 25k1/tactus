# Tactus

An accessible music player.

Tactus currently supports Yandex Music only.

> **Disclaimer:** Tactus is an unofficial client and is not affiliated with or endorsed by Yandex. It comes with no warranty, so use it at your own risk. I have used it daily for a long time without any problems.

## Download

Get `tactus.exe` from the [latest release](https://github.com/25k1/tactus/releases/latest). It's portable: put it in any folder you can write to and run it. Settings and downloads are kept next to it.

## Sign in

Choose **Get verification code**, open the verification page, enter the code, and Tactus signs in automatically.

## Help

Press **F1** in Tactus to see all keyboard shortcuts.

## Downloads

Tracks, albums, playlists and your liked tracks download as tagged files into the **Download folder** set under **Settings → Downloads**. Each kind has its own file name pattern, where `/` starts a folder and `{artist}`, `{album}`, `{title}`, `{number}`, `{year}`, `{genre}` and `{playlist}` are filled in. By default single tracks go to `{artist}/{title}`, albums to `{artist}/{number} {title}`, and playlists and liked tracks to `{playlist}/{number} {artist} - {title}`, next to a `.m3u8` playlist file.

Tracks you already have are not downloaded again. When a playlist's order changes, its numbered files are renamed to match, and files of tracks removed from it are kept. Several tracks download at once (**Simultaneous downloads**, 1 to 5). **Delete** on the Downloads page cancels the selected download, and **Cancel all downloads** in the Track menu stops them all. A batch is summed up when it is done, and a single track is announced by name.

## Winamp plugins

Tactus also comes as two plugins for Winamp 5.x, so you can play Yandex Music in Winamp with its equalizer, DSP plugins, visualizations and global hotkeys.

1. Get `tactus-…-winamp-plugins.zip` from the [latest release](https://github.com/25k1/tactus/releases/latest).
2. Close Winamp, copy `in_yandex.dll` and `gen_yandex.dll` into Winamp's `Plugins` folder, and start Winamp again.
3. Open Winamp's main menu with **Alt+F**, choose **Yandex Music**, then **Settings**.
4. Choose **Sign in**. The plugin copies a code to the clipboard and opens the verification page; enter the code there and the plugin signs in by itself.
5. Open the music browser from the same submenu with **Open Yandex Music**.

In the Yandex Music window you can search, browse My Wave stations, FM radio, your collection, playlists, podcasts, history, concerts and search history, play, enqueue or play next anything you find, and add tracks, albums and playlists to a playlist of your own. Press **Enter** to play or open the selected item, **Backspace** or **Alt+Left** to go back, **Alt+Right** to go forward again, **F7** for recent places, **Ctrl+Shift+E** to filter the list, **Ctrl+F** to search, **F5** to refresh, and the context menu key for more actions, such as downloading, copying a link, pinning to your collection and presaving an upcoming album. **Download the whole list** in the context menu downloads every track of the open section. Downloads are tagged files in **Music\Yandex Music**, or the folder set under **Settings → Downloads…**, which also sets their quality, the file name patterns for tracks, albums and playlists (the same as in the app, with a `.m3u8` file for playlists) and how many download at once. History lists the last ten days you listened on, one section per day. **About this page** shows what the open page says about itself, such as an artist's biography or a playlist's description. A Yandex Music link pasted into the search box opens what it points to, and a radio.yandex.ru station link plays that FM station. While an FM station plays, Winamp shows the station and the song it is playing.

My Wave keeps adding tracks to the Winamp playlist while it plays and tells Yandex which tracks you finished or skipped. The **Yandex Music** submenu, and **Preferences → Global Hotkeys**, also let you start My Wave, choose its character, mood and language with **My Wave settings**, like or dislike the current track, start a wave from it, copy its link, show it in the music browser, download it, cancel downloads or hear their status, hear what is playing now, and switch to the next saved account.

**Settings** in the **Yandex Music** submenu, the **Settings** button in the Yandex Music window, or **Configure** for either plugin under **Preferences → Plug-ins**, sets the streaming quality and the plugin language, signs you in or out, adds more accounts and switches between them, and lists the actions you can give global hotkeys. **File info** (**Alt+3**) on a Yandex Music track shows its full details and credits, then its lyrics, with buttons to copy its link or open it in your browser.

With **Lossless** quality, 24-bit tracks play as 24-bit when **Preferences → Playback → Allow 24-bit** is on. The plugin reads that option from Winamp's saved settings when a track starts.

Podcast episodes and audiobook chapters start where you stopped them, here or in another Yandex Music app, and the plugin saves your place when you stop or switch tracks.

Yandex Music tracks are saved in Winamp playlists as `yandexmusic://` links, and **Play URL** (**Ctrl+L**) accepts music.yandex.ru track links. The plugins use Winamp's proxy setting and keep their sign-in in `Plugins\tactus-yandex` inside Winamp's settings folder.

## Build from source

You need Windows, [rustup](https://rustup.rs), and Visual Studio with the C++ desktop workload, its CMake tools and LLVM (clang). `rust-toolchain.toml` selects the Rust version. The xtask finds Visual Studio itself, so a plain command prompt is enough:

- `cargo xtask release` builds `target\release\tactus.exe`.
- `cargo xtask plugins` builds the Winamp plugins into `target\i686-pc-windows-msvc\plugin`.
- `cargo xtask ci` checks formatting, then runs clippy and the tests.
- `cargo xtask cargo <args>` runs any other cargo command with the same environment.

## Releasing

Release notes are generated from [Conventional Commits](https://www.conventionalcommits.org/):

- `feat`, `fix` and `perf` commits appear under Added, Fixed and Performance. A `!` after the type, or a `BREAKING CHANGE:` footer, lists the commit under Breaking changes. Other types (`refactor`, `build`, `ci`, `docs`, `test`, `style`, `chore`) never appear.
- A `winamp` scope puts the commit under Winamp plugins; everything else goes under App.
- The subject is the note. A `Changelog: <text>` line in the commit body replaces it with user-facing text, and `Changelog: skip` leaves the commit out.

`cargo xtask changelog` previews the next release. `cargo xtask bump` suggests the version (before 1.0, breaking changes and features raise the minor version, and fixes the patch), writes its section into `CHANGELOG.md` and waits while you edit it, then commits and tags. `cargo xtask bump --push` also pushes the commit and the tag, which is all a release takes: CI builds it and uses that section as the release notes. `cargo xtask bump 1.0.0` picks the version yourself.

## License

MIT
