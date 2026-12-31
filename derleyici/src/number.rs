//! Kesirlerin yazılıp okunması. Komut satırı ve tarayıcı aynı sonucu versin diye tek yerdedir.

pub fn show(x: f64) -> String {
    if x.is_nan() {
        "tanımsız".into()
    } else if x.is_infinite() {
        if x > 0.0 { "sonsuz".into() } else { "-sonsuz".into() }
    } else {
        format!("{x:?}")
    }
}

/// Sayı değilse NaN.
pub fn read(text: &str) -> f64 {
    let number = text.starts_with(|c: char| c.is_ascii_digit() || c == '-') && text.ends_with(|c: char| c.is_ascii_digit());
    if number { text.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}
