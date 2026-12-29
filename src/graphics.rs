use std::collections::HashMap;
use std::io::Read;

use base64::Engine;
use flate2::read::ZlibDecoder;

/// Decoded BGRA8 premultiplied image ready for Direct2D GPU upload.
#[derive(Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// An image anchored to an absolute logical line (`history_size + screen_row`)
/// so viewport resizes, scrollback, and wheel scrolling never drift it off its text.
#[derive(Clone, Debug)]
pub struct ImagePlacement {
    pub image_id: u32,
    pub abs_row: i32,
    pub col: usize,
    pub cols: usize,
    pub rows: usize,
}

/// Computes visual row inside `[0, screen_lines)` from an absolute logical row.
#[inline]
pub fn visual_row_for(abs_row: i32, history_size: usize, display_offset: i32) -> i32 {
    abs_row - (history_size as i32) + display_offset
}

/// Returns true if any row of an image placement intersects `[0, screen_lines)`.
#[inline]
pub fn is_placement_visible(vis_row: i32, rows: usize, screen_lines: usize) -> bool {
    vis_row + (rows as i32) > 0 && vis_row < screen_lines as i32
}

#[derive(Default)]
struct PendingKittyChunk {
    id: u32,
    explicit_id: bool,
    action: char,
    format: u32,
    transmission: char,
    compression: char,
    src_w: u32,
    src_h: u32,
    cols: usize,
    rows: usize,
    quiet: u8,
    no_cursor_move: bool,
    payload: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct PendingPlacement {
    pub image_id: u32,
    pub cols: usize,
    pub rows: usize,
    pub img_w: u32,
    pub img_h: u32,
    pub advance_rows: usize,
}

/// Ordered stream events so images are anchored at the EXACT cursor position before subsequent VT moves!
pub enum StreamEvent {
    VtBytes(Vec<u8>),
    PlaceImage(PendingPlacement),
    ClearImages,
}

pub struct ProcessOutput {
    pub events: Vec<StreamEvent>,
    pub pty_replies: Vec<Vec<u8>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Normal,
    Esc,
    KittyApc,
    KittyApcEsc,
    OscStart,
    OscIterm,
    OscItermEsc,
    DcsStart,
    Sixel,
    SixelEsc,
}

/// Intercepts Kitty Graphics (`ESC _ G ...`), iTerm2 (`ESC ] 1337;File=...`), and Sixel (`ESC P ... q ...`)
/// while preserving exact byte/cursor ordering relative to all regular VT sequences.
pub struct GraphicsInterceptor {
    state: ParseState,
    buf: Vec<u8>,
    pending_kitty: Option<PendingKittyChunk>,
    next_auto_id: u32,
    pub images: HashMap<u32, DecodedImage>,
    pub placements: Vec<ImagePlacement>,
}

impl GraphicsInterceptor {
    pub fn new() -> Self {
        Self {
            state: ParseState::Normal,
            buf: Vec::with_capacity(4096),
            pending_kitty: None,
            next_auto_id: 1,
            images: HashMap::new(),
            placements: Vec::new(),
        }
    }

    pub fn clear_placements(&mut self) {
        self.placements.clear();
    }

    fn flush_vt(vt_cur: &mut Vec<u8>, out: &mut ProcessOutput) {
        if !vt_cur.is_empty() {
            out.events.push(StreamEvent::VtBytes(std::mem::take(vt_cur)));
        }
    }

