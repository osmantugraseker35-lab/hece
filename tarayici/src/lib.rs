//! Derleyicinin tarayıcı için dışa açılan yüzü.
//!
//! Sayfa `girdi(boy)` ile yer ister, UTF-8 metni oraya yazar ve bir işlev çağırır. Sonuç `cikti()` adresinde
//! `cikti_boyu()` bayttır, sonraki çağrıya kadar geçerlidir.

use std::cell::{Cell, RefCell};
use std::fmt::Write;

use hece::diagnostic::Diagnostic;
use hece::emit::Fault;
use hece::message::{Lang, stopped};
use hece::number;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LANG: Cell<Lang> = const { Cell::new(Lang::Tr) };
}

fn input() -> String {
    INPUT.with_borrow(|input| String::from_utf8_lossy(input).into_owned())
}

fn output(bytes: impl Into<Vec<u8>>) {
    OUTPUT.set(bytes.into());
}

#[unsafe(no_mangle)]
extern "C" fn girdi(length: usize) -> *mut u8 {
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.resize(length, 0);
        input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
extern "C" fn cikti() -> *const u8 {
    OUTPUT.with_borrow(|output| output.as_ptr())
}

#[unsafe(no_mangle)]
extern "C" fn cikti_boyu() -> usize {
    OUTPUT.with_borrow(Vec::len)
}

fn quote(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Düzenleyici UTF-16 birimiyle sayar.
fn utf16(source: &str, offset: u32) -> usize {
    source.char_indices().take_while(|(at, _)| *at < offset as usize).map(|(_, c)| c.len_utf16()).sum()
}

fn json(source: &str, errors: &[Diagnostic]) -> String {
    let mut out = String::from("[");
    for (i, error) in errors.iter().enumerate() {
        let (from, to) = (utf16(source, error.span.start), utf16(source, error.span.end));
        let _ = write!(out, "{}{{\"from\":{from},\"to\":{to},\"message\":", if i > 0 { "," } else { "" });
        quote(&error.message.text(LANG.get()), &mut out);
        if let Some(hint) = &error.hint {
            out.push_str(",\"hint\":");
            quote(&hint.text(LANG.get()), &mut out);
        }
        out.push('}');
    }
    out + "]"
}

/// İletilerin dili: 1 İngilizce, 0 Türkçe.
#[unsafe(no_mangle)]
extern "C" fn dil(en: i32) {
    LANG.set(if en == 1 { Lang::En } else { Lang::Tr });
}

/// Girdi, programı durduran iletidir; hazır işlevlerinki sayfanın diline çevrilir.
#[unsafe(no_mangle)]
extern "C" fn durus_metni() {
    output(stopped(&input(), LANG.get()));
}

/// 1: çıktı modülün kendisi. 0: çıktı hataların JSON dizisi.
#[unsafe(no_mangle)]
extern "C" fn derle() -> i32 {
    let source = input();
    match hece::compile(&source) {
        Ok(wasm) => {
            output(wasm);
            1
        }
        Err(errors) => {
            output(json(&source, &errors));
            0
        }
    }
}

/// Girdi derlenmiş modüldür, çıktı onun metin hâli.
#[unsafe(no_mangle)]
extern "C" fn wat() {
    let text = INPUT.with_borrow(|wasm| wasmprinter::print_bytes(wasm));
    output(text.unwrap_or_else(|error| error.to_string()));
}

/// Bayt konumunu düzenleyicinin saydığı birime çevirir.
#[unsafe(no_mangle)]
extern "C" fn konum(offset: u32) -> usize {
    utf16(&input(), offset)
}

#[unsafe(no_mangle)]
extern "C" fn hata_metni(code: i32, a: i64, b: i64) {
    let text = Fault::from_code(code).map_or_else(String::new, |fault| fault.text(a, b, "", LANG.get()));
    output(text);
}

#[unsafe(no_mangle)]
extern "C" fn kesir_metni(x: f64) {
    output(number::show(x));
}

#[unsafe(no_mangle)]
extern "C" fn metin_kesri() -> f64 {
    number::read(&input())
}

// Tarayıcıların `Math` işlevleri son basamakta ayrışabilir, komut satırıyla aynı kitaplık kullanılır.

#[unsafe(no_mangle)]
extern "C" fn sin(x: f64) -> f64 {
    libm::sin(x)
}

#[unsafe(no_mangle)]
extern "C" fn cos(x: f64) -> f64 {
    libm::cos(x)
}

#[unsafe(no_mangle)]
extern "C" fn ln(x: f64) -> f64 {
    libm::log(x)
}

#[unsafe(no_mangle)]
extern "C" fn us(x: f64, y: f64) -> f64 {
    libm::pow(x, y)
}
