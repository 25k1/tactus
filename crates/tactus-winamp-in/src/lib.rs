#![expect(clippy::missing_safety_doc, reason = "only Winamp calls the exports, following its SDK")]

mod host;
mod info;
mod library;
mod playback;
mod prefetch;
mod progress;

use std::ffi::{CStr, c_char, c_int};
use std::ptr::null_mut;
use std::time::Duration;
use tactus_api::Track;
use tactus_winamp::bridge::{self, GENERAL_MODULE, SHOW_SETTINGS, ShowSettings};
use tactus_winamp::sdk::*;
use tactus_winamp::text::{text, text_with};
use tactus_winamp::{DESCRIPTION, VERSION, guard, tracks, wide, winamp};
use windows_sys::Win32::Foundation::HWND;

const EXTENSIONS: &[u8] = b"\0\0";
const INFO_WAIT: Duration = Duration::from_secs(3);

pub static MODULE: Exported<InModule> = Exported::new(InModule {
    version: IN_VER,
    description: DESCRIPTION.as_ptr().cast_mut().cast(),
    main_window: null_mut(),
    instance: null_mut(),
    extensions: EXTENSIONS.as_ptr().cast_mut().cast(),
    seekable: 1,
    flags: IN_MODULE_FLAG_USES_OUTPUT_PLUGIN,
    config: Some(config),
    about: Some(about),
    init: Some(init),
    quit: Some(quit),
    file_info: Some(file_info),
    info_box: Some(info_box),
    is_our_file: Some(is_our_file),
    play: Some(play),
    pause: Some(pause),
    unpause: Some(unpause),
    is_paused: Some(is_paused),
    stop: Some(stop),
    length: Some(length),
    output_time: Some(output_time),
    set_output_time: Some(set_output_time),
    set_volume: Some(set_volume),
    set_pan: Some(set_pan),
    sa_vsa_init: None,
    sa_vsa_deinit: None,
    sa_add_pcm: None,
    sa_get_mode: None,
    sa_add: None,
    vsa_add_pcm: None,
    vsa_get_mode: None,
    vsa_add: None,
    vsa_set_info: None,
    dsp_is_active: None,
    dsp_do_samples: None,
    eq_set: Some(eq_set),
    set_info: None,
    out: null_mut(),
    service: null_mut(),
    reserved: [null_mut(); 32],
});