    pub fn feed(&mut self, input: &[u8]) -> ProcessOutput {
        let mut out = ProcessOutput {
            events: Vec::new(),
            pty_replies: Vec::new(),
        };
        let mut vt_cur = Vec::with_capacity(input.len());

        for &b in input {
            match self.state {
                ParseState::Normal => {
                    if b == 0x1B {
                        self.state = ParseState::Esc;
                    } else {
                        vt_cur.push(b);
                    }
                }
                ParseState::Esc => {
                    if b == b'_' {
                        Self::flush_vt(&mut vt_cur, &mut out);
                        self.buf.clear();
                        self.state = ParseState::KittyApc;
                    } else if b == b']' {
                        self.buf.clear();
                        self.state = ParseState::OscStart;
                    } else if b == b'P' {
                        Self::flush_vt(&mut vt_cur, &mut out);
                        self.buf.clear();
                        self.state = ParseState::DcsStart;
                    } else {
                        vt_cur.push(0x1B);
                        vt_cur.push(b);
                        self.state = ParseState::Normal;
                    }
                }
                ParseState::KittyApc => {
                    if b == 0x1B {
                        self.state = ParseState::KittyApcEsc;
                    } else if b == 0x07 {
                        self.finish_kitty(&mut out);
                        self.state = ParseState::Normal;
                    } else {
                        self.buf.push(b);
                    }
                }
                ParseState::KittyApcEsc => {
                    if b == b'\\' {
                        self.finish_kitty(&mut out);
                        self.state = ParseState::Normal;
                    } else {
                        self.buf.push(0x1B);
                        self.buf.push(b);
                        self.state = ParseState::KittyApc;
                    }
                }
                ParseState::OscStart => {
                    self.buf.push(b);
                    const PREFIX: &[u8] = b"1337;File=";
                    if self.buf.len() == PREFIX.len() && self.buf.as_slice() == PREFIX {
                        Self::flush_vt(&mut vt_cur, &mut out);
                        self.buf.clear();
                        self.state = ParseState::OscIterm;
                    } else if b == 0x07 || b == 0x1B || !PREFIX.starts_with(&self.buf) {
                        // Regular OSC (title, hyperlink, palette, etc.) — forward untouched!
                        vt_cur.push(0x1B);
                        vt_cur.push(b']');
                        vt_cur.extend_from_slice(&self.buf);
                        self.buf.clear();
                        self.state = ParseState::Normal;
                    }
                }
                ParseState::OscIterm => {
                    if b == 0x07 {
                        self.finish_iterm(&mut out);
                        self.state = ParseState::Normal;
                    } else if b == 0x1B {
                        self.state = ParseState::OscItermEsc;
                    } else {
                        self.buf.push(b);
                    }
                }
                ParseState::OscItermEsc => {
                    if b == b'\\' {
                        self.finish_iterm(&mut out);
                        self.state = ParseState::Normal;
                    } else {
                        self.buf.push(0x1B);
                        self.buf.push(b);
                        self.state = ParseState::OscIterm;
                    }
                }
                ParseState::DcsStart => {
                    self.buf.push(b);
                    if b == b'q' {
                        self.state = ParseState::Sixel;
                    } else if b == 0x1B || self.buf.len() > 32 {
                        vt_cur.push(0x1B);
                        vt_cur.push(b'P');
                        vt_cur.extend_from_slice(&self.buf);
                        self.buf.clear();
                        self.state = ParseState::Normal;
                    }
                }
                ParseState::Sixel => {
                    if b == 0x1B {
                        self.state = ParseState::SixelEsc;
                    } else {
                        self.buf.push(b);
                    }
                }
                ParseState::SixelEsc => {
                    if b == b'\\' {
                        self.finish_sixel(&mut out);
                        self.state = ParseState::Normal;
                    } else {
                        self.buf.push(0x1B);
                        self.buf.push(b);
                        self.state = ParseState::Sixel;
                    }
                }
            }
        }

        Self::flush_vt(&mut vt_cur, &mut out);
        out
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_auto_id;
        self.next_auto_id = self.next_auto_id.wrapping_add(1).max(1);
        id
    }

