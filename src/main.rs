//! inkslate dock: shows the frame the inkslate host renders for this reader.
//!
//! The frame is a 2-bit BMP, fetched to the card and drawn from there a strip
//! of rows at a time in the panel's four grays, so it never sits in the
//! app's memory. A tap or Confirm fetches again, Previous and Next set the
//! frontlight, Back leaves.

#![no_std]
#![no_main]
#![forbid(unsafe_code)]

mod frame;

use dessen::app::{Need, has};
use dessen::http::Request;
use dessen::{
    DSN_ALIGN_CENTER, DSN_EV_BACK, DSN_EV_CONFIRM, DSN_EV_NEXT, DSN_EV_PREV, DSN_EV_TAP,
    DSN_FONT_BODY, Error, dsn_backlight, dsn_backlight_get, dsn_clear, dsn_fs_read, dsn_fs_read_at,
    dsn_fs_write, dsn_refresh, dsn_screen, dsn_text_box, dsn_wait_event, dsn_wifi_connect, ev_type,
    files,
};

dessen::stack!(16 * 1024);
dessen::main!(run);

/// The frontlight moves by this much for each press, of 100.
const LIGHT_STEP: i32 = 10;

/// Where the host is and how to ask it: the `dock` file in the app's folder,
/// the frame's address on its first line and the pull token on its second.
struct Settings {
    text: [u8; 512],
    length: usize,
}

impl Settings {
    fn load() -> Option<Settings> {
        let path = files::config("dock").ok()?;
        let mut text = [0u8; 512];
        let length = usize::try_from(dsn_fs_read(&path, &mut text)).ok()?;
        Some(Settings { text, length })
    }

    fn line(&self, number: usize) -> &[u8] {
        self.text
            .get(..self.length)
            .unwrap_or_default()
            .split(|byte| *byte == b'\n')
            .nth(number)
            .unwrap_or_default()
            .trim_ascii()
    }
}

/// One line in the middle of a cleared panel.
fn say(text: &[u8]) {
    let screen = dsn_screen();
    let (width, height) = ((screen >> 16) as i32, (screen & 0xffff) as i32);
    dsn_clear();
    dsn_text_box(
        16,
        height / 2 - 40,
        width - 32,
        80,
        text,
        DSN_FONT_BODY,
        DSN_ALIGN_CENTER,
        3,
        0,
    );
    dsn_refresh();
}

/// The two files a frame is kept in: the one shown, and the one the next
/// fetch writes, so a fetch that fails leaves the shown frame whole.
const SLOTS: [&str; 2] = ["frame-a.bmp", "frame-b.bmp"];

/// Which of [`SLOTS`] holds the frame shown last: the `shown` file in the
/// app's folder. `None` before the first frame.
fn shown() -> Option<usize> {
    let path = files::config("shown").ok()?;
    let mut slot = [0u8; 1];
    (dsn_fs_read(&path, &mut slot) == 1).then(|| usize::from(slot[0] == b'b'))
}

/// Whether two files on the card hold the same bytes.
fn same(left: &[u8], right: &[u8]) -> bool {
    let (mut mine, mut theirs) = ([0u8; 1024], [0u8; 1024]);
    let mut offset = 0;
    loop {
        let read = dsn_fs_read_at(left, offset, &mut mine);
        if read < 0 || read != dsn_fs_read_at(right, offset, &mut theirs) {
            return false;
        }
        if read == 0 {
            return true;
        }
        if mine[..read as usize] != theirs[..read as usize] {
            return false;
        }
        offset += read as u32;
    }
}

/// Draws the frame kept in `slot`.
fn paint(slot: usize) -> Result<(), Error> {
    let kept = files::cache(SLOTS[slot % 2])?;
    dsn_clear();
    frame::draw(&kept)?;
    dsn_refresh();
    Ok(())
}

/// Fetches the host's frame to the card and draws it, unless it is the one
/// on the panel already.
fn show(settings: &Settings, on_panel: Option<usize>) -> Result<usize, Error> {
    let slot = on_panel.map_or(0, |slot| 1 - slot);
    let kept = files::cache(SLOTS[slot])?;
    let mut bearer = [0u8; 160];
    let token = settings.line(1);
    let prefix = b"Bearer ";
    let length = prefix.len() + token.len();
    let value = bearer.get_mut(..length).ok_or(Error::TooBig)?;
    value[..prefix.len()].copy_from_slice(prefix);
    value[prefix.len()..].copy_from_slice(token);
    Request::get(settings.line(0))
        .header("Authorization", &bearer[..length])
        .save_to(&kept)?;
    if let Some(before) = on_panel {
        if same(&files::cache(SLOTS[before])?, &kept) {
            return Ok(before);
        }
    }
    paint(slot)?;
    let mark = files::config("shown")?;
    dsn_fs_write(&mark, if slot == 0 { b"a" } else { b"b" });
    Ok(slot)
}

fn why(error: Error) -> &'static [u8] {
    let touch = has(Need::Touch);
    match error {
        Error::Denied => b"The host refused this reader's token.",
        Error::Cancelled if touch => b"Stopped. Tap to try again.",
        Error::Cancelled => b"Stopped. Press Confirm to try again.",
        Error::Format | Error::TooBig => b"The host's frame is not one this dock draws.",
        _ if touch => b"The host did not answer. Tap to try again.",
        _ => b"The host did not answer. Press Confirm to try again.",
    }
}

/// Brings the panel up to the host's frame; a failure is said over a panel
/// with no frame, and leaves a frame that is there alone.
fn refresh(settings: &Settings, on_panel: Option<usize>) -> Option<usize> {
    let problem: &[u8] = if dsn_wifi_connect() >= 0 {
        match show(settings, on_panel) {
            Ok(slot) => return Some(slot),
            Err(error) => why(error),
        }
    } else if has(Need::Touch) {
        b"No Wi-Fi. Tap to try again."
    } else {
        b"No Wi-Fi. Press Confirm to try again."
    };
    if on_panel.is_none() {
        say(problem);
    }
    on_panel
}

fn light(change: i32) {
    // The answer's low byte is the brightness; the warmth is above it.
    let now = dsn_backlight_get();
    if now >= 0 {
        dsn_backlight(((now & 0xff) + change).clamp(0, 100), -1);
    }
}

fn run() -> i32 {
    let Some(settings) = Settings::load() else {
        say(b"No settings: put a dock file in this app's folder.");
        dsn_wait_event();
        return 0;
    };
    // The last frame at once, from the card; the host's comes over it.
    let mut on_panel = shown().filter(|slot| paint(*slot).is_ok());
    if on_panel.is_none() {
        say(b"Connecting to the inkslate host");
    }
    on_panel = refresh(&settings, on_panel);
    loop {
        match ev_type(dsn_wait_event()) {
            DSN_EV_BACK => return 0,
            DSN_EV_CONFIRM | DSN_EV_TAP => on_panel = refresh(&settings, on_panel),
            DSN_EV_PREV => light(-LIGHT_STEP),
            DSN_EV_NEXT => light(LIGHT_STEP),
            _ => {}
        }
    }
}