#[unsafe(no_mangle)]
pub extern "C" fn winampGetInModule2() -> *mut InModule {
    MODULE.get()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn winampGetExtendedFileInfoW(
    file: *const u16,
    field: *const c_char,
    target: *mut u16,
    capacity: c_int,
) -> c_int {
    guard("winampGetExtendedFileInfoW", 0, || {
        let Some(track) = track_id(file).and_then(|id| library::lookup(&id)) else {
            return 0;
        };
        // SAFETY: Winamp passes the field name as a NUL-terminated string, and null was ruled out.
        let field = if field.is_null() { "" } else { unsafe { CStr::from_ptr(field) }.to_str().unwrap_or_default() };
        let Some(value) = field_value(&track, field) else {
            return 0;
        };
        // SAFETY: Winamp gives a `target` buffer of `capacity` units; `write` ignores null and zero.
        unsafe { wide::write(target, capacity.max(0) as usize, &value) };
        1
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tactusRememberTracks(data: *const u8, length: usize) {
    guard("tactusRememberTracks", (), || {
        if data.is_null() {
            return;
        }
        // SAFETY: the general plugin sends a live JSON buffer of `length` bytes, and null was ruled out.
        let bytes = unsafe { std::slice::from_raw_parts(data, length) };
        if let Ok(tracks) = serde_json::from_slice::<Vec<Track>>(bytes) {
            library::remember(tracks);
        }
    });
}

fn field_value(track: &Track, field: &str) -> Option<String> {
    let value = match field.to_ascii_lowercase().as_str() {
        "artist" | "albumartist" => track.artist.clone(),
        "title" => track.full_title(),
        "album" => track.album.clone(),
        "genre" => track.genre.clone(),
        "year" if track.year > 0 => track.year.to_string(),
        "length" if track.duration_ms > 0 => track.duration_ms.to_string(),
        "type" => "0".to_owned(),
        "family" => text("winamp-title"),
        _ => return None,
    };
    (!value.is_empty()).then_some(value)
}

fn track_id(file: *const u16) -> Option<String> {
    // SAFETY: Winamp passes file names as null or NUL-terminated strings.
    tracks::id(&unsafe { wide::read(file) })
}

fn requested(file: *const u16, wait: Duration) -> Option<Track> {
    // SAFETY: Winamp passes file names as null or NUL-terminated strings.
    let location = unsafe { wide::read(file) };
    if location.is_empty() {
        return playback::current();
    }
    let id = tracks::id(&location)?;
    if wait.is_zero() { library::lookup(&id) } else { library::track_within(&id, wait) }
}

unsafe extern "C" fn init() {
    guard("init", (), || {
        let store = tactus_winamp::prepare(host::Host::get().winamp());
        library::init(store);
    });
}

unsafe extern "C" fn quit() {
    guard("quit", (), || {
        playback::stop();
        tactus_net::shutdown();
    });
}

unsafe extern "C" fn config(parent: HWND) {
    // SAFETY: the export has the ShowSettings signature that gen_yandex.dll defines.
    guard("config", (), || match unsafe { bridge::function::<ShowSettings>(GENERAL_MODULE, SHOW_SETTINGS) } {
        // SAFETY: `show` is gen_yandex's tactusShowSettings, and gen_yandex stays loaded while Winamp runs.
        Some(show) => unsafe { show(parent as isize) },
        None => winamp::message(parent, &text("winamp-general-missing")),
    });
}

unsafe extern "C" fn about(parent: HWND) {
    guard("about", (), || {
        winamp::message(parent, &text_with("winamp-about", &[("version", VERSION)]));
    });
}

unsafe extern "C" fn file_info(file: *const u16, title: *mut u16, length: *mut c_int) {
    guard("file_info", (), || {
        let track = requested(file, Duration::ZERO);
        let name = match &track {
            Some(track) => tracks::display(track),
            // SAFETY: Winamp passes file names as null or NUL-terminated strings.
            None => unsafe { wide::read(file) },
        };
        if !name.is_empty() {
            // SAFETY: the SDK gives a title buffer of GETFILEINFO_TITLE_LENGTH units; `write` ignores null.
            unsafe { wide::write(title, GETFILEINFO_TITLE_LENGTH, &name) };
        }
        if !length.is_null() {
            // SAFETY: `length` was checked to be non-null and points at Winamp's int.
            unsafe { *length = track.as_ref().map_or(-1, tracks::length_ms) };
        }
    });
}

unsafe extern "C" fn info_box(file: *const u16, parent: HWND) -> c_int {
    guard("info_box", INFOBOX_UNCHANGED, || {
        if let Some(track) = requested(file, INFO_WAIT) {
            info::show(parent, &track);
        }
        INFOBOX_UNCHANGED
    })
}

unsafe extern "C" fn is_our_file(file: *const u16) -> c_int {
    guard("is_our_file", 0, || c_int::from(track_id(file).is_some()))
}

unsafe extern "C" fn play(file: *const u16) -> c_int {
    guard("play", -1, || match track_id(file) {
        Some(id) => {
            playback::play(id);
            0
        }
        None => -1,
    })
}

unsafe extern "C" fn pause() {
    guard("pause", (), || {
        playback::set_paused(true);
    });
}

unsafe extern "C" fn unpause() {
    guard("unpause", (), || {
        playback::set_paused(false);
    });
}

unsafe extern "C" fn is_paused() -> c_int {
    guard("is_paused", 0, || c_int::from(playback::is_paused()))
}

unsafe extern "C" fn stop() {
    guard("stop", (), || {
        playback::stop();
    });
}

unsafe extern "C" fn length() -> c_int {
    guard("length", -1, playback::length_ms)
}

unsafe extern "C" fn output_time() -> c_int {
    guard("output_time", 0, || {
        let time = playback::output_time();
        prefetch::consider(time, playback::length_ms());
        time
    })
}

unsafe extern "C" fn set_output_time(position: c_int) {
    guard("set_output_time", (), || {
        playback::seek(position);
    });
}

unsafe extern "C" fn set_volume(volume: c_int) {
    guard("set_volume", (), || {
        playback::set_volume(volume);
    });
}

unsafe extern "C" fn set_pan(pan: c_int) {
    guard("set_pan", (), || {
        playback::set_pan(pan);
    });
}

unsafe extern "C" fn eq_set(_on: c_int, _data: *mut c_char, _preamp: c_int) {}