    fn finish_iterm(&mut self, out: &mut ProcessOutput) {
        let raw = std::mem::take(&mut self.buf);
        let colon = match raw.iter().position(|&c| c == b':') {
            Some(p) => p,
            None => return,
        };
        let meta = String::from_utf8_lossy(&raw[..colon]);
        let b64_bytes = &raw[colon + 1..];

        let mut cols = 0usize;
        let mut rows = 0usize;
        for pair in meta.split(';') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "width" => cols = v.trim_end_matches("px").parse().unwrap_or(0),
                    "height" => rows = v.trim_end_matches("px").parse().unwrap_or(0),
                    _ => {}
                }
            }
        }

        let clean_b64: Vec<u8> = b64_bytes.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        let bytes = match base64::engine::general_purpose::STANDARD.decode(&clean_b64) {
            Ok(b) => b,
            Err(_) => return,
        };
        if let Some((w, h, bgra)) = decode_kitty_pixels(&bytes, 100, 0, 0) {
            let id = self.alloc_id();
            self.images.insert(id, DecodedImage { width: w, height: h, bgra });
            out.events.push(StreamEvent::PlaceImage(PendingPlacement {
                image_id: id,
                cols,
                rows,
                img_w: w,
                img_h: h,
                advance_rows: rows.saturating_sub(1),
            }));
        }
    }

    fn finish_kitty(&mut self, out: &mut ProcessOutput) {
        let raw = std::mem::take(&mut self.buf);
        if raw.first() != Some(&b'G') {
            return;
        }
        let body = &raw[1..];
        let (ctrl_bytes, payload_bytes) = match body.iter().position(|&c| c == b';') {
            Some(pos) => (&body[..pos], &body[pos + 1..]),
            None => (body, &[][..]),
        };

        let ctrl_str = String::from_utf8_lossy(ctrl_bytes);
        let mut action = '\0';
        let mut id: u32 = 0;
        let mut format: u32 = 32;
        let mut transmission = 'd';
        let mut compression = '\0';
        let mut src_w: u32 = 0;
        let mut src_h: u32 = 0;
        let mut cols: usize = 0;
        let mut rows: usize = 0;
        let mut more: u8 = 0;
        let mut quiet: u8 = 0;
        let mut no_cursor_move = false;

        for pair in ctrl_str.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                match k {
                    "a" => action = v.chars().next().unwrap_or('t'),
                    "i" => id = v.parse().unwrap_or(0),
                    "f" => format = v.parse().unwrap_or(32),
                    "t" => transmission = v.chars().next().unwrap_or('d'),
                    "o" => compression = v.chars().next().unwrap_or('\0'),
                    "s" => src_w = v.parse().unwrap_or(0),
                    "v" => src_h = v.parse().unwrap_or(0),
                    "c" => cols = v.parse().unwrap_or(0),
                    "r" => rows = v.parse().unwrap_or(0),
                    "m" => more = v.parse().unwrap_or(0),
                    "q" => quiet = v.parse().unwrap_or(0),
                    "C" => no_cursor_move = v == "1",
                    _ => {}
                }
            }
        }

        if action == 'd' {
            out.events.push(StreamEvent::ClearImages);
            return;
        }

        if action == 'q' {
            let reply_id = if id == 0 { 1 } else { id };
            out.pty_replies.push(format!("\x1b_Gi={};OK\x1b\\", reply_id).into_bytes());
            return;
        }

        let chunk = if let Some(mut pending) = self.pending_kitty.take() {
            pending.payload.extend_from_slice(payload_bytes);
            if more == 1 {
                self.pending_kitty = Some(pending);
                return;
            }
            pending
        } else {
            let effective_action = if action == '\0' { 'T' } else { action };
            let explicit_id = id != 0;
            let effective_id = if explicit_id { id } else { self.alloc_id() };
            let c = PendingKittyChunk {
                id: effective_id,
                explicit_id,
                action: effective_action,
                format,
                transmission,
                compression,
                src_w,
                src_h,
                cols,
                rows,
                quiet,
                no_cursor_move,
                payload: payload_bytes.to_vec(),
            };
            if more == 1 {
                self.pending_kitty = Some(c);
                return;
            }
            c
        };

        if chunk.action == 'p' {
            if let Some(img) = self.images.get(&chunk.id) {
                let adv = if chunk.no_cursor_move { 0 } else { chunk.rows };
                out.events.push(StreamEvent::PlaceImage(PendingPlacement {
                    image_id: chunk.id,
                    cols: chunk.cols,
                    rows: chunk.rows,
                    img_w: img.width,
                    img_h: img.height,
                    advance_rows: adv,
                }));
            }
            if chunk.explicit_id && chunk.quiet < 1 {
                out.pty_replies.push(format!("\x1b_Gi={};OK\x1b\\", chunk.id).into_bytes());
            }
            return;
        }

        let clean_b64: Vec<u8> = chunk.payload.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        let decoded_payload = base64::engine::general_purpose::STANDARD.decode(&clean_b64).unwrap_or_default();

        let raw_bytes = match chunk.transmission {
            'f' | 't' => {
                let path_str = String::from_utf8_lossy(&decoded_payload).trim().to_string();
                let data = std::fs::read(&path_str).unwrap_or_default();
                if chunk.transmission == 't' {
                    let _ = std::fs::remove_file(&path_str);
                }
                data
            }
            _ => {
                if chunk.compression == 'z' {
                    let mut dec = ZlibDecoder::new(&decoded_payload[..]);
                    let mut out_z = Vec::new();
                    let _ = dec.read_to_end(&mut out_z);
                    out_z
                } else {
                    decoded_payload
                }
            }
        };

        if let Some((w, h, bgra)) = decode_kitty_pixels(&raw_bytes, chunk.format, chunk.src_w, chunk.src_h) {
            self.images.insert(chunk.id, DecodedImage { width: w, height: h, bgra });
            if chunk.action == 'T' {
                // Per Kitty Graphics spec, `a=T` advances cursor by `rows - 1` lines unless C=1
                let adv = if chunk.no_cursor_move { 0 } else { chunk.rows.saturating_sub(1) };
                out.events.push(StreamEvent::PlaceImage(PendingPlacement {
                    image_id: chunk.id,
                    cols: chunk.cols,
                    rows: chunk.rows,
                    img_w: w,
                    img_h: h,
                    advance_rows: adv,
                }));
            }
            if chunk.explicit_id && chunk.quiet < 1 {
                out.pty_replies.push(format!("\x1b_Gi={};OK\x1b\\", chunk.id).into_bytes());
            }
        } else if chunk.explicit_id && chunk.quiet < 2 {
            out.pty_replies
                .push(format!("\x1b_Gi={};ENOENT:decode failed\x1b\\", chunk.id).into_bytes());
        }
    }

    fn finish_sixel(&mut self, out: &mut ProcessOutput) {
        let raw = std::mem::take(&mut self.buf);
        let q_pos = match raw.iter().position(|&c| c == b'q') {
            Some(p) => p,
            None => return,
        };
        let data = &raw[q_pos + 1..];
        if let Some((w, h, bgra)) = decode_sixel_to_bgra(data) {
            let id = self.alloc_id();
            self.images.insert(id, DecodedImage { width: w, height: h, bgra });
            out.events.push(StreamEvent::PlaceImage(PendingPlacement {
                image_id: id,
                cols: 0,
                rows: 0,
                img_w: w,
                img_h: h,
                advance_rows: usize::MAX, // Computed from img_h / cell_h in terminal.rs
            }));
        }
    }
}

