//! FiveM-style SixM chat overlay (`T` toggles input; `Enter` submits; `Esc` closes).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use super::{Band, Panel, Row, Span, Tone};

const MAX_LINES: usize = 8;
const MAX_INPUT: usize = 120;

struct ChatState {
    lines: VecDeque<(String, [u8; 3])>,
    input: String,
    submitted: VecDeque<String>,
}

impl ChatState {
    const fn new() -> Self {
        Self {
            lines: VecDeque::new(),
            input: String::new(),
            submitted: VecDeque::new(),
        }
    }
}

static OPEN: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<ChatState> = Mutex::new(ChatState::new());

pub fn is_open() -> bool {
    OPEN.load(Ordering::Acquire)
}

pub fn toggle() {
    let was = OPEN.fetch_xor(true, Ordering::AcqRel);
    if !was {
        if let Ok(mut s) = STATE.lock() {
            s.input.clear();
        }
    }
    redraw();
}

pub fn close() {
    OPEN.store(false, Ordering::Release);
    redraw();
}

pub fn push_char(c: char) {
    if let Ok(mut s) = STATE.lock() {
        if s.input.len() < MAX_INPUT {
            s.input.push(c);
        }
    }
    redraw();
}

pub fn backspace() {
    if let Ok(mut s) = STATE.lock() {
        s.input.pop();
    }
    redraw();
}

pub fn submit() {
    let line = {
        let Ok(mut s) = STATE.lock() else {
            return;
        };
        let t = s.input.trim().to_owned();
        s.input.clear();
        if !t.is_empty() {
            s.submitted.push_back(t.clone());
        }
        t
    };
    OPEN.store(false, Ordering::Release);
    if !line.is_empty() {
        push_line(&format!("> {line}"), [180, 225, 255]);
    } else {
        redraw();
    }
}

pub fn push_line(text: &str, rgb: [u8; 3]) {
    if let Ok(mut s) = STATE.lock() {
        if s.lines.len() >= MAX_LINES {
            s.lines.pop_front();
        }
        s.lines.push_back((text.to_owned(), rgb));
    }
    redraw();
}

fn redraw() {
    let open = is_open();
    let Ok(s) = STATE.lock() else {
        return;
    };
    if !open && s.lines.is_empty() {
        super::hide_chat();
        return;
    }
    let mut rows = Vec::new();
    let hdr = if open { "SixM Chat  (Enter: send, Esc: close)" } else { "SixM Chat  [T]" };
    rows.push(Row {
        band: Band::Title,
        spans: vec![Span { column: 0, text: hdr.to_owned(), tone: Tone::Heading }],
    });
    for (line, rgb) in &s.lines {
        rows.push(Row {
            band: Band::Plain,
            spans: vec![Span { column: 0, text: line.clone(), tone: Tone::Rgb(*rgb) }],
        });
    }
    if open {
        rows.push(Row {
            band: Band::Selected,
            spans: vec![Span { column: 0, text: format!("> {}_", s.input), tone: Tone::Value }],
        });
    }
    super::show_chat(Panel { columns: 56, rows });
}

#[unsafe(no_mangle)]
pub extern "C" fn ez_chat_push_message(ptr: *const u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    // SAFETY: caller provides a valid UTF-8 byte slice of `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len.min(512)) };
    let text = String::from_utf8_lossy(bytes);
    push_line(&text, [230, 238, 245]);
}

#[unsafe(no_mangle)]
pub extern "C" fn ez_chat_poll_submitted(out: *mut u8, cap: usize) -> usize {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let Ok(mut s) = STATE.lock() else {
        return 0;
    };
    let Some(msg) = s.submitted.pop_front() else {
        return 0;
    };
    let bytes = msg.as_bytes();
    let n = bytes.len().min(cap);
    // SAFETY: caller provides writable `out` buffer of at least `cap` bytes.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out, n) };
    n
}
