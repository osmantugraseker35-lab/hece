//! Hataların kaynak metindeki yeri ve okunur biçimi.

use std::fmt::Write;

use crate::message::{Code, Lang, Message, msg};

/// Kaynak metindeki bayt aralığı.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

/// Hazır işlevler ayrı bir dosyadadır, konumları kullanıcınınkiyle karışmasın diye buradan başlar.
pub const PRELUDE_START: u32 = 1 << 30;

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start, end: other.end.max(self.start) }
    }

    pub fn in_prelude(self) -> bool {
        self.start >= PRELUDE_START
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub span: Span,
    pub message: Message,
    pub hint: Option<Message>,
}

impl Diagnostic {
    pub fn new(span: Span, message: Message) -> Self {
        Diagnostic { span, message, hint: None }
    }

    pub fn hint(mut self, hint: Message) -> Self {
        self.hint = Some(hint);
        self
    }

    /// İletiyi, satırı ve altındaki işaretleri yazar.
    pub fn render(&self, file: &str, source: &str, lang: Lang) -> String {
        let (line, column) = position(source, self.span.start);
        let text = source.lines().nth(line - 1).unwrap_or("");
        let number = line.to_string();
        let margin = " ".repeat(number.len());
        let start = self.span.start as usize;
        let end = (self.span.end as usize).min(source.len());
        let marked = source.get(start..end).unwrap_or("").lines().next().unwrap_or("").chars().count();
        let indent: String = text.chars().take(column - 1).map(|c| if c == '\t' { '\t' } else { ' ' }).collect();
        let mut out = format!("{}: {}\n{margin}--> {file}:{line}:{column}\n", msg!(Code::ErrorWord).text(lang), self.message.text(lang));
        let _ = writeln!(out, "{margin} |\n{number} | {text}\n{margin} | {indent}{}", "^".repeat(marked.max(1)));
        if let Some(hint) = &self.hint {
            let _ = writeln!(out, "{margin} = {}", hint.text(lang));
        }
        out
    }
}

/// Bayt konumunun 1'den başlayan satırı ve (harf olarak) sütunu.
pub fn position(source: &str, offset: u32) -> (usize, usize) {
    let mut offset = (offset as usize).min(source.len());
    while !source.is_char_boundary(offset) {
        offset -= 1;
    }
    let before = &source[..offset];
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (before.matches('\n').count() + 1, before[line_start..].chars().count() + 1)
}

/// Yazılana en yakın ad. Türkçe harf farkı sayılmaz: `degisken`, `değişken` ile aynıdır.
pub fn closest<'a>(typed: &str, names: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let typed = fold(typed);
    let limit = match typed.len() {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    };
    names
        .into_iter()
        .map(|name| (distance(&typed, &fold(name)), name))
        .filter(|(distance, _)| *distance <= limit)
        .min_by_key(|(distance, name)| (*distance, name.len()))
        .map(|(_, name)| name)
}

fn fold(name: &str) -> Vec<char> {
    let plain = |c| match c {
        'ı' | 'I' | 'İ' => 'i',
        'ş' | 'Ş' => 's',
        'ğ' | 'Ğ' => 'g',
        'ç' | 'Ç' => 'c',
        'ö' | 'Ö' => 'o',
        'ü' | 'Ü' => 'u',
        c => c.to_ascii_lowercase(),
    };
    name.chars().map(plain).collect()
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let replaced = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}
