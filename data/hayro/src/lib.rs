//! The renderer of the Gear's render operation (contract/openapi.yaml render): hayro 0.10.0
//! (https://github.com/LaurenzV/hayro) behind a C ABI for WebAssembly, called from ops/hayro.go.
//!
//! The host writes the file and the password into memory it gets from `alloc`, opens the document with
//! `doc_open`, renders pages with `render_page` and frees the document with `doc_close`. A page is RGB, 8 bits a component,
//! row by row from the top, on a white background; `render_page` returns a pointer to its width and height (two u32,
//! little-endian) followed by the pixels, which the host frees with `dealloc` (8 + width * height * 3 bytes) (hayro 0.10.0).
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::peniko::ImageAlphaType;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};

#[unsafe(no_mangle)]
pub extern "C" fn alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// p and n come from `alloc`, or from `render_page`'s result (hayro 0.10.0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(p: *mut u8, n: usize) {
    unsafe { drop(Vec::from_raw_parts(p, 0, n)) }
}

/// Opens a document: a handle (above 0), or 0 when it cannot be read, or -1 when the password does not open it (hayro 0.10.0).
///
/// # Safety
/// data points to data_len bytes from `alloc` (exactly that many), taken over and freed with the document;
/// password to password_len bytes the host keeps and frees (hayro 0.10.0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn doc_open(data: *mut u8, data_len: usize, password: *const u8, password_len: usize) -> isize {
    let bytes = unsafe { Vec::from_raw_parts(data, data_len, data_len) };
    let pw = unsafe { std::slice::from_raw_parts(password, password_len) };
    let pw = String::from_utf8_lossy(pw).into_owned();
    match Pdf::new_with_password(bytes, &pw) {
        Ok(pdf) => Box::into_raw(Box::new(pdf)) as isize,
        Err(LoadPdfError::Decryption(_)) => -1,
        Err(_) => 0,
    }
}

/// The number of pages of an open document (hayro 0.10.0).
///
/// # Safety
/// doc is a handle from `doc_open` (hayro 0.10.0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn doc_pages(doc: isize) -> usize {
    let pdf = unsafe { &*(doc as *const Pdf) };
    pdf.pages().len()
}

/// Renders page index (from 0) at scale (pixels per point): a pointer as the module's comment says, or null when
/// the page does not exist or is larger than 65535 pixels a side (hayro 0.10.0).
///
/// # Safety
/// doc is a handle from `doc_open` (hayro 0.10.0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn render_page(doc: isize, index: usize, scale: f32) -> *mut u8 {
    let pdf = unsafe { &*(doc as *const Pdf) };
    let pages = pdf.pages();
    let Some(page) = pages.get(index) else {
        return std::ptr::null_mut();
    };
    let (w, h) = page.render_dimensions();
    if w * scale > 65535.0 || h * scale > 65535.0 || w * scale < 1.0 || h * scale < 1.0 {
        return std::ptr::null_mut();
    }
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
    );
    let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
    let rgba = pixmap.take_rgba8(ImageAlphaType::Alpha);
    let mut out = Vec::with_capacity(8 + (pw * ph * 3) as usize);
    out.extend_from_slice(&pw.to_le_bytes());
    out.extend_from_slice(&ph.to_le_bytes());
    for px in rgba.chunks_exact(4) {
        out.extend_from_slice(&px[..3]);
    }
    let p = out.as_mut_ptr();
    std::mem::forget(out);
    p
}

/// Frees a document (hayro 0.10.0).
///
/// # Safety
/// doc is a handle from `doc_open`, not used after (hayro 0.10.0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn doc_close(doc: isize) {
    unsafe { drop(Box::from_raw(doc as *mut Pdf)) }
}
