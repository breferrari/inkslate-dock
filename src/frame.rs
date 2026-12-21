//! A 2-bit BMP on the card, drawn in the panel's four grays.
//!
//! Each strip of rows is read into one buffer and split into three 1-bit
//! planes, one for each ink, since the panel call draws one colour of bits at
//! a time.

use dessen::{
    DSN_BITMAP_BW, DSN_BITMAP_CENTER, DSN_BLACK, DSN_DARK_GRAY, DSN_LIGHT_GRAY, DSN_WHITE, Error,
    dsn_bitmap, dsn_fill, dsn_fs_read_at,
};

/// The widest frame drawn, in pixels: its row fits [`ROW`].
const WIDEST: usize = 1536;
/// A row of the file: two bits a pixel, padded to four bytes.
const ROW: usize = WIDEST / 4;
/// A plane's strip: as many rows as fit, one bit a pixel.
const PLANE: usize = 384;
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

/// Draws the 2-bit BMP at `path` from the panel's top-left corner, at its
/// own size.
///
/// [`Error::Io`] when the file cannot be read, [`Error::Format`] for one that
/// is not an uncompressed 2-bit BMP with its palette after the header,
/// [`Error::TooBig`] for one wider than 1,536 pixels.
#[inline(never)]
pub fn draw(path: &[u8]) -> Result<(), Error> {
    let mut head = [0u8; HEADER];
    let read = dsn_fs_read_at(path, 0, &mut head);
    if read < 0 {
        return Err(Error::from(read));
    }
    let (width, height) = (word(&head, 18) as i32, word(&head, 22) as i32);
    // At 26, one plane and two bits a pixel; at 30, no compression.
    if read != HEADER as i32
        || head[..2] != *b"BM"
        || word(&head, 26) != 0x2_0001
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
    let stride = width.div_ceil(16) * 4;
    let bytes = width.div_ceil(8);
    let per = (PLANE / bytes).max(1);
    let pixels = word(&head, 10);

    dsn_fill(0, 0, width as i32, rows as i32, DSN_WHITE);
    let mut row = [0u8; ROW];
    let mut strips = [[0u8; PLANE]; 3];
    let mut top = 0;
    while top < rows {
        let count = (rows - top).min(per);
        for strip in &mut strips {
            strip.fill(0);
        }
        for line in 0..count {
            // A bottom-up file keeps its last row first.
            let kept = if height < 0 {
                top + line
            } else {
                rows - 1 - top - line
            };
            let from = row.get_mut(..stride).ok_or(Error::TooBig)?;
            let got = dsn_fs_read_at(path, pixels.wrapping_add((kept * stride) as u32), from);
            if got != stride as i32 {
                return Err(if got < 0 {
                    Error::from(got)
                } else {
                    Error::Format
                });
            }
            for x in 0..width {
                let pair = (row[(x / 4) % ROW] >> (6 - 2 * (x % 4))) & 3;
                if let Some(ink) = planes[pair as usize] {
                    strips[ink][(line * bytes + x / 8) % PLANE] |= 0x80 >> (x % 8);
                }
            }
        }
        for (strip, ink) in strips.iter().zip(INKS) {
            let bits = strip.get(..count * bytes).unwrap_or_default();
            if bits.iter().any(|byte| *byte != 0) {
                dsn_bitmap(
                    0,
                    top as i32,
                    width as i32,
                    count as i32,
                    bits,
                    width as i32,
                    count as i32,
                    DSN_BITMAP_BW,
                    DSN_BITMAP_CENTER,
                    ink,
                    0,
                );
            }
        }
        top += count;
    }
    Ok(())
}
