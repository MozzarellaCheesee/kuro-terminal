use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::Config as TermConfig;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi;
use parking_lot::Mutex;

use crate::conpty::ConPty;
use crate::graphics::{GraphicsInterceptor, ImagePlacement, StreamEvent};

#[derive(Clone, Copy)]
pub struct GridSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct TermEventProxy {
    pub title: Arc<Mutex<String>>,
    pub dirty: Arc<AtomicBool>,
    pub bell: Arc<AtomicBool>,
    pub pty_replies: Arc<Mutex<Vec<Vec<u8>>>>,
    pub window_size: Arc<Mutex<WindowSize>>,
    pub wake_fn: Arc<dyn Fn() + Send + Sync>,
}

impl EventListener for TermEventProxy {
    fn send_event(&self, event: Event) {
        match event {
            Event::Title(t) => {
                *self.title.lock() = t;
                self.dirty.store(true, Ordering::Release);
                (self.wake_fn)();
            }
            Event::Bell => {
                self.bell.store(true, Ordering::Release);
                (self.wake_fn)();
            }
            Event::PtyWrite(s) => {
                self.pty_replies.lock().push(s.into_bytes());
            }
            Event::TextAreaSizeRequest(formatter) => {
                let ws = *self.window_size.lock();
                self.pty_replies.lock().push(formatter(ws).into_bytes());
            }
            Event::ColorRequest(index, formatter) => {
                // Reply immediately to OpenConsole's startup OSC 10/11 color queries (eliminates 3000 ms stall!)
                let rgb = match index {
                    256 => alacritty_terminal::vte::ansi::Rgb { r: 0xda, g: 0xdb, b: 0xdc }, // Foreground
                    257 => alacritty_terminal::vte::ansi::Rgb { r: 0x12, g: 0x11, b: 0x13 }, // Background
                    258 => alacritty_terminal::vte::ansi::Rgb { r: 0xf2, g: 0x4e, b: 0x7b }, // Cursor
                    _ => alacritty_terminal::vte::ansi::Rgb { r: 0xda, g: 0xdb, b: 0xdc },
                };
                self.pty_replies.lock().push(formatter(rgb).into_bytes());
            }
            Event::Wakeup => {
                self.dirty.store(true, Ordering::Release);
                (self.wake_fn)();
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub line: i32,
    pub col: usize,
    pub len: usize,
}

pub struct TerminalPane {
    pub id: u64,
    pub title: Arc<Mutex<String>>,
    pub profile_name: String,
    pub term: Arc<Mutex<Term<TermEventProxy>>>,
    pub graphics: Arc<Mutex<GraphicsInterceptor>>,
    pub pty: Arc<ConPty>,
    pub dirty: Arc<AtomicBool>,
    pub bell: Arc<AtomicBool>,
    pub window_size: Arc<Mutex<WindowSize>>,
    pub cols: usize,
    pub rows: usize,
    pub pty_cols: usize,
    pub pty_rows: usize,
    pub cell_w: f32,
    pub cell_h: f32,
}

impl TerminalPane {
    pub fn spawn(
        id: u64,
        profile_name: String,
        command: &str,
        cwd: Option<&str>,
        cols: usize,
        rows: usize,
        cell_w: f32,
        cell_h: f32,
        wake_fn: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        let title = Arc::new(Mutex::new(profile_name.clone()));
        let dirty = Arc::new(AtomicBool::new(true));
        let bell = Arc::new(AtomicBool::new(false));
        let pty_replies: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let window_size = Arc::new(Mutex::new(WindowSize {
            num_lines: rows as u16,
            num_cols: cols as u16,
            cell_width: cell_w.round().max(1.0) as u16,
            cell_height: cell_h.round().max(1.0) as u16,
        }));

        let proxy = TermEventProxy {
            title: title.clone(),
            dirty: dirty.clone(),
            bell: bell.clone(),
            pty_replies: pty_replies.clone(),
            window_size: window_size.clone(),
            wake_fn: wake_fn.clone(),
        };

        let mut cfg = TermConfig::default();
        cfg.scrolling_history = 10_000;
        let term = Arc::new(Mutex::new(Term::new(cfg, &GridSize { cols, rows }, proxy)));
        let graphics = Arc::new(Mutex::new(GraphicsInterceptor::new()));

        let term_bg = term.clone();
        let gfx_bg = graphics.clone();
        let dirty_bg = dirty.clone();
        let replies_bg = pty_replies.clone();
        let wake_bg = wake_fn.clone();

        // Lazy holder so the reader thread can write replies (Kitty ACK / DSR) back to ConPTY
        let pty_slot: Arc<Mutex<Option<Arc<ConPty>>>> = Arc::new(Mutex::new(None));
        let pty_slot_bg = pty_slot.clone();
        let parser = Arc::new(Mutex::new(ansi::Processor::<ansi::StdSyncHandler>::new()));

        let pty = Arc::new(ConPty::spawn(command, cwd, cols as u16, rows as u16, move |bytes| {
            Self::process_pty_chunk(
                &bytes,
                &term_bg,
                &gfx_bg,
                &parser,
                &replies_bg,
                &pty_slot_bg,
                &dirty_bg,
                &wake_bg,
                cell_w,
                cell_h,
            );
        })?);
        // Populate pty_slot and drain queued handshake replies under the same lock to eliminate any race
        {
            let mut slot = pty_slot.lock();
            *slot = Some(pty.clone());
            let pending: Vec<Vec<u8>> = pty_replies.lock().drain(..).collect();
            drop(slot);
            for r in pending {
                pty.write_bytes(&r);
            }
        }
        Ok(Self {
            id,
            title,
            profile_name,
            term,
            graphics,
            pty,
            dirty,
            bell,
            window_size,
            cols,
            rows,
            pty_cols: cols,
            pty_rows: rows,
            cell_w,
            cell_h,
        })
    }

    pub fn from_handoff(
        id: u64,
        title_str: String,
        in_write: windows::Win32::Foundation::HANDLE,
        out_read: windows::Win32::Foundation::HANDLE,
        signal: windows::Win32::Foundation::HANDLE,
        reference: windows::Win32::Foundation::HANDLE,
        server: windows::Win32::Foundation::HANDLE,
        client: windows::Win32::Foundation::HANDLE,
        cols: usize,
        rows: usize,
        cell_w: f32,
        cell_h: f32,
        wake_fn: Arc<dyn Fn() + Send + Sync>,
    ) -> std::io::Result<Self> {
        let title = Arc::new(Mutex::new(if title_str.is_empty() {
            "console".into()
        } else {
            title_str
        }));
        let dirty = Arc::new(AtomicBool::new(true));
        let bell = Arc::new(AtomicBool::new(false));
        let pty_replies: Arc<Mutex<Vec<Vec<u8>>>> = Arc::new(Mutex::new(Vec::new()));
        let window_size = Arc::new(Mutex::new(WindowSize {
            num_lines: rows as u16,
            num_cols: cols as u16,
            cell_width: cell_w.round().max(1.0) as u16,
            cell_height: cell_h.round().max(1.0) as u16,
        }));
        let proxy = TermEventProxy {
            title: title.clone(),
            dirty: dirty.clone(),
            bell: bell.clone(),
            pty_replies: pty_replies.clone(),
            window_size: window_size.clone(),
            wake_fn: wake_fn.clone(),
        };

        let mut cfg = TermConfig::default();
        cfg.scrolling_history = 10_000;
        let term = Arc::new(Mutex::new(Term::new(cfg, &GridSize { cols, rows }, proxy)));
        let graphics = Arc::new(Mutex::new(GraphicsInterceptor::new()));

        let term_bg = term.clone();
        let gfx_bg = graphics.clone();
        let dirty_bg = dirty.clone();
        let replies_bg = pty_replies.clone();
        let wake_bg = wake_fn.clone();
        let pty_slot: Arc<Mutex<Option<Arc<ConPty>>>> = Arc::new(Mutex::new(None));
        let pty_slot_bg = pty_slot.clone();
        let parser = Arc::new(Mutex::new(ansi::Processor::<ansi::StdSyncHandler>::new()));

        let pty = Arc::new(ConPty::from_handoff(
            in_write,
            out_read,
            signal,
            reference,
            server,
            client,
            move |bytes| {
                Self::process_pty_chunk(
                    &bytes,
                    &term_bg,
                    &gfx_bg,
                    &parser,
                    &replies_bg,
                    &pty_slot_bg,
                    &dirty_bg,
                    &wake_bg,
                    cell_w,
                    cell_h,
                );
            },
        )?);
        // Populate pty_slot and drain queued handshake replies under the same lock to eliminate any race
        {
            let mut slot = pty_slot.lock();
            *slot = Some(pty.clone());
            let pending: Vec<Vec<u8>> = pty_replies.lock().drain(..).collect();
            drop(slot);
            for r in pending {
                pty.write_bytes(&r);
            }
        }
        pty.resize(cols as u16, rows as u16);

        Ok(Self {
            id,
            title,
            profile_name: "handoff".into(),
            term,
            graphics,
            pty,
            dirty,
            bell,
            window_size,
            cols,
            rows,
            pty_cols: cols,
            pty_rows: rows,
            cell_w,
            cell_h,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn process_pty_chunk(
        bytes: &[u8],
        term_arc: &Arc<Mutex<Term<TermEventProxy>>>,
        gfx_arc: &Arc<Mutex<GraphicsInterceptor>>,
        parser_arc: &Arc<Mutex<ansi::Processor<ansi::StdSyncHandler>>>,
        replies_arc: &Arc<Mutex<Vec<Vec<u8>>>>,
        pty_slot: &Arc<Mutex<Option<Arc<ConPty>>>>,
        dirty: &Arc<AtomicBool>,
        wake: &Arc<dyn Fn() + Send + Sync>,
        cell_w: f32,
        cell_h: f32,
    ) {
        let gfx_out = {
            let mut g = gfx_arc.lock();
            g.feed(bytes)
        };

        let mut replies = gfx_out.pty_replies;
        {
            let mut term = term_arc.lock();
            let mut p = parser_arc.lock();
            for ev in gfx_out.events {
                match ev {
                    StreamEvent::VtBytes(chunk) => {
                        crate::graphics::reply_extended_vt_queries(
                            &chunk,
                            cell_w.round().max(1.0) as u16,
                            cell_h.round().max(1.0) as u16,
                            &mut replies,
                        );
                        // Clear anchored placements on full scrollback clear (`ESC[3J`, e.g. `clear`)
                        if chunk.windows(4).any(|w| w == b"\x1b[3J") {
                            gfx_arc.lock().clear_placements();
                        }
                        p.advance(&mut *term, &chunk);
                    }
                    StreamEvent::ClearImages => {
                        gfx_arc.lock().clear_placements();
                    }
                    StreamEvent::PlaceImage(pl) => {
                        let cursor = term.grid().cursor.point;
                        let hist = term.grid().history_size() as i32;
                        let c = if pl.cols > 0 {
                            pl.cols
                        } else {
                            ((pl.img_w as f32) / cell_w.max(1.0)).ceil().max(1.0) as usize
                        };
                        let r = if pl.rows > 0 {
                            pl.rows
                        } else {
                            ((pl.img_h as f32) / cell_h.max(1.0)).ceil().max(1.0) as usize
                        };
                        gfx_arc.lock().placements.push(ImagePlacement {
                            image_id: pl.image_id,
                            abs_row: hist + cursor.line.0,
                            col: cursor.column.0,
                            cols: c,
                            rows: r,
                        });
                        let adv = if pl.advance_rows == usize::MAX { r } else { pl.advance_rows };
                        if adv > 0 {
                            let nl = "\r\n".repeat(adv.min(50));
                            p.advance(&mut *term, nl.as_bytes());
                        }
                    }
                }
            }
        }

        {
            let mut r = replies_arc.lock();
            if !r.is_empty() {
                replies.append(&mut *r);
            }
        }

        if !replies.is_empty() {
            let slot_guard = pty_slot.lock();
            if let Some(pty) = slot_guard.clone() {
                drop(slot_guard);
                for r in replies {
                    pty.write_bytes(&r);
                }
            } else {
                replies_arc.lock().extend(replies);
            }
        }

        dirty.store(true, Ordering::Release);
        wake();
    }

    pub fn resize(&mut self, cols: usize, rows: usize, cell_w: f32, cell_h: f32, notify_pty: bool) {
        let c = cols.max(2);
        let r = rows.max(2);
        self.cell_w = cell_w;
        self.cell_h = cell_h;
        let changed = c != self.cols || r != self.rows;
        if changed {
            self.cols = c;
            self.rows = r;
            *self.window_size.lock() = WindowSize {
                num_lines: r as u16,
                num_cols: c as u16,
                cell_width: cell_w.round().max(1.0) as u16,
                cell_height: cell_h.round().max(1.0) as u16,
            };
            let mut term = self.term.lock();
            term.resize(GridSize { cols: c, rows: r });
            self.dirty.store(true, Ordering::Release);
        }
        if should_notify_pty_resize(notify_pty, c, r, self.pty_cols, self.pty_rows) {
            self.pty_cols = c;
            self.pty_rows = r;
            self.pty.resize(c as u16, r as u16);
        }
    }

    pub fn write_str(&self, s: &str) {
        // Snap back to bottom on input
        {
            let mut term = self.term.lock();
            term.scroll_display(alacritty_terminal::grid::Scroll::Bottom);
        }
        self.pty.write_bytes(s.as_bytes());
    }

    pub fn paste_text(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        if bracketed {
            self.pty.write_bytes(b"\x1b[200~");
            self.pty.write_bytes(text.as_bytes());
            self.pty.write_bytes(b"\x1b[201~");
        } else {
            self.pty.write_bytes(text.as_bytes());
        }
    }

    pub fn scroll_lines(&self, delta: i32) {
        let mut term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) && term.mode().contains(TermMode::ALTERNATE_SCROLL) {
            let seq = if delta > 0 { "\x1bOA" } else { "\x1bOB" };
            drop(term);
            for _ in 0..delta.abs().min(6) {
                self.pty.write_bytes(seq.as_bytes());
            }
            return;
        }
        term.scroll_display(alacritty_terminal::grid::Scroll::Delta(delta));
        self.dirty.store(true, Ordering::Release);
    }

    pub fn start_selection_kind(&self, col: usize, row: usize, kind: SelectionType) {
        let mut term = self.term.lock();
        let display_offset = term.grid().display_offset() as i32;
        let line = Line(row as i32 - display_offset);
        let pt = Point::new(line, Column(col.min(self.cols.saturating_sub(1))));
        term.selection = Some(Selection::new(kind, pt, Side::Left));
        self.dirty.store(true, Ordering::Release);
    }

    pub fn take_bell(&self) -> bool {
        self.bell.swap(false, Ordering::AcqRel)
    }

    /// Searches scrollback + visible screen (newest-first, case-insensitive).
    pub fn search_scrollback(&self, query: &str) -> Vec<SearchMatch> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let q_chars: Vec<char> = q.to_lowercase().chars().collect();
        let q_len = q_chars.len();
        if q_len == 0 {
            return Vec::new();
        }
        let term = self.term.lock();
        let grid = term.grid();
        let hist = grid.history_size() as i32;
        let screen = term.screen_lines() as i32;
        let cols = term.columns();
        let mut matches = Vec::new();
        let mut row_chars: Vec<char> = Vec::with_capacity(cols);
        for line_idx in (-hist..screen).rev() {
            row_chars.clear();
            let row = &grid[Line(line_idx)];
            for c in 0..cols {
                let ch = row[Column(c)].c;
                row_chars.push(if ch == '\0' { ' ' } else { ch.to_lowercase().next().unwrap_or(ch) });
            }
            if row_chars.len() < q_len {
                continue;
            }
            let mut c = 0;
            while c + q_len <= row_chars.len() {
                if row_chars[c..c + q_len] == q_chars[..] {
                    matches.push(SearchMatch { line: line_idx, col: c, len: q_len });
                    if matches.len() >= 500 {
                        return matches;
                    }
                    c += q_len;
                } else {
                    c += 1;
                }
            }
        }
        matches
    }

    /// Scrolls the viewport so `grid_line` sits comfortably inside view.
    pub fn scroll_to_line(&self, grid_line: i32) {
        let mut term = self.term.lock();
        let screen = term.screen_lines() as i32;
        let cur_off = term.grid().display_offset() as i32;
        let vis = grid_line + cur_off;
        if vis < 1 || vis >= screen - 1 {
            let target_off = ((screen / 2) - grid_line).max(0);
            let delta = target_off - cur_off;
            term.scroll_display(alacritty_terminal::grid::Scroll::Delta(delta));
            self.dirty.store(true, Ordering::Release);
        }
    }

    /// Extracts clickable URL or local Windows file path under `(col, row)`.
    pub fn link_at(&self, col: usize, row: usize) -> Option<String> {
        let term = self.term.lock();
        let grid = term.grid();
        let display_offset = grid.display_offset() as i32;
        let line_idx = row as i32 - display_offset;
        let hist = grid.history_size() as i32;
        let screen = term.screen_lines() as i32;
        if line_idx < -hist || line_idx >= screen {
            return None;
        }
        let cols = term.columns();
        let r = &grid[Line(line_idx)];
        let mut line_chars = String::with_capacity(cols);
        for c in 0..cols {
            let ch = r[Column(c)].c;
            line_chars.push(if ch == '\0' { ' ' } else { ch });
        }
        extract_link_at_col(&line_chars, col)
    }

    pub fn update_selection(&self, col: usize, row: usize) {
        let mut term = self.term.lock();
        let display_offset = term.grid().display_offset() as i32;
        let line = Line(row as i32 - display_offset);
        let pt = Point::new(line, Column(col.min(self.cols.saturating_sub(1))));
        if let Some(ref mut sel) = term.selection {
            sel.update(pt, Side::Right);
        }
        self.dirty.store(true, Ordering::Release);
    }

    pub fn clear_selection(&self) {
        let mut term = self.term.lock();
        if term.selection.is_some() {
            term.selection = None;
            self.dirty.store(true, Ordering::Release);
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let term = self.term.lock();
        term.selection_to_string()
    }

    pub fn send_mouse_sgr(&self, button: u8, col: usize, row: usize, pressed: bool) -> bool {
        let mode = *self.term.lock().mode();
        if !mode.intersects(TermMode::MOUSE_REPORT_CLICK | TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
            return false;
        }
        let suffix = if pressed { 'M' } else { 'm' };
        let seq = format!("\x1b[<{};{};{}{}", button, col + 1, row + 1, suffix);
        self.pty.write_bytes(seq.as_bytes());
        true
    }

    pub fn is_alive(&self) -> bool {
        self.pty.is_alive()
    }

    pub fn title(&self) -> String {
        self.title.lock().clone()
    }

    /// Reads the live command prefix on the active prompt row (disabled in alt-screen TUIs).
    pub fn current_command_prefix(&self) -> Option<String> {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let content = term.renderable_content();
        if content.display_offset != 0 {
            return None;
        }
        let cur_line = content.cursor.point.line;
        let cur_col = content.cursor.point.column.0;
        let mut before = String::new();
        let mut trailing_empty = true;
        for cell in content.display_iter {
            if cell.point.line != cur_line {
                continue;
            }
            let col = cell.point.column.0;
            if col < cur_col {
                if !cell.flags.contains(alacritty_terminal::term::cell::Flags::WIDE_CHAR_SPACER) {
                    before.push(if cell.c == '\0' { ' ' } else { cell.c });
                }
            } else if cell.c != ' ' && cell.c != '\0' {
                trailing_empty = false;
            }
        }
        crate::suggest::extract_command_prefix(&before, trailing_empty)
    }
}

/// Encode Win32 virtual keys (non-character navigation / modifiers) to standard xterm/VT sequences.
pub fn encode_virtual_key(vk: u16, ctrl: bool, shift: bool, alt: bool, app_cursor: bool) -> Option<Vec<u8>> {
    let mod_param = 1 + (if shift { 1 } else { 0 }) + (if alt { 2 } else { 0 }) + (if ctrl { 4 } else { 0 });
    let has_mod = mod_param > 1;

    let seq: String = match vk {
        0x0D => "\r".into(),                                      // Enter
        0x08 => if ctrl { "\x17".into() } else { "\x7f".into() }, // Backspace (DEL, Linux style!)
        0x09 => if shift { "\x1b[Z".into() } else { "\t".into() },// Tab / Shift+Tab
        0x1B => "\x1b".into(),                                    // Escape
        // Arrows
        0x26 => arrow_seq('A', mod_param, has_mod, app_cursor),
        0x28 => arrow_seq('B', mod_param, has_mod, app_cursor),
        0x27 => arrow_seq('C', mod_param, has_mod, app_cursor),
        0x25 => arrow_seq('D', mod_param, has_mod, app_cursor),
        // Home / End / Insert / Delete / PgUp / PgDn
        0x24 => arrow_seq('H', mod_param, has_mod, app_cursor),
        0x23 => arrow_seq('F', mod_param, has_mod, app_cursor),
        0x2D => tilde_seq(2, mod_param, has_mod),
        0x2E => tilde_seq(3, mod_param, has_mod),
        0x21 => tilde_seq(5, mod_param, has_mod),
        0x22 => tilde_seq(6, mod_param, has_mod),
        // F1 - F12
        0x70 => if has_mod { format!("\x1b[1;{}P", mod_param) } else { "\x1bOP".into() },
        0x71 => if has_mod { format!("\x1b[1;{}Q", mod_param) } else { "\x1bOQ".into() },
        0x72 => if has_mod { format!("\x1b[1;{}R", mod_param) } else { "\x1bOR".into() },
        0x73 => if has_mod { format!("\x1b[1;{}S", mod_param) } else { "\x1bOS".into() },
        0x74 => tilde_seq(15, mod_param, has_mod),
        0x75 => tilde_seq(17, mod_param, has_mod),
        0x76 => tilde_seq(18, mod_param, has_mod),
        0x77 => tilde_seq(19, mod_param, has_mod),
        0x78 => tilde_seq(20, mod_param, has_mod),
        0x79 => tilde_seq(21, mod_param, has_mod),
        0x7A => tilde_seq(23, mod_param, has_mod),
        0x7B => tilde_seq(24, mod_param, has_mod),
        // Ctrl + A..Z -> 0x01..0x1A
        0x41..=0x5A if ctrl && !alt && !shift => {
            return Some(vec![(vk - 0x40) as u8]);
        }
        // Ctrl + [ \ ] ^ _
        0xDB if ctrl && !alt => return Some(vec![0x1B]),
        0xDC if ctrl && !alt => return Some(vec![0x1C]),
        0xDD if ctrl && !alt => return Some(vec![0x1D]),
        0x36 if ctrl && shift && !alt => return Some(vec![0x1E]),
        0xBD if ctrl && !alt => return Some(vec![0x1F]),
        _ => return None,
    };
    Some(seq.into_bytes())
}

fn arrow_seq(ch: char, mod_param: u8, has_mod: bool, app_cursor: bool) -> String {
    if has_mod {
        format!("\x1b[1;{}{}", mod_param, ch)
    } else if app_cursor {
        format!("\x1bO{}", ch)
    } else {
        format!("\x1b[{}", ch)
    }
}

fn tilde_seq(code: u8, mod_param: u8, has_mod: bool) -> String {
    if has_mod {
        format!("\x1b[{};{}~", code, mod_param)
    } else {
        format!("\x1b[{}~", code)
    }
}

pub fn extract_link_at_col(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    if col >= chars.len() || chars[col].is_whitespace() {
        return None;
    }
    let is_delim = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|' | '(' | ')' | '[' | ']' | '{' | '}');
    if is_delim(chars[col]) {
        return None;
    }
    let mut start = col;
    while start > 0 && !is_delim(chars[start - 1]) {
        start -= 1;
    }
    let mut end = col + 1;
    while end < chars.len() && !is_delim(chars[end]) {
        end += 1;
    }
    let raw: String = chars[start..end].iter().collect();
    let token = raw.trim_end_matches(&['.', ',', ';', ':', '!', '?'][..]);
    if token.starts_with("https://") || token.starts_with("http://") || token.starts_with("file://") {
        return Some(token.to_string());
    }
    // Strip trailing `:line(:col)` from compiler/file paths like `C:\foo\bar.rs:42:5`
    let candidate = if token.len() > 3 && token.as_bytes()[1] == b':' && (token.as_bytes()[2] == b'\\' || token.as_bytes()[2] == b'/') {
        let rest = &token[2..];
        let cut = rest.find(':').map(|i| i + 2).unwrap_or(token.len());
        &token[..cut]
    } else {
        token
    };
    if candidate.len() >= 3 && std::path::Path::new(candidate).exists() {
        return Some(candidate.to_string());
    }
    None
}

#[inline]
pub fn should_notify_pty_resize(notify_pty: bool, c: usize, r: usize, pty_cols: usize, pty_rows: usize) -> bool {
    notify_pty && (c != pty_cols || r != pty_rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_link_detects_urls_and_strips_punctuation() {
        let s = "Open (https://example.com/docs/kuro?v=1), ok";
        assert_eq!(extract_link_at_col(s, 10).as_deref(), Some("https://example.com/docs/kuro?v=1"));
        assert_eq!(extract_link_at_col(s, 0), None);
        assert_eq!(extract_link_at_col("path C:\\Windows\\System32\\cmd.exe:12", 12).as_deref(), Some("C:\\Windows\\System32\\cmd.exe"));
    }

    #[test]
    fn pty_resize_guard_skips_unchanged_dimensions() {
        assert!(!should_notify_pty_resize(true, 112, 29, 112, 29));
        assert!(!should_notify_pty_resize(false, 120, 29, 112, 29));
        assert!(should_notify_pty_resize(true, 120, 29, 112, 29));
        assert!(should_notify_pty_resize(true, 112, 30, 112, 29));
    }
}