fn rgba_to_premultiplied_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        let a = px[3] as u32;
        bgra.push((px[2] as u32 * a / 255) as u8);
        bgra.push((px[1] as u32 * a / 255) as u8);
        bgra.push((px[0] as u32 * a / 255) as u8);
        bgra.push(px[3]);
    }
    bgra
}

fn decode_kitty_pixels(raw: &[u8], format: u32, src_w: u32, src_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    if raw.is_empty() {
        return None;
    }
    if format == 100 || raw.starts_with(b"\x89PNG") || raw.starts_with(&[0xFF, 0xD8, 0xFF]) {
        let dyn_img = image::load_from_memory(raw).ok()?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        return Some((w, h, rgba_to_premultiplied_bgra(rgba.as_raw())));
    }
    if format == 32 && src_w > 0 && src_h > 0 && raw.len() >= (src_w * src_h * 4) as usize {
        return Some((src_w, src_h, rgba_to_premultiplied_bgra(&raw[..(src_w * src_h * 4) as usize])));
    }
    if format == 24 && src_w > 0 && src_h > 0 && raw.len() >= (src_w * src_h * 3) as usize {
        let mut bgra = Vec::with_capacity((src_w * src_h * 4) as usize);
        for px in raw[..(src_w * src_h * 3) as usize].chunks_exact(3) {
            bgra.push(px[2]);
            bgra.push(px[1]);
            bgra.push(px[0]);
            bgra.push(255);
        }
        return Some((src_w, src_h, bgra));
    }
    let dyn_img = image::load_from_memory(raw).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((w, h, rgba_to_premultiplied_bgra(rgba.as_raw())))
}

