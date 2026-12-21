//! C functions for the page. Strings and files go through buffers that the
//! page allocates in the module memory with `lair_alloc`. The module holds
//! one preview; the page creates it with `lair_init`.
use crate::{Preview, SIDE};
use std::cell::RefCell;

thread_local! {
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
    static REPORT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Take back a buffer from `lair_alloc`.
///
/// # Safety
/// `ptr` and `len` come from one `lair_alloc` call, not freed yet.
unsafe fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
    Vec::from_raw_parts(ptr, len, len)
}

fn with<T>(f: impl FnOnce(&mut Preview) -> T) -> Option<T> {
    PREVIEW.with(|p| p.borrow_mut().as_mut().map(f))
}

/// A buffer of `len` bytes for the page to fill and hand back.
#[no_mangle]
pub extern "C" fn lair_alloc(len: usize) -> *mut u8 {
    let mut buffer = vec![0u8; len];
    let ptr = buffer.as_mut_ptr();
    std::mem::forget(buffer);
    ptr
}

/// Create the preview with the body and digits fonts. Takes both buffers.
///
/// # Safety
/// Each pointer and length come from `lair_alloc`.
#[no_mangle]
pub unsafe extern "C" fn lair_init(body: *mut u8, body_len: usize, din: *mut u8, din_len: usize) {
    let preview = Preview::new(take(body, body_len), take(din, din_len));
    PREVIEW.with(|p| *p.borrow_mut() = Some(preview));
}

/// Forget every file of the add-on.
#[no_mangle]
pub extern "C" fn lair_clear() {
    with(Preview::clear_files);
}

/// Add a file by its path inside the add-on. Takes both buffers.
///
/// # Safety
/// Each pointer and length come from `lair_alloc`.
#[no_mangle]
pub unsafe extern "C" fn lair_file(path: *mut u8, path_len: usize, data: *mut u8, data_len: usize) {
    let path = String::from_utf8_lossy(&take(path, path_len)).into_owned();
    let data = take(data, data_len);
    with(|preview| preview.set_file(&path, data));
}

/// Check the files: 1 when the add-on is valid.
#[no_mangle]
pub extern "C" fn lair_load() -> u32 {
    with(Preview::load).map_or(0, u32::from)
}

/// The report as JSON in the module memory; its length is `lair_report_len`.
#[no_mangle]
pub extern "C" fn lair_report() -> *const u8 {
    let json = with(|preview| preview.report().to_string()).unwrap_or_default();
    REPORT.with(|r| {
        *r.borrow_mut() = json.into_bytes();
        r.borrow().as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn lair_report_len() -> usize {
    REPORT.with(|r| r.borrow().len())
}

/// Set reading `index` in the order of `SENSORS`. NaN is no data.
#[no_mangle]
pub extern "C" fn lair_reading(index: usize, value: f64) {
    with(|preview| {
        if let Some(reading) = preview.readings.get_mut(index) {
            *reading = (!value.is_nan()).then_some(value);
        }
    });
}

#[no_mangle]
pub extern "C" fn lair_view(screen: usize, russian: u32, carousel: u32) {
    with(|preview| {
        preview.screen = screen;
        preview.russian = russian != 0;
        preview.carousel = carousel != 0;
    });
}

#[no_mangle]
pub extern "C" fn lair_toggle(index: usize) {
    with(|preview| preview.toggle(index));
}

/// Draw and return the RGBA pixels of the 720 × 720 screen.
#[no_mangle]
pub extern "C" fn lair_render() -> *const u8 {
    with(|preview| preview.render().as_ptr().cast::<u8>()).unwrap_or(std::ptr::null())
}

#[no_mangle]
pub extern "C" fn lair_side() -> usize {
    SIDE
}
