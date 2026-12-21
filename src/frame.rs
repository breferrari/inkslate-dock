//! A frame on the card, a 1-bit or 2-bit BMP, drawn in the panel's inks.
//!
//! Each strip of rows is read into one buffer and split into three 1-bit
//! planes, one for each ink, since the panel call draws one colour of bits at
//! a time.

use dessen::{
    DSN_BITMAP_BW, DSN_BITMAP_CENTER, DSN_BLACK, DSN_DARK_GRAY, DSN_LIGHT_GRAY, DSN_WHITE, Error,
    dsn_bitmap, dsn_fill, dsn_fs_read_at,
};

/// The widest frame drawn, in pixels.
const WIDEST: usize = 1536;
/// The rows of the file read at once: two bits a pixel, a row padded to four
/// bytes.
const ROWS: usize = 2048;
/// A plane's strip, one bit a pixel: half of [`ROWS`], as a row is half as long.
const PLANE: usize = ROWS / 2;
/// The file header, the info header and four palette entries.
const HEADER: usize = 54 + 16;

const INKS: [i32; 3] = [DSN_LIGHT_GRAY, DSN_DARK_GRAY, DSN_BLACK];

fn word(head: &[u8; HEADER], at: usize) -> u32 {
    u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]])
}

/// Which plane a palette entry's pixels go to: none for paper.
fn plane(head: &[u8; HEADER], entry: usize) -> Option<usize> {
    let at = 54 + entry * 4;
    let light = (u32::from(head[at]) + u32::from(head[at + 1]) + u32::from(head[at + 2])) / 3;
    match light {
        0..=42 => Some(2),
        43..=127 => Some(1),
        128..=212 => Some(0),
        _ => None,
    }
}

/// Draws the 1-bit or 2-bit BMP at `path` from the panel's top-left corner, at its
/// own size.
///
/// [`Error::Io`] when the file cannot be read, [`Error::Format`] for one that
/// is not an uncompressed 1-bit or 2-bit BMP with its palette after the header,
/// [`Error::TooBig`] for one wider than 1,536 pixels.
#[inline(never)]
pub fn draw(path: &[u8]) -> Result<(), Error> {
    let mut head = [0u8; HEADER];
    let read = dsn_fs_read_at(path, 0, &mut head);
    if read < 0 {
        return Err(Error::from(read));
    }
    let (width, height) = (word(&head, 18) as i32, word(&head, 22) as i32);
    // At 26, one plane and one or two bits a pixel; at 30, no compression.
    let depth = word(&head, 26);
    if read != HEADER as i32
        || head[..2] != *b"BM"
        || (depth != 0x1_0001 && depth != 0x2_0001)
        || word(&head, 30) != 0
        || width <= 0
        || height == 0
        || !(-32767..=32767).contains(&height)
    {
        return Err(Error::Format);
    }
    let (width, rows) = (width as usize, height.unsigned_abs() as usize);
    if width > WIDEST {
        return Err(Error::TooBig);
    }
    let planes = [
        plane(&head, 0),
        plane(&head, 1),
        plane(&head, 2),
        plane(&head, 3),
    ];
    let gray = depth == 0x2_0001;
    let stride = if gray {
        width.div_ceil(16) * 4
    } else {
        width.div_ceil(32) * 4
    };
    let bytes = width.div_ceil(8);
    let per = (ROWS / stride).min(PLANE / bytes).max(1);
    // One bit a pixel: the ink is the darker palette entry's bit.
    let flip = if plane(&head, 0).is_some() { 0xff } else { 0 };
    let pixels = word(&head, 10);

    // For each plane, the four bits a byte of the file (four pixels) gives it.
    let mut bits = [[0u8; 256]; 3];
    for byte in 0..256usize {
        for pixel in 0..4 {
            if let Some(ink) = planes[(byte >> (6 - 2 * pixel)) & 3] {
                bits[ink][byte] |= 8 >> pixel;
            }
        }
    }

    dsn_fill(0, 0, width as i32, rows as i32, DSN_WHITE);
    let mut block = [0u8; ROWS];
    let mut strips = [[0u8; PLANE]; 3];
    let mut top = 0;
    while top < rows {
        let count = (rows - top).min(per);
        // A bottom-up file keeps its last row first.
        let first = if height < 0 { top } else { rows - top - count };
        let from = block.get_mut(..count * stride).ok_or(Error::TooBig)?;
        let got = dsn_fs_read_at(path, pixels.wrapping_add((first * stride) as u32), from);
        if got != (count * stride) as i32 {
            return Err(if got < 0 {
                Error::from(got)
            } else {
                Error::Format
            });
        }
        let mut used = [false; 3];
        for line in 0..count {
            let kept = if height < 0 { line } else { count - 1 - line };
            if !gray {
                let row = block.get(kept * stride..kept * stride + bytes);
                for (at, byte) in row.unwrap_or_default().iter().enumerate() {
                    let made = byte ^ flip;
                    strips[2][(line * bytes + at) % PLANE] = made;
                    used[2] |= made != 0;
                }
                continue;
            }
            let row = block.get(kept * stride..kept * stride + 2 * bytes);
            for (at, pair) in row.unwrap_or_default().chunks_exact(2).enumerate() {
                let (high, low) = (usize::from(pair[0]), usize::from(pair[1]));
                for ink in 0..3 {
                    let made = bits[ink][high] << 4 | bits[ink][low];
                    strips[ink][(line * bytes + at) % PLANE] = made;
                    used[ink] |= made != 0;
                }
            }
        }
        for ink in 0..3 {
            if used[ink] {
                dsn_bitmap(
                    0,
                    top as i32,
                    width as i32,
                    count as i32,
                    strips[ink].get(..count * bytes).unwrap_or_default(),
                    width as i32,
                    count as i32,
                    DSN_BITMAP_BW,
                    DSN_BITMAP_CENTER,
                    INKS[ink],
                    0,
                );
            }
        }
        top += count;
    }
    Ok(())
}