fn decode_sixel_to_bgra(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut palette: HashMap<u32, (u8, u8, u8)> = HashMap::new();
    let mut current_color: (u8, u8, u8) = (255, 255, 255);
    let mut pixels: HashMap<(u32, u32), (u8, u8, u8)> = HashMap::new();
    let mut x: u32 = 0;
    let mut y: u32 = 0;
    let mut max_x: u32 = 0;
    let mut max_y: u32 = 0;
    let mut i = 0;

    while i < data.len() {
        match data[i] {
            b'"' => {
                i += 1;
                while i < data.len() && (data[i].is_ascii_digit() || data[i] == b';') {
                    i += 1;
                }
            }
            b'#' => {
                i += 1;
                let start = i;
                while i < data.len() && (data[i].is_ascii_digit() || data[i] == b';') {
                    i += 1;
                }
                let s = String::from_utf8_lossy(&data[start..i]);
                let nums: Vec<u32> = s.split(';').filter_map(|p| p.parse().ok()).collect();
                if nums.len() >= 5 && nums[1] == 2 {
                    let r = (nums[2].min(100) * 255 / 100) as u8;
                    let g = (nums[3].min(100) * 255 / 100) as u8;
                    let b = (nums[4].min(100) * 255 / 100) as u8;
                    palette.insert(nums[0], (r, g, b));
                    current_color = (r, g, b);
                } else if let Some(&idx) = nums.first() {
                    if let Some(&col) = palette.get(&idx) {
                        current_color = col;
                    }
                }
            }
            b'!' => {
                i += 1;
                let start = i;
                while i < data.len() && data[i].is_ascii_digit() {
                    i += 1;
                }
                let count: u32 = String::from_utf8_lossy(&data[start..i]).parse().unwrap_or(1);
                if i < data.len() && data[i] >= 63 && data[i] <= 126 {
                    let bits = data[i] - 63;
                    for _ in 0..count {
                        for bit in 0..6u32 {
                            if (bits & (1 << bit)) != 0 {
                                pixels.insert((x, y + bit), current_color);
                                max_x = max_x.max(x + 1);
                                max_y = max_y.max(y + bit + 1);
                            }
                        }
                        x += 1;
                    }
                    i += 1;
                }
            }
            b'$' => {
                x = 0;
                i += 1;
            }
            b'-' => {
                x = 0;
                y += 6;
                i += 1;
            }
            c if (63..=126).contains(&c) => {
                let bits = c - 63;
                for bit in 0..6u32 {
                    if (bits & (1 << bit)) != 0 {
                        pixels.insert((x, y + bit), current_color);
                        max_x = max_x.max(x + 1);
                        max_y = max_y.max(y + bit + 1);
                    }
                }
                x += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }

    if max_x == 0 || max_y == 0 || max_x > 4096 || max_y > 4096 {
        return None;
    }
    let mut bgra = vec![0u8; (max_x * max_y * 4) as usize];
    for ((px, py), (r, g, b)) in pixels {
        let idx = ((py * max_x + px) * 4) as usize;
        bgra[idx] = b;
        bgra[idx + 1] = g;
        bgra[idx + 2] = r;
        bgra[idx + 3] = 255;
    }
    Some((max_x, max_y, bgra))
}

/// Replies immediately to modern terminal queries not handled by alacritty_terminal:
/// `XTVERSION` (`CSI > 0 q` / `CSI > q`) and cell pixel size (`CSI 16 t`).
pub fn reply_extended_vt_queries(chunk: &[u8], cell_w: u16, cell_h: u16, replies: &mut Vec<Vec<u8>>) {
    if !chunk.contains(&0x1B) {
        return;
    }
    if chunk.windows(5).any(|w| w == b"\x1b[>0q") || chunk.windows(4).any(|w| w == b"\x1b[>q") {
        replies.push(format!("\x1bP>|Kuro {}\x1b\\", env!("CARGO_PKG_VERSION")).into_bytes());
    }
    if chunk.windows(5).any(|w| w == b"\x1b[16t") {
        replies.push(format!("\x1b[6;{};{}t", cell_h.max(1), cell_w.max(1)).into_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kitty_query_replies_ok_and_forwards_regular_vt() {
        let mut g = GraphicsInterceptor::new();
        let out = g.feed(b"hi\x1b_Gi=7,a=q;\x1b\\bye");
        assert_eq!(out.pty_replies, vec![b"\x1b_Gi=7;OK\x1b\\".to_vec()]);
        let vt: Vec<u8> = out
            .events
            .into_iter()
            .filter_map(|e| match e {
                StreamEvent::VtBytes(b) => Some(b),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(vt, b"hibye");
    }

    #[test]
    fn regular_osc_title_passes_through_untouched() {
        let mut g = GraphicsInterceptor::new();
        let raw = b"\x1b]0;my-title\x07ok";
        let out = g.feed(raw);
        let vt: Vec<u8> = out
            .events
            .into_iter()
            .filter_map(|e| match e {
                StreamEvent::VtBytes(b) => Some(b),
                _ => None,
            })
            .flatten()
            .collect();
        assert_eq!(vt, raw);
    }

    #[test]
    fn placement_stays_visible_when_partially_scrolled_above_top() {
        assert!(is_placement_visible(0, 14, 29));
        assert!(is_placement_visible(-1, 14, 29));
        assert!(is_placement_visible(-13, 14, 29));
        assert!(!is_placement_visible(-14, 14, 29));
        assert!(is_placement_visible(28, 14, 29));
        assert!(!is_placement_visible(29, 14, 29));
    }

    #[test]
    fn abs_row_stays_locked_across_resize_shrink_grow_and_scrollback() {
        // Placed at row 1 with history_size = 0
        let abs = 1;
        // Shrink window pushes 8 lines into history -> visual row shifts to -7 (clipped cleanly)
        assert_eq!(visual_row_for(abs, 8, 0), -7);
        assert!(is_placement_visible(visual_row_for(abs, 8, 0), 14, 20));
        // User scrolls wheel up 4 lines -> visual row moves smoothly to -3
        assert_eq!(visual_row_for(abs, 8, 4), -3);
        // Restore window height pulls those 8 lines back out -> returns to exact row 1!
        assert_eq!(visual_row_for(abs, 0, 0), 1);
    }

    #[test]
    fn extended_vt_queries_reply_to_xtversion_and_csi_16t() {
        let mut replies = Vec::new();
        reply_extended_vt_queries(b"abc\x1b[>0qdef\x1b[16t", 9, 18, &mut replies);
        assert_eq!(replies.len(), 2);
        assert!(replies[0].starts_with(b"\x1bP>|Kuro "));
        assert_eq!(replies[1], b"\x1b[6;18;9t");
    }

    #[test]
    fn kitty_without_explicit_id_emits_no_spurious_ok_reply() {
        let mut g = GraphicsInterceptor::new();
        // 1x1 RGBA pixel (4 zero bytes = AAAAAA==) with a=T and NO i=
        let out = g.feed(b"\x1b_Ga=T,f=32,s=1,v=1;AAAAAA==\x1b\\");
        assert!(out.pty_replies.is_empty());
    }
}

