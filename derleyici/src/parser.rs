//! Simgelerden ağacı kurar. Hata görünce sonraki deyime atlar, tek çalıştırmada birden çok hata bildirir.

use std::rc::Rc;

use crate::ast::*;
use crate::diagnostic::{Diagnostic, Span, closest, position};
use crate::lexer::{Keyword, Part, Token, TokenKind, lex};

/// Hata zaten listeye eklendi, çözümleme geri sarılıyor.
struct Failed;
type Parsed<T> = Result<T, Failed>;

/// Derin iç içe yazım yığını taşırmasın.
const DEPTH_LIMIT: u32 = 200;

pub fn parse(source: &str, base: u32) -> (Program, Vec<Diagnostic>) {
    let (tokens, mut errors) = lex(source, base);
    let mut parser = Parser { tokens, at: 0, parens: 0, depth: 0, errors: Vec::new() };
    let program = parser.program();
    // Yanlış okunmuş bir simgenin satırındaki öbür hatalar çoğunlukla onun sonucudur.
    let line = |error: &Diagnostic| position(source, error.span.start - base).0;
    let broken: Vec<usize> = errors.iter().map(line).collect();
    errors.extend(parser.errors.into_iter().filter(|error| !broken.contains(&line(error))));
    errors.sort_by_key(|error| error.span.start);
    (program, errors)
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    /// Parantez ve köşeli ayraç içinde satır sonu deyimi bitirmez.
    parens: u32,
    depth: u32,
    errors: Vec<Diagnostic>,
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.at]
    }

    fn span(&self) -> Span {
        self.token().span
    }

    fn last_span(&self) -> Span {
        self.tokens[self.at.saturating_sub(1)].span
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.at].clone();
        if token.kind != TokenKind::End {
            self.at += 1;
        }
        token
    }

    fn is(&self, symbol: &str) -> bool {
        matches!(self.token().kind, TokenKind::Symbol(s) if s == symbol)
    }

    fn is_keyword(&self, keyword: Keyword) -> bool {
        self.token().kind == TokenKind::Keyword(keyword)
    }

    /// Önceki deyimin devamı olabilecek simge: aynı satırda ya da parantez içinde.
    fn continues(&self) -> bool {
        self.parens > 0 || !self.token().after_newline
    }

    fn eat(&mut self, symbol: &str) -> bool {
        let found = self.is(symbol);
        if found {
            self.at += 1;
        }
        found
    }

    fn eat_keyword(&mut self, keyword: Keyword) -> bool {
        let found = self.is_keyword(keyword);
        if found {
            self.at += 1;
        }
        found
    }

    fn fail<T>(&mut self, error: Diagnostic) -> Parsed<T> {
        self.errors.push(error);
        Err(Failed)
    }

    fn unexpected<T>(&mut self, wanted: &str) -> Parsed<T> {
        let found = match &self.token().kind {
            TokenKind::End => "dosya bitti".into(),
            TokenKind::Name(name) | TokenKind::TypeName(name) => format!("`{name}` geldi"),
            TokenKind::Keyword(keyword) => format!("`{}` geldi", keyword.text()),
            TokenKind::Symbol(symbol) => format!("`{symbol}` geldi"),
            TokenKind::Int(_) | TokenKind::Float(_) => "sayı geldi".into(),
            TokenKind::Text(_) => "metin geldi".into(),
        };
        let error = Diagnostic::new(self.span(), format!("{wanted} bekleniyordu, {found}."));
        self.fail(error)
    }

    fn expect(&mut self, symbol: &'static str) -> Parsed<Span> {
        let span = self.span();
        if self.eat(symbol) { Ok(span) } else { self.unexpected(&format!("`{symbol}`")) }
    }

    /// Kullanılmayacak değere ad yerine `_` yazılabilir.
    fn name_or_blank(&mut self, wanted: &str) -> Parsed<Name> {
        let span = self.span();
        if self.eat("_") { Ok(Name { text: "_".into(), span }) } else { self.name(wanted) }
    }

    fn name(&mut self, wanted: &str) -> Parsed<Name> {
        let span = self.span();
        match &self.token().kind {
            TokenKind::Name(text) => {
                let text = text.clone();
                self.at += 1;
                Ok(Name { text, span })
            }
            TokenKind::TypeName(text) => {
                let error = Diagnostic::new(span, format!("{wanted} küçük harfle başlamalı."))
                    .hint(format!("Büyük harfle başlayan adlar yapı ve çeşitler içindir. `{}` yaz.", lower_first(text)));
                self.fail(error)
            }
            _ => self.unexpected(wanted),
        }
    }

    fn type_name(&mut self, wanted: &str) -> Parsed<Name> {
        let span = self.span();
        match &self.token().kind {
            TokenKind::TypeName(text) => {
                let text = text.clone();
                self.at += 1;
                Ok(Name { text, span })
            }
            TokenKind::Name(_) => self.fail(Diagnostic::new(span, format!("{wanted} büyük harfle başlamalı."))),
            _ => self.unexpected(wanted),
        }
    }

    /// Ayraçlar arasında virgülle ayrılmış öğeler. Sondaki virgül serbesttir.
    fn separated<T>(&mut self, close: &'static str, mut item: impl FnMut(&mut Self) -> Parsed<T>) -> Parsed<Vec<T>> {
        let open = self.last_span();
        let parens = self.parens;
        self.parens += 1;
        let mut items = Vec::new();
        let result = loop {
            if self.eat(close) {
                break Ok(items);
            }
            match item(self) {
                Ok(value) => items.push(value),
                Err(failed) => break Err(failed),
            }
            if !self.eat(",") && !self.is(close) {
                if self.token().after_newline {
                    break self.fail(Diagnostic::new(open, format!("Bu ayraç kapanmamış, `{close}` eksik.")));
                }
                break self.unexpected(&format!("`,` ya da `{close}`"));
            }
        };
        self.parens = parens;
        result
    }

    fn deeper<T>(&mut self, parse: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        if self.depth >= DEPTH_LIMIT {
            let error = Diagnostic::new(self.span(), "İfade çok fazla iç içe.");
            return self.fail(error);
        }
        let depth = self.depth;
        self.depth += 1;
        let result = parse(self);
        self.depth = depth;
        result
    }

    fn program(&mut self) -> Program {
        let mut program = Program::default();
        while self.token().kind != TokenKind::End {
            let start = self.at;
            let parsed = match &self.token().kind {
                TokenKind::Keyword(Keyword::Function | Keyword::Builtin) => self.function().map(|item| program.functions.push(item)),
                TokenKind::Keyword(Keyword::Struct) => self.structure().map(|item| program.structs.push(item)),
                TokenKind::Keyword(Keyword::Enum) => self.enumeration().map(|item| program.enums.push(item)),
                _ => self.stmt().map(|stmt| program.main.stmts.push(stmt)),
            };
            let parsed = parsed.and_then(|()| self.end_of_statement());
            if parsed.is_err() {
                self.recover(start, true);
            }
        }
        program.main.span = Span { start: self.span().start, end: self.span().end };
        program
    }

    fn end_of_statement(&mut self) -> Parsed<()> {
        if self.token().after_newline || self.is("}") || self.token().kind == TokenKind::End {
            return Ok(());
        }
        // `If x > 3` ya da `degisken x = 1`: ad gibi okunmuş ilk sözcük anahtar sözcük olabilir.
        let mut first = self.at - 1;
        while first > 0 && !self.tokens[first].after_newline {
            first -= 1;
        }
        if let TokenKind::Name(word) | TokenKind::TypeName(word) = &self.tokens[first].kind
            && let Some(keyword) = keyword_like(word)
        {
            let error = Diagnostic::new(self.tokens[first].span, format!("`{word}` burada anlaşılmadı."))
                .hint(format!("`{keyword}` mi demek istedin?"));
            return self.fail(error);
        }
        if self.is("=") {
            let error = Diagnostic::new(self.span(), "`=` burada kullanılamaz.").hint("Karşılaştırma `==` ile yazılır.");
            return self.fail(error);
        }
        if let TokenKind::Name(name) = &self.tokens[self.at - 1].kind
            && matches!(self.token().kind, TokenKind::Name(_) | TokenKind::Int(_) | TokenKind::Float(_) | TokenKind::Text(_))
        {
            let error = Diagnostic::new(self.span(), "Satır sonu bekleniyordu.").hint(format!("İşlev parantezle çağrılır: {name}(...)"));
            return self.fail(error);
        }
        self.unexpected("Satır sonu")
    }

    /// Yeni bir satırın başındaki deyime ya da bloğun sonuna kadar atlar.
    fn recover(&mut self, start: usize, top: bool) {
        self.parens = 0;
        self.depth = 0;
        if self.at == start {
            self.advance();
        }
        let mut braces = 0;
        for token in &self.tokens[start..self.at] {
            braces += i32::from(token.kind == TokenKind::Symbol("{")) - i32::from(token.kind == TokenKind::Symbol("}"));
        }
        loop {
            match self.token().kind {
                TokenKind::End => return,
                TokenKind::Symbol("}") if braces <= 0 && !top => return,
                TokenKind::Keyword(Keyword::Function | Keyword::Struct | Keyword::Enum) if self.token().after_newline => return,
                _ if braces <= 0 && self.token().after_newline && !self.is("}") => return,
                TokenKind::Symbol("{") => braces += 1,
                TokenKind::Symbol("}") => braces -= 1,
                _ => {}
            }
            self.advance();
        }
    }

    fn generics(&mut self) -> Parsed<Vec<Name>> {
        if !self.eat("<") {
            return Ok(Vec::new());
        }
        self.separated(">", |parser| parser.type_name("Tür adı"))
    }

    fn field(&mut self) -> Parsed<Field> {
        let name = self.name("Ad")?;
        if !self.is(":") {
            let error =
                Diagnostic::new(name.span, format!("`{}` için tür yazılmamış.", name.text)).hint(format!("Örneğin: {}: tam", name.text));
            return self.fail(error);
        }
        self.expect(":")?;
        Ok(Field { name, ty: self.type_expr()? })
    }

    fn function(&mut self) -> Parsed<Function> {
        let builtin = self.eat_keyword(Keyword::Builtin);
        if !self.eat_keyword(Keyword::Function) {
            return self.unexpected("`işlev`");
        }
        let name = self.name("İşlev adı")?;
        let generics = self.generics()?;
        self.expect("(")?;
        let params = self.separated(")", Self::field)?;
        let result = if self.eat("->") { Some(self.type_expr()?) } else { None };
        let body = if builtin { None } else { Some(self.block()?) };
        Ok(Function { name, generics, params, result, body })
    }

    fn structure(&mut self) -> Parsed<Struct> {
        self.at += 1;
        let name = self.type_name("Yapı adı")?;
        let generics = self.generics()?;
        self.expect("{")?;
        Ok(Struct { name, generics, fields: self.members(Self::field)? })
    }

    fn enumeration(&mut self) -> Parsed<Enum> {
        self.at += 1;
        let name = self.type_name("Çeşit adı")?;
        let generics = self.generics()?;
        self.expect("{")?;
        let variants = self.members(|parser| {
            let name = parser.type_name("Durum adı")?;
            let fields = if parser.eat("(") { parser.separated(")", Self::type_expr)? } else { Vec::new() };
            Ok((name, fields))
        })?;
        Ok(Enum { name, generics, variants })
    }

    /// Yapı alanları ve çeşit durumları: virgülle ya da satır sonuyla ayrılır.
    fn members<T>(&mut self, mut item: impl FnMut(&mut Self) -> Parsed<T>) -> Parsed<Vec<T>> {
        let mut items = Vec::new();
        while !self.eat("}") {
            items.push(item(self)?);
            if !self.eat(",") && !self.token().after_newline && !self.is("}") {
                return self.unexpected("`,` ya da satır sonu");
            }
        }
        Ok(items)
    }

    fn type_expr(&mut self) -> Parsed<TypeExpr> {
        self.deeper(|parser| {
            let start = parser.span();
            let kind = match parser.token().kind.clone() {
                TokenKind::Name(name) | TokenKind::TypeName(name) => {
                    parser.at += 1;
                    let args = if parser.eat("<") { parser.separated(">", Self::type_expr)? } else { Vec::new() };
                    TypeExprKind::Name(name, args)
                }
                TokenKind::Symbol("[") => {
                    parser.at += 1;
                    let item = parser.type_expr()?;
                    parser.expect("]")?;
                    TypeExprKind::List(Box::new(item))
                }
                TokenKind::Symbol("(") => {
                    parser.at += 1;
                    let params = parser.separated(")", Self::type_expr)?;
                    parser.expect("->")?;
                    TypeExprKind::Function(params, Box::new(parser.type_expr()?))
                }
                _ => return parser.unexpected("Tür"),
            };
            Ok(TypeExpr { kind, span: start.to(parser.last_span()) })
        })
    }

    fn block(&mut self) -> Parsed<Block> {
        let start = self.span();
        if self.is("=") {
            let error = Diagnostic::new(start, "`{` bekleniyordu, `=` geldi.").hint("Karşılaştırma `==` ile yazılır.");
            return self.fail(error);
        }
        self.expect("{")?;
        let parens = std::mem::take(&mut self.parens);
        let mut stmts = Vec::new();
        while !self.is("}") {
            if self.token().kind == TokenKind::End {
                self.errors.push(Diagnostic::new(start, "Bu `{` kapanmamış."));
                return Err(Failed);
            }
            let start = self.at;
            let depth = self.depth;
            if let Ok(stmt) = self.stmt() {
                stmts.push(stmt);
                if self.end_of_statement().is_ok() {
                    continue;
                }
            }
            self.recover(start, false);
            self.depth = depth;
        }
        self.at += 1;
        self.parens = parens;
        Ok(Block { stmts, span: start.to(self.last_span()) })
    }

    fn stmt(&mut self) -> Parsed<Stmt> {
        let start = self.span();
        let kind = match self.token().kind {
            TokenKind::Keyword(Keyword::Const) => self.declaration(false)?,
            TokenKind::Keyword(Keyword::Var) => self.declaration(true)?,
            TokenKind::Keyword(Keyword::While) => {
                self.at += 1;
                StmtKind::While { condition: self.expr()?, body: self.block()? }
            }
            TokenKind::Keyword(Keyword::For) => self.for_loop()?,
            TokenKind::Keyword(Keyword::Return) => {
                self.at += 1;
                let empty = self.token().after_newline || self.is("}") || self.token().kind == TokenKind::End;
                StmtKind::Return(if empty { None } else { Some(self.expr()?) })
            }
            TokenKind::Keyword(Keyword::Break) => {
                self.at += 1;
                StmtKind::Break
            }
            TokenKind::Keyword(Keyword::Continue) => {
                self.at += 1;
                StmtKind::Continue
            }
            TokenKind::Keyword(keyword @ (Keyword::Function | Keyword::Struct | Keyword::Enum)) => {
                let error = Diagnostic::new(start, format!("`{}` yalnızca dosyanın en üst düzeyinde yazılır.", keyword.text()));
                let error = if keyword == Keyword::Function {
                    error.hint("İçeride `sabit f = x -> x * 2` gibi adsız işlev kullan.")
                } else {
                    error
                };
                return self.fail(error);
            }
            _ => {
                let target = self.expr()?;
                let op = match self.token().kind {
                    TokenKind::Symbol("=") => Some(None),
                    TokenKind::Symbol("+=") => Some(Some(BinaryOp::Add)),
                    TokenKind::Symbol("-=") => Some(Some(BinaryOp::Sub)),
                    TokenKind::Symbol("*=") => Some(Some(BinaryOp::Mul)),
                    TokenKind::Symbol("/=") => Some(Some(BinaryOp::Div)),
                    TokenKind::Symbol("%=") => Some(Some(BinaryOp::Rem)),
                    _ => None,
                };
                match op {
                    Some(op) => {
                        self.at += 1;
                        StmtKind::Assign { target, op, value: self.expr()? }
                    }
                    None => StmtKind::Expr(target),
                }
            }
        };
        Ok(Stmt { kind, span: start.to(self.last_span()) })
    }

    fn declaration(&mut self, mutable: bool) -> Parsed<StmtKind> {
        self.at += 1;
        let name = self.name("Değişken adı")?;
        let ty = if self.eat(":") { Some(self.type_expr()?) } else { None };
        if !self.is("=") {
            let error =
                Diagnostic::new(name.span, format!("`{}` bir değerle başlamalı.", name.text)).hint(format!("Örneğin: {} = 0", name.text));
            return self.fail(error);
        }
        self.at += 1;
        Ok(StmtKind::Let { name, mutable, ty, value: self.expr()? })
    }

    fn for_loop(&mut self) -> Parsed<StmtKind> {
        self.at += 1;
        let name = self.name_or_blank("Değişken adı")?;
        if !self.eat_keyword(Keyword::In) {
            return self.unexpected("`içinde`");
        }
        let from = self.expr()?;
        let over = if self.is("..") || self.is("..=") {
            let inclusive = self.is("..=");
            self.at += 1;
            Iter::Range { from, to: self.expr()?, inclusive }
        } else {
            Iter::Each(from)
        };
        Ok(StmtKind::For { name, over, body: self.block()? })
    }

    fn expr(&mut self) -> Parsed<Expr> {
        self.deeper(|parser| if parser.at_lambda() { parser.lambda() } else { parser.binary(0) })
    }

    fn at_lambda(&self) -> bool {
        let arrow = |at: usize| self.tokens.get(at).is_some_and(|token| token.kind == TokenKind::Symbol("->"));
        match self.token().kind {
            TokenKind::Name(_) | TokenKind::Symbol("_") => arrow(self.at + 1),
            TokenKind::Symbol("(") => {
                let mut depth = 0;
                for (i, token) in self.tokens[self.at..].iter().enumerate() {
                    match token.kind {
                        TokenKind::Symbol("(") => depth += 1,
                        TokenKind::Symbol(")") => depth -= 1,
                        TokenKind::Symbol("{" | "}") | TokenKind::End => return false,
                        _ => {}
                    }
                    if depth == 0 {
                        return arrow(self.at + i + 1);
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn lambda(&mut self) -> Parsed<Expr> {
        let start = self.span();
        let params = if self.eat("(") {
            self.separated(")", |parser| {
                let name = parser.name_or_blank("Parametre adı")?;
                let ty = if parser.eat(":") { Some(parser.type_expr()?) } else { None };
                Ok((name, ty))
            })?
        } else {
            vec![(self.name_or_blank("Parametre adı")?, None)]
        };
        self.expect("->")?;
        let body = if self.is("{") { self.block()? } else { block_of(self.expr()?) };
        Ok(Expr { kind: ExprKind::Lambda { params, body }, span: start.to(self.last_span()) })
    }

    fn binary_op(&self) -> Option<(BinaryOp, u8)> {
        use BinaryOp::*;
        if !self.continues() {
            return None;
        }
        Some(match self.token().kind {
            TokenKind::Keyword(Keyword::Or) => (Or, 1),
            TokenKind::Keyword(Keyword::And) => (And, 2),
            TokenKind::Symbol(symbol) => match symbol {
                "==" => (Equal, 4),
                "!=" => (NotEqual, 4),
                "<" => (Less, 4),
                "<=" => (LessEqual, 4),
                ">" => (Greater, 4),
                ">=" => (GreaterEqual, 4),
                "+" => (Add, 5),
                "-" => (Sub, 5),
                "*" => (Mul, 6),
                "/" => (Div, 6),
                "%" => (Rem, 6),
                _ => return None,
            },
            _ => return None,
        })
    }

    fn binary(&mut self, min: u8) -> Parsed<Expr> {
        let start = self.span();
        let mut left = if min <= 3 && self.eat_keyword(Keyword::Not) {
            let value = self.deeper(|parser| parser.binary(3))?;
            Expr { span: start.to(value.span), kind: ExprKind::Not(Box::new(value)) }
        } else {
            self.unary()?
        };
        let mut compared = false;
        while let Some((op, power)) = self.binary_op().filter(|(_, power)| *power >= min) {
            if op.is_comparison() && std::mem::replace(&mut compared, true) {
                let error = Diagnostic::new(self.span(), "Karşılaştırmalar art arda yazılamaz.").hint("`ve` ile ayır: a < b ve b < c");
                return self.fail(error);
            }
            compared &= op.is_comparison();
            self.at += 1;
            let right = self.binary(power + 1)?;
            left = Expr { span: start.to(right.span), kind: ExprKind::Binary(op, Box::new(left), Box::new(right)) };
        }
        Ok(left)
    }

    fn unary(&mut self) -> Parsed<Expr> {
        let start = self.span();
        if !self.eat("-") {
            return self.postfix();
        }
        if let TokenKind::Int(value) = self.token().kind {
            // En küçük `tam` ancak eksiyle birlikte yazılabilir. `-2.mutlak()` ise -(2.mutlak()) değil, (-2).mutlak() olur.
            self.at += 1;
            let literal = Expr { kind: ExprKind::Int((value as i64).wrapping_neg()), span: start.to(self.last_span()) };
            return self.suffixes(literal);
        }
        let value = self.deeper(Self::unary)?;
        let span = start.to(value.span);
        Ok(Expr {
            kind: if let ExprKind::Float(value) = value.kind { ExprKind::Float(-value) } else { ExprKind::Negate(Box::new(value)) },
            span,
        })
    }

    fn postfix(&mut self) -> Parsed<Expr> {
        let primary = self.primary()?;
        self.suffixes(primary)
    }

    fn suffixes(&mut self, mut expr: Expr) -> Parsed<Expr> {
        loop {
            let start = expr.span;
            // Zincir alt satırda noktayla sürebilir.
            if self.eat(".") {
                let name = self.name("Alan ya da işlev adı")?;
                let kind = if self.is("(") && self.continues() {
                    self.at += 1;
                    ExprKind::Method { object: Box::new(expr), name, args: self.separated(")", Self::expr)? }
                } else {
                    ExprKind::Field { object: Box::new(expr), name }
                };
                expr = Expr { kind, span: start.to(self.last_span()) };
                continue;
            }
            if !self.continues() {
                return Ok(expr);
            }
            let kind = if self.eat("(") {
                ExprKind::Call { callee: Box::new(expr), args: self.separated(")", Self::expr)? }
            } else if self.eat("[") {
                let parens = self.parens;
                self.parens += 1;
                let index = self.expr();
                self.parens = parens;
                let index = Box::new(index?);
                self.expect("]")?;
                ExprKind::Index { object: Box::new(expr), index }
            } else {
                return Ok(expr);
            };
            expr = Expr { kind, span: start.to(self.last_span()) };
        }
    }

    fn primary(&mut self) -> Parsed<Expr> {
        let Token { kind, span, .. } = self.token().clone();
        let kind = match kind {
            TokenKind::Int(value) => {
                self.at += 1;
                match i64::try_from(value) {
                    Ok(value) => ExprKind::Int(value),
                    Err(_) => return self.fail(Diagnostic::new(span, "Bu sayı `tam` türüne sığmıyor.")),
                }
            }
            TokenKind::Float(value) => {
                self.at += 1;
                ExprKind::Float(value)
            }
            TokenKind::Keyword(Keyword::True | Keyword::False) => {
                self.at += 1;
                ExprKind::Bool(kind == TokenKind::Keyword(Keyword::True))
            }
            TokenKind::Text(parts) => {
                self.at += 1;
                ExprKind::Text(parts.into_iter().map(|part| self.text_part(part)).collect())
            }
            TokenKind::Name(name) => {
                self.at += 1;
                ExprKind::Name(name)
            }
            TokenKind::TypeName(text) => {
                self.at += 1;
                let parens = self.is("(") && self.continues();
                let args = if parens {
                    self.at += 1;
                    self.separated(")", Self::argument)?
                } else {
                    Vec::new()
                };
                ExprKind::Construct { name: Name { text, span }, args, parens }
            }
            TokenKind::Symbol("(") => {
                self.at += 1;
                let parens = self.parens;
                self.parens += 1;
                let inner = self.expr();
                self.parens = parens;
                let inner = inner?;
                self.expect(")")?;
                return Ok(Expr { kind: inner.kind, span: span.to(self.last_span()) });
            }
            TokenKind::Symbol("[") => {
                self.at += 1;
                ExprKind::List(self.separated("]", Self::expr)?)
            }
            TokenKind::Keyword(Keyword::If) => self.if_expr()?,
            TokenKind::Keyword(Keyword::Match) => self.match_expr()?,
            _ => return self.unexpected("İfade"),
        };
        Ok(Expr { kind, span: span.to(self.last_span()) })
    }

    fn argument(&mut self) -> Parsed<(Option<Name>, Expr)> {
        let labelled = matches!(self.token().kind, TokenKind::Name(_))
            && self.tokens.get(self.at + 1).is_some_and(|token| token.kind == TokenKind::Symbol(":"));
        let label = if labelled {
            let name = self.name("Alan adı")?;
            self.at += 1;
            Some(name)
        } else {
            None
        };
        Ok((label, self.expr()?))
    }

    fn text_part(&mut self, part: Part) -> TextPart {
        let tokens = match part {
            Part::Text(text) => return TextPart::Text(text),
            Part::Code(tokens) => tokens,
        };
        let mut inner = Parser { tokens, at: 0, parens: 1, depth: self.depth + 1, errors: Vec::new() };
        let span = inner.span();
        let parsed = inner.expr().and_then(|expr| if inner.token().kind == TokenKind::End { Ok(expr) } else { inner.unexpected("`}`") });
        self.errors.append(&mut inner.errors);
        TextPart::Code(parsed.unwrap_or(Expr { kind: ExprKind::Error, span }))
    }

    fn if_expr(&mut self) -> Parsed<ExprKind> {
        self.at += 1;
        let condition = Box::new(self.expr()?);
        let then = self.block()?;
        let otherwise = if !self.eat_keyword(Keyword::Else) {
            None
        } else if self.is_keyword(Keyword::If) {
            let start = self.span();
            let kind = self.deeper(Self::if_expr)?;
            Some(block_of(Expr { kind, span: start.to(self.last_span()) }))
        } else {
            Some(self.block()?)
        };
        Ok(ExprKind::If { condition, then, otherwise })
    }

    fn match_expr(&mut self) -> Parsed<ExprKind> {
        self.at += 1;
        let value = Box::new(self.expr()?);
        self.expect("{")?;
        let parens = std::mem::take(&mut self.parens);
        let mut arms = Vec::new();
        while !self.eat("}") {
            let pattern = self.pattern()?;
            self.expect("->")?;
            let body = if self.is("{") {
                self.block()?
            } else {
                let stmt = self.stmt()?;
                Block { span: stmt.span, stmts: vec![stmt] }
            };
            arms.push(Arm { pattern, body });
            if !self.eat(",") && !self.token().after_newline && !self.is("}") {
                return self.unexpected("Satır sonu");
            }
        }
        self.parens = parens;
        Ok(ExprKind::Match { value, arms })
    }

    fn pattern(&mut self) -> Parsed<Pattern> {
        self.deeper(|parser| {
            let start = parser.span();
            let token = parser.token().kind.clone();
            parser.advance();
            let kind = match token {
                TokenKind::Symbol("_") => PatternKind::Any,
                TokenKind::Symbol("-") => match parser.advance().kind {
                    TokenKind::Int(value) => PatternKind::Int((value as i64).wrapping_neg()),
                    _ => {
                        parser.at -= 1;
                        return parser.unexpected("Sayı");
                    }
                },
                TokenKind::Int(value) if value <= i64::MAX as u64 => PatternKind::Int(value as i64),
                TokenKind::Keyword(Keyword::True) => PatternKind::Bool(true),
                TokenKind::Keyword(Keyword::False) => PatternKind::Bool(false),
                TokenKind::Name(name) => PatternKind::Bind(name),
                TokenKind::TypeName(name) => {
                    let fields = if parser.eat("(") { parser.separated(")", Self::pattern)? } else { Vec::new() };
                    PatternKind::Variant(name, fields)
                }
                TokenKind::Text(parts) => match &parts[..] {
                    [Part::Text(text)] => PatternKind::Text(text.clone()),
                    _ => return parser.fail(Diagnostic::new(start, "Kalıptaki metnin içinde `{...}` olamaz.")),
                },
                TokenKind::Float(_) => {
                    let error = Diagnostic::new(start, "Kesirli sayı kalıp olamaz.").hint("Karşılaştırmak için `eğer` kullan.");
                    return parser.fail(error);
                }
                _ => {
                    parser.at -= usize::from(parser.at > 0 && token != TokenKind::End);
                    return parser.unexpected("Kalıp");
                }
            };
            Ok(Pattern { kind, span: start.to(parser.last_span()) })
        })
    }
}

fn block_of(expr: Expr) -> Block {
    let span = expr.span;
    Block { stmts: vec![Stmt { kind: StmtKind::Expr(expr), span }], span }
}

pub fn lower_first(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some('I') => format!("ı{}", chars.as_str()),
        Some('İ') => format!("i{}", chars.as_str()),
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Başka dilden gelen ya da Türkçe harfsiz yazılmış anahtar sözcük.
fn keyword_like(word: &str) -> Option<&'static str> {
    let foreign = match word {
        "if" => "eğer",
        "else" => "değilse",
        "while" => "sürece",
        "for" => "her",
        "function" | "fn" | "def" | "func" => "işlev",
        "let" | "const" => "sabit",
        "var" => "değişken",
        "return" => "dön",
        "break" => "kır",
        "continue" => "atla",
        "struct" | "class" => "yapı",
        "enum" => "çeşit",
        "match" | "switch" => "seç",
        _ => "",
    };
    if !foreign.is_empty() {
        return Some(foreign);
    }
    let name: Rc<str> = word.into();
    closest(&name, Keyword::ALL.iter().map(|(text, _)| *text).filter(|text| *text != "yerleşik"))
}
