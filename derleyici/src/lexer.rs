//! Kaynak metni simgelere ayırır.

use std::rc::Rc;

use crate::diagnostic::{Diagnostic, PRELUDE_START, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum TokenKind {
    /// Küçük harfle başlayan ad: değişken, işlev, alan.
    Name(Rc<str>),
    /// Büyük harfle başlayan ad: yapı, çeşit ve çeşidin durumları.
    TypeName(Rc<str>),
    Int(u64),
    Float(f64),
    Text(Vec<Part>),
    Keyword(Keyword),
    Symbol(&'static str),
    End,
}

/// Metin değişmezinin parçası. `"{ad} geldi"` iki parçadır.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Text(String),
    Code(Vec<Token>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
    /// Önünde satır sonu var mı? Deyimler satırla biter.
    pub after_newline: bool,
}

macro_rules! keywords {
    ($($variant:ident $text:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Keyword { $($variant),* }

        impl Keyword {
            pub const ALL: &[(&'static str, Keyword)] = &[$(($text, Keyword::$variant)),*];

            pub fn text(self) -> &'static str {
                match self { $(Keyword::$variant => $text),* }
            }
        }
    };
}

keywords! {
    And "ve",
    Break "kır",
    Builtin "yerleşik",
    Const "sabit",
    Continue "atla",
    Else "değilse",
    Enum "çeşit",
    False "yanlış",
    For "her",
    Function "işlev",
    If "eğer",
    In "içinde",
    Match "seç",
    Not "değil",
    Or "veya",
    Return "dön",
    Struct "yapı",
    True "doğru",
    Var "değişken",
    While "sürece",
}

/// Uzun olan önce denenir.
const SYMBOLS: &[&str] = &[
    "..=", "->", "==", "!=", "<=", ">=", "+=", "-=", "*=", "/=", "%=", "..", "(", ")", "[", "]", "{", "}", "<", ">", "=", "+", "-", "*",
    "/", "%", ",", ":", ".", "_",
];

pub fn lex(source: &str, base: u32) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut lexer = Lexer { source, at: 0, base, errors: Vec::new() };
    let tokens = lexer.run(false);
    (tokens, lexer.errors)
}

struct Lexer<'a> {
    source: &'a str,
    at: usize,
    base: u32,
    errors: Vec<Diagnostic>,
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat_while(&mut self, accept: impl Fn(char) -> bool) -> &str {
        let start = self.at;
        while let Some(c) = self.peek().filter(|c| accept(*c)) {
            self.at += c.len_utf8();
        }
        &self.source[start..self.at]
    }

    fn span(&self, start: usize) -> Span {
        Span { start: self.base + start as u32, end: self.base + self.at as u32 }
    }

    fn error(&mut self, start: usize, message: impl Into<String>) {
        self.errors.push(Diagnostic::new(self.span(start), message));
    }

    /// `inside`: metnin içindeki `{...}` bölümü. Eşi açılmamış `}` ile biter.
    fn run(&mut self, inside: bool) -> Vec<Token> {
        let mut tokens = Vec::new();
        let mut after_newline = true;
        let mut braces = 0;
        loop {
            let start = self.at;
            let Some(c) = self.peek() else {
                tokens.push(Token { kind: TokenKind::End, span: self.span(start), after_newline: true });
                return tokens;
            };
            if (c.is_whitespace() && !(inside && c == '\n')) || c == '\u{feff}' {
                self.at += c.len_utf8();
                after_newline |= c == '\n';
                continue;
            }
            if self.rest().starts_with("//") {
                self.eat_while(|c| c != '\n');
                continue;
            }
            if inside && (c == '\n' || (c == '}' && braces == 0)) {
                tokens.push(Token { kind: TokenKind::End, span: self.span(start), after_newline: true });
                return tokens;
            }
            let kind = match c {
                '0'..='9' => self.number(),
                '"' => self.text(),
                c if c.is_alphabetic() || (c == '_' && self.hidden_name()) => self.word(),
                _ => match SYMBOLS.iter().find(|symbol| self.rest().starts_with(**symbol)) {
                    Some(symbol) => {
                        self.at += symbol.len();
                        if *symbol == "_" && self.peek().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                            self.eat_while(|c| c.is_alphanumeric() || c == '_');
                            self.error(start, "Ad `_` ile başlayamaz.");
                            continue;
                        }
                        braces += i32::from(*symbol == "{") - i32::from(*symbol == "}");
                        TokenKind::Symbol(symbol)
                    }
                    None => {
                        self.at += c.len_utf8();
                        let hint = match c {
                            ';' => "Deyimler satır sonuyla biter, `;` gerekmez.",
                            '!' => "Olumsuzluk `değil` ile yazılır.",
                            '&' => "`ve` kullan.",
                            '|' => "`veya` kullan.",
                            '\'' | '“' | '”' | '‘' | '’' => "Metinler \" işaretiyle yazılır.",
                            _ => "",
                        };
                        let error = Diagnostic::new(self.span(start), format!("`{c}` burada kullanılamaz."));
                        self.errors.push(if hint.is_empty() { error } else { error.hint(hint) });
                        continue;
                    }
                },
            };
            tokens.push(Token { kind, span: self.span(start), after_newline });
            after_newline = false;
        }
    }

    /// Hazır işlevlerin dışarıya kapalı adları `_` ile başlar.
    fn hidden_name(&self) -> bool {
        self.base >= PRELUDE_START && self.rest()[1..].starts_with(char::is_alphabetic)
    }

    fn word(&mut self) -> TokenKind {
        let word = self.eat_while(|c| c.is_alphanumeric() || c == '_');
        if let Some((_, keyword)) = Keyword::ALL.iter().find(|(text, _)| *text == word) {
            return TokenKind::Keyword(*keyword);
        }
        if word.starts_with(char::is_uppercase) { TokenKind::TypeName(word.into()) } else { TokenKind::Name(word.into()) }
    }

    fn number(&mut self) -> TokenKind {
        let start = self.at;
        let digit = |c: char| c.is_ascii_digit() || c == '_';
        self.eat_while(digit);
        let mut float = false;
        let mut ahead = self.rest().chars();
        // `1..5` aralıktır, `1.uzunluk()` çağrıdır.
        if ahead.next() == Some('.') && ahead.next().is_some_and(|c| c.is_ascii_digit()) {
            float = true;
            self.at += 1;
            self.eat_while(digit);
        }
        if self.peek().is_some_and(|c| c.is_alphabetic()) {
            let exponent = self.rest().strip_prefix(['e', 'E']).map(|rest| rest.strip_prefix(['+', '-']).unwrap_or(rest));
            if exponent.is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
                float = true;
                self.at += 2;
                self.eat_while(|c| c.is_ascii_digit());
            }
            if self.peek().is_some_and(char::is_alphabetic) {
                self.eat_while(char::is_alphanumeric);
                self.error(start, "Sayının içinde harf var.");
                return TokenKind::Int(0);
            }
        }
        let digits = self.source[start..self.at].replace('_', "");
        if float {
            return TokenKind::Float(digits.parse().unwrap_or(0.0));
        }
        // En küçük `tam` da yazılabilsin diye bir fazlasına izin var; işareti çözümleyici denetler.
        match digits.parse::<u64>() {
            Ok(value) if value <= 1 << 63 => TokenKind::Int(value),
            _ => {
                self.error(start, "Bu sayı `tam` türüne sığmıyor.");
                TokenKind::Int(0)
            }
        }
    }

    fn text(&mut self) -> TokenKind {
        let start = self.at;
        self.at += 1;
        let mut parts = Vec::new();
        let mut current = String::new();
        loop {
            let at = self.at;
            let Some(c) = self.peek().filter(|c| *c != '\n') else {
                self.error(start, "Metin kapanmamış, sonuna \" koy.");
                break;
            };
            self.at += c.len_utf8();
            match c {
                '"' => break,
                '\\' => {
                    let escaped = self.peek().unwrap_or(' ');
                    self.at += if self.peek().is_some_and(|c| c != '\n') { escaped.len_utf8() } else { 0 };
                    match escaped {
                        'n' => current.push('\n'),
                        't' => current.push('\t'),
                        '\\' | '"' | '{' | '}' => current.push(escaped),
                        _ => self.error(at, "Böyle bir kaçış yok. Olanlar: \\n \\t \\\\ \\\" \\{ \\}"),
                    }
                }
                '{' => {
                    let errors = self.errors.len();
                    let code = self.run(true);
                    if self.peek() != Some('}') {
                        // İçeride açılmış görünen metinlerin hataları bunun sonucudur.
                        self.errors.truncate(errors);
                        let span = Span { end: self.base + at as u32 + 1, ..self.span(at) };
                        self.errors.push(
                            Diagnostic::new(span, "Metnin içindeki `{` kapanmamış.").hint("Ayracın kendisini yazmak için \\{ kullan."),
                        );
                        break;
                    }
                    self.at += 1;
                    if !current.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut current)));
                    }
                    parts.push(Part::Code(code));
                }
                c => current.push(c),
            }
        }
        if !current.is_empty() || parts.is_empty() {
            parts.push(Part::Text(current));
        }
        TokenKind::Text(parts)
    }
}
