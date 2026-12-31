//! Adları çözer, türleri bulur ve denetler.
//!
//! İşlevlerin parametre ve sonuç türleri yazılıdır, gövdedekiler birleştirmeyle bulunur. Beklenen tür aşağı doğru
//! taşınır, böylece `liste.eşle(x -> x * 2)` içinde `x`in türü yazılmadan bilinir.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{self, BinaryOp, Name, TypeExpr, TypeExprKind};
use crate::coverage;
use crate::diagnostic::{Diagnostic, Span, closest};
use crate::hir::*;

const TYPE_NAMES: &[&str] = &["tam", "kesir", "mantık", "metin", "hiç"];

const MAYBE_MISSING: &str = "Değer olmayabilir. `seç` ile bak ya da `.yoksa(...)` ile yedek ver.";

#[derive(Clone, Copy)]
enum TypeId {
    Struct(StructId),
    Enum(EnumId),
}

/// Sonuç: denetlenmiş program ve ana işlevin sırası.
pub fn check(prelude: &ast::Program, user: &ast::Program) -> (Program, FunctionId, Vec<Diagnostic>) {
    let mut checker = Checker::default();
    checker.declare_types(&[prelude, user]);
    checker.top_names = top_names(&user.main);
    let first_user = prelude.functions.len();
    for (i, function) in prelude.functions.iter().chain(&user.functions).enumerate() {
        checker.declare_function(function, i >= first_user);
    }
    for (id, function) in prelude.functions.iter().chain(&user.functions).enumerate() {
        if let Some(block) = &function.body {
            checker.function(id, function, block);
        }
    }
    let main = checker.main(&user.main);
    checker.errors.sort_by_key(|error| error.span.start);
    checker.errors.dedup();
    (checker.program, main, checker.errors)
}

#[derive(Default)]
struct Checker {
    program: Program,
    functions: HashMap<Rc<str>, Vec<FunctionId>>,
    types: HashMap<Rc<str>, TypeId>,
    variants: HashMap<Rc<str>, (EnumId, usize)>,
    errors: Vec<Diagnostic>,
    // Aşağısı o an denetlenen işleve aittir.
    generics: Vec<Rc<str>>,
    vars: Vec<Option<Type>>,
    locals: Vec<Local>,
    /// Değişkenin kaç adsız işlev içeride tanımlandığı.
    levels: Vec<usize>,
    scopes: Vec<HashMap<Rc<str>, LocalId>>,
    frames: Vec<Frame>,
    /// İşlev denetlenmeye başlarken bildirilmiş hata sayısı.
    errors_before: usize,
    /// Başka hatası olan işlevde belirsiz kalan türler ayrıca bildirilmez, çoğu o hatanın sonucudur.
    broken: bool,
    /// Dosyanın üstündeki değişkenler, işlev içinden kullanılınca iyi bir ileti verebilmek için.
    top_names: Vec<Rc<str>>,
}

/// İçinde bulunulan işlev ya da adsız işlev.
struct Frame {
    result: Type,
    captures: Vec<LocalId>,
    /// Açık döngüler; `kır` görüldü mü?
    loops: Vec<bool>,
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    /// Değeri kullanılacak, varsa beklenen türü.
    Value(Option<&'a Type>),
    Statement,
}

fn span_error(ty: Type, span: Span) -> Expr {
    Expr { kind: ExprKind::Error, ty, span }
}

impl Checker {
    fn error(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(Diagnostic::new(span, message));
    }

    fn error_hint(&mut self, span: Span, message: impl Into<String>, hint: impl Into<String>) {
        self.errors.push(Diagnostic::new(span, message).hint(hint));
    }

    // Bildirimler

    fn declare_types(&mut self, programs: &[&ast::Program]) {
        for item in programs.iter().flat_map(|program| &program.structs) {
            let id = self.program.structs.len();
            self.declare_type(&item.name, TypeId::Struct(id));
            if &*item.name.text == "Sözlük" && item.name.span.in_prelude() {
                self.program.map = Some(id);
            }
            self.program.structs.push(Struct { name: item.name.text.clone(), generics: names(&item.generics), fields: Vec::new() });
        }
        for item in programs.iter().flat_map(|program| &program.enums) {
            let id = self.program.enums.len();
            self.declare_type(&item.name, TypeId::Enum(id));
            self.program.enums.push(Enum { name: item.name.text.clone(), generics: names(&item.generics), variants: Vec::new() });
        }
        for (id, item) in programs.iter().flat_map(|program| &program.structs).enumerate() {
            self.generics = names(&item.generics);
            let mut fields: Vec<(Rc<str>, Type)> = Vec::new();
            for field in &item.fields {
                if fields.iter().any(|(name, _)| *name == field.name.text) {
                    self.error(field.name.span, format!("`{}` alanı iki kez yazılmış.", field.name.text));
                }
                let ty = self.value_type(&field.ty);
                fields.push((field.name.text.clone(), ty));
            }
            self.program.structs[id].fields = fields;
        }
        for (id, item) in programs.iter().flat_map(|program| &program.enums).enumerate() {
            self.generics = names(&item.generics);
            for (index, (name, fields)) in item.variants.iter().enumerate() {
                if self.variants.insert(name.text.clone(), (id, index)).is_some() || self.types_has_struct(&name.text) {
                    self.error(name.span, format!("`{}` adı zaten kullanılıyor.", name.text));
                }
                let fields = fields.iter().map(|field| self.value_type(field)).collect();
                self.program.enums[id].variants.push((name.text.clone(), fields));
            }
            if item.variants.is_empty() {
                self.error(item.name.span, "Çeşidin en az bir durumu olmalı.");
            }
        }
    }

    fn types_has_struct(&self, name: &str) -> bool {
        matches!(self.types.get(name), Some(TypeId::Struct(_)))
    }

    fn declare_type(&mut self, name: &Name, id: TypeId) {
        if self.types.insert(name.text.clone(), id).is_some() {
            self.error(name.span, format!("`{}` adı zaten kullanılıyor.", name.text));
        }
    }

    fn declare_function(&mut self, function: &ast::Function, user: bool) {
        self.generics = names(&function.generics);
        let params: Vec<Type> = function.params.iter().map(|param| self.value_type(&param.ty)).collect();
        let result = match &function.result {
            Some(ty) => self.type_expr(ty),
            None if &*function.name.text == "dur" && !user => Type::Never,
            None => Type::Unit,
        };
        let id = self.program.functions.len();
        let name = function.name.text.clone();
        let rivals = self.functions.entry(name.clone()).or_default();
        let twin = rivals.iter().position(|rival| {
            let head = |params: &[Type]| params.first().and_then(head_of);
            head(&self.program.functions[*rival].params) == head(&params)
        });
        match twin {
            // Kullanıcı hazır bir işlevi kendisininkiyle değiştirebilir.
            Some(twin) if self.program.functions[rivals[twin]].span.in_prelude() && user => rivals[twin] = id,
            Some(_) => {
                rivals.push(id);
                let hint = "Aynı adlı işlevler ancak ilk parametreleri farklı türdeyse bir arada olabilir.";
                self.error_hint(function.name.span, format!("`{name}` işlevi zaten var."), hint);
            }
            None => rivals.push(id),
        }
        if !user && name.starts_with('_') {
            self.program.helpers.insert(name.clone(), id);
        }
        let span = function.name.span;
        self.program.functions.push(Function { name, span, generics: self.generics.clone(), params, result, body: Body::Builtin });
    }

    fn type_expr(&mut self, ty: &TypeExpr) -> Type {
        match &ty.kind {
            TypeExprKind::List(item) => Type::List(self.value_type(item).into()),
            TypeExprKind::Function(params, result) => {
                Type::Function(params.iter().map(|param| self.value_type(param)).collect(), self.type_expr(result).into())
            }
            TypeExprKind::Name(name, args) => {
                let args: Rc<[Type]> = args.iter().map(|arg| self.value_type(arg)).collect();
                let simple = match &**name {
                    "tam" => Some(Type::Int),
                    "kesir" => Some(Type::Float),
                    "mantık" => Some(Type::Bool),
                    "metin" => Some(Type::Text),
                    "hiç" => Some(Type::Unit),
                    _ => self.generics.iter().position(|generic| generic == name).map(|index| Type::Param(index as u32)),
                };
                let (found, wanted) = match (simple, self.types.get(name)) {
                    (Some(simple), _) => (simple, 0),
                    (None, Some(TypeId::Struct(id))) => (Type::Struct(*id, args.clone()), self.program.structs[*id].generics.len()),
                    (None, Some(TypeId::Enum(id))) => (Type::Enum(*id, args.clone()), self.program.enums[*id].generics.len()),
                    (None, None) => {
                        let known = TYPE_NAMES.iter().copied().chain(self.types.keys().map(|name| &**name));
                        let error = Diagnostic::new(ty.span, format!("`{name}` diye bir tür yok."));
                        self.errors.push(suggest(error, type_alias(name).or_else(|| closest(name, known))));
                        return Type::Error;
                    }
                };
                if args.len() != wanted {
                    let message = match wanted {
                        0 => format!("`{name}` tür parametresi almaz."),
                        _ => format!("`{name}` {wanted} tür parametresi ister, {} verilmiş.", args.len()),
                    };
                    self.error(ty.span, message);
                    return Type::Error;
                }
                found
            }
        }
    }

    /// `hiç` burada olmaz: değer taşıyan bir yer.
    fn value_type(&mut self, ty: &TypeExpr) -> Type {
        let found = self.type_expr(ty);
        if found == Type::Unit {
            self.error(ty.span, "`hiç` yalnızca bir işlev türünün sonucu olabilir.");
            return Type::Error;
        }
        found
    }

    // Türler

    fn fresh(&mut self) -> Type {
        self.vars.push(None);
        Type::Var(self.vars.len() as u32 - 1)
    }

    /// En dıştaki tür biliniyorsa onu verir.
    fn shallow(&self, ty: &Type) -> Type {
        let mut ty = ty;
        while let Type::Var(index) = ty {
            match &self.vars[*index as usize] {
                Some(known) => ty = known,
                None => break,
            }
        }
        ty.clone()
    }

    fn resolve(&self, ty: &Type) -> Type {
        let all = |types: &[Type]| types.iter().map(|ty| self.resolve(ty)).collect();
        match self.shallow(ty) {
            Type::List(item) => Type::List(self.resolve(&item).into()),
            Type::Struct(id, args) => Type::Struct(id, all(&args)),
            Type::Enum(id, args) => Type::Enum(id, all(&args)),
            Type::Function(params, result) => Type::Function(all(&params), self.resolve(&result).into()),
            other => other,
        }
    }

    fn unify(&mut self, a: &Type, b: &Type) -> bool {
        let (a, b) = (self.shallow(a), self.shallow(b));
        match (&a, &b) {
            (Type::Var(x), Type::Var(y)) if x == y => true,
            (Type::Var(index), Type::Error) | (Type::Error, Type::Var(index)) => {
                self.vars[*index as usize] = Some(Type::Error);
                true
            }
            (Type::Error, _) | (_, Type::Error) => true,
            (Type::Var(index), other) | (other, Type::Var(index)) => {
                if self.contains(other, *index) {
                    return false;
                }
                self.vars[*index as usize] = Some(other.clone());
                true
            }
            (Type::List(x), Type::List(y)) => self.unify(x, y),
            (Type::Struct(x, xs), Type::Struct(y, ys)) if x == y => self.unify_all(xs, ys),
            (Type::Enum(x, xs), Type::Enum(y, ys)) if x == y => self.unify_all(xs, ys),
            (Type::Function(xs, x), Type::Function(ys, y)) => xs.len() == ys.len() && self.unify_all(xs, ys) && self.unify(x, y),
            _ => a == b,
        }
    }

    fn unify_all(&mut self, xs: &[Type], ys: &[Type]) -> bool {
        xs.iter().zip(ys).all(|(x, y)| self.unify(x, y))
    }

    fn contains(&self, ty: &Type, var: u32) -> bool {
        match self.shallow(ty) {
            Type::Var(index) => index == var,
            Type::List(item) => self.contains(&item, var),
            Type::Struct(_, args) | Type::Enum(_, args) => args.iter().any(|arg| self.contains(arg, var)),
            Type::Function(params, result) => params.iter().any(|param| self.contains(param, var)) || self.contains(&result, var),
            _ => false,
        }
    }

    fn show(&self, ty: &Type) -> String {
        let all = |types: &[Type]| types.iter().map(|ty| self.show(ty)).collect::<Vec<_>>().join(", ");
        let named = |name: &str, args: &[Type]| if args.is_empty() { name.to_string() } else { format!("{name}<{}>", all(args)) };
        match self.shallow(ty) {
            Type::Int => "tam".into(),
            Type::Float => "kesir".into(),
            Type::Bool => "mantık".into(),
            Type::Text => "metin".into(),
            Type::Unit | Type::Never => "hiç".into(),
            Type::List(item) => format!("[{}]", self.show(&item)),
            Type::Struct(id, args) => named(&self.program.structs[id].name, &args),
            Type::Enum(id, args) => named(&self.program.enums[id].name, &args),
            Type::Function(params, result) => format!("({}) -> {}", all(&params), self.show(&result)),
            Type::Param(index) => self.generics[index as usize].to_string(),
            Type::Var(_) | Type::Error => "?".into(),
        }
    }

    /// `found` türündeki ifade `wanted` istenen yere konabilir mi?
    fn expect(&mut self, span: Span, found: &Type, wanted: &Type) {
        if self.shallow(found) == Type::Never || self.unify(found, wanted) {
            return;
        }
        let (a, b) = (self.shallow(wanted), self.shallow(found));
        let error = Diagnostic::new(span, format!("`{}` bekleniyordu, `{}` geldi.", self.show(wanted), self.show(found)));
        let error = match (&a, &b) {
            (Type::Float, Type::Int) => error.hint("Kesire çevirmek için `kesir(...)` kullan."),
            (Type::Int, Type::Float) => error.hint("Tam sayıya çevirmek için `tam(...)` kullan, ondalık kısım atılır."),
            (Type::Text, _) if b != Type::Unit => error.hint("Metne çevirmek için `metin(...)` ya da \"{...}\" kullan."),
            (_, Type::Enum(id, args)) if &*self.program.enums[*id].name == "Seçenek" && self.unify(&args[0], wanted) => {
                error.hint(MAYBE_MISSING)
            }
            (_, Type::Unit) => error.hint("Değer vermesi gereken bloğun son satırı bir ifade olmalı, `eğer` ise `değilse` ile bitmeli."),
            _ => error,
        };
        self.errors.push(error);
    }

    // Gövdeler

    fn begin(&mut self, generics: Vec<Rc<str>>, result: Type) {
        self.errors_before = self.errors.len();
        self.generics = generics;
        self.vars.clear();
        self.locals.clear();
        self.levels.clear();
        self.scopes = vec![HashMap::new()];
        self.frames = vec![Frame { result, captures: Vec::new(), loops: Vec::new() }];
    }

    fn function(&mut self, id: FunctionId, function: &ast::Function, block: &ast::Block) {
        let signature = &self.program.functions[id];
        let (params, result) = (signature.params.clone(), signature.result.clone());
        self.begin(signature.generics.clone(), result.clone());
        for (param, ty) in function.params.iter().zip(params) {
            if self.scopes[0].contains_key(&param.name.text) {
                self.error(param.name.span, format!("`{}` parametresi iki kez yazılmış.", param.name.text));
            }
            self.declare(&param.name, ty, false);
        }
        let block = self.body(block, &result, function.name.span);
        self.program.functions[id].body = self.finish(block);
    }

    fn main(&mut self, block: &ast::Block) -> FunctionId {
        self.begin(Vec::new(), Type::Unit);
        let checked = self.body(block, &Type::Unit, block.span);
        let body = self.finish(checked);
        let name = "ana".into();
        self.program.functions.push(Function {
            name,
            span: block.span,
            generics: Vec::new(),
            params: Vec::new(),
            result: Type::Unit,
            body,
        });
        self.program.functions.len() - 1
    }

    /// İşlev gövdesi: sonuç bekleniyorsa son ifade sonuçtur.
    fn body(&mut self, block: &ast::Block, result: &Type, name: Span) -> Block {
        if self.shallow(result) == Type::Unit {
            return self.block(block, Mode::Statement);
        }
        let checked = self.block(block, Mode::Value(Some(result)));
        if checked.ty == Type::Unit && checked.value.is_none() && self.shallow(result) != Type::Error {
            if let Type::Var(_) = self.shallow(result) {
                self.unify(result, &Type::Unit);
            } else {
                let message = format!("İşlev `{}` döndürmeli ama sonuna gelince değer yok.", self.show(result));
                self.error_hint(name, message, "Son satıra değeri yaz ya da `dön` kullan.");
            }
        } else {
            let span = block.stmts.last().map_or(block.span, |stmt| stmt.span);
            self.expect(span, &checked.ty, result);
        }
        checked
    }

    fn declare(&mut self, name: &Name, ty: Type, mutable: bool) -> LocalId {
        let id = self.locals.len();
        self.locals.push(Local { name: name.text.clone(), span: name.span, ty, mutable, captured: false });
        self.levels.push(self.frames.len());
        self.scopes.last_mut().unwrap().insert(name.text.clone(), id);
        id
    }

    fn lookup(&mut self, name: &str) -> Option<LocalId> {
        let id = *self.scopes.iter().rev().find_map(|scope| scope.get(name))?;
        for level in self.levels[id]..self.frames.len() {
            self.locals[id].captured = true;
            let captures = &mut self.frames[level].captures;
            if !captures.contains(&id) {
                captures.push(id);
            }
        }
        Some(id)
    }

    fn block(&mut self, block: &ast::Block, mode: Mode) -> Block {
        self.scopes.push(HashMap::new());
        let mut checked = Block { stmts: Vec::new(), value: None, ty: Type::Unit };
        for (i, stmt) in block.stmts.iter().enumerate() {
            if checked.ty == Type::Never {
                self.error(stmt.span, "Buraya hiç gelinmez, önceki satır bloktan çıkıyor.");
                break;
            }
            match (&stmt.kind, mode) {
                (ast::StmtKind::Expr(expr), Mode::Value(expected)) if i + 1 == block.stmts.len() => {
                    let value = self.expr(expr, expected);
                    checked.ty = value.ty.clone();
                    checked.value = Some(Box::new(value));
                }
                _ => {
                    let (stmt, diverges) = self.stmt(stmt);
                    checked.stmts.push(stmt);
                    if diverges {
                        checked.ty = Type::Never;
                    }
                }
            }
        }
        self.scopes.pop();
        checked
    }

    /// Deyim ve ardına geçilip geçilemediği.
    fn stmt(&mut self, stmt: &ast::Stmt) -> (Stmt, bool) {
        let checked = match &stmt.kind {
            ast::StmtKind::Let { name, mutable, ty, value } => {
                let declared = ty.as_ref().map(|ty| self.value_type(ty));
                let value = self.expr(value, declared.as_ref());
                let ty = match declared {
                    Some(declared) => {
                        self.expect(value.span, &value.ty, &declared);
                        declared
                    }
                    None if matches!(self.shallow(&value.ty), Type::Unit | Type::Never) => {
                        self.error(value.span, "Bu ifadenin değeri yok, değişkene konamaz.");
                        Type::Error
                    }
                    None => value.ty.clone(),
                };
                if self.scopes.last().unwrap().contains_key(&name.text) {
                    self.error_hint(
                        name.span,
                        format!("`{}` bu blokta zaten tanımlı.", name.text),
                        "Yeni değer vermek için başına bir şey yazmadan `=` kullan.",
                    );
                }
                Stmt::Let(self.declare(name, ty, *mutable), value)
            }
            ast::StmtKind::Assign { target, op, value } => self.assign(target, *op, value, stmt.span),
            ast::StmtKind::While { condition, body } => {
                let condition = self.condition(condition);
                self.frames.last_mut().unwrap().loops.push(false);
                let body = self.block(body, Mode::Statement);
                let broken = self.frames.last_mut().unwrap().loops.pop().unwrap();
                let endless = matches!(condition.kind, ExprKind::Bool(true)) && !broken;
                return (Stmt::While { condition, body }, endless);
            }
            ast::StmtKind::For { name, over, body } => self.for_loop(name, over, body),
            ast::StmtKind::Return(value) => {
                let result = self.frames.last().unwrap().result.clone();
                let value = value.as_ref().map(|value| {
                    let checked = self.expr(value, Some(&result));
                    if self.shallow(&result) == Type::Unit && self.shallow(&checked.ty) != Type::Unit {
                        self.error_hint(value.span, "Bu işlev değer döndürmüyor.", "Döndürecekse parantezden sonra `-> tür` yaz.");
                    } else {
                        self.expect(value.span, &checked.ty, &result);
                    }
                    checked
                });
                if value.is_none() && !self.unify(&result, &Type::Unit) {
                    let message = format!("`dön` bir değer ister, işlev `{}` döndürüyor.", self.show(&result));
                    self.error(stmt.span, message);
                }
                return (Stmt::Return(value), true);
            }
            ast::StmtKind::Break | ast::StmtKind::Continue => {
                let is_break = matches!(stmt.kind, ast::StmtKind::Break);
                match self.frames.last_mut().unwrap().loops.last_mut() {
                    Some(broken) => *broken |= is_break,
                    None => {
                        let word = if is_break { "kır" } else { "atla" };
                        self.error(stmt.span, format!("`{word}` yalnızca döngü içinde kullanılır."));
                    }
                }
                return (if is_break { Stmt::Break } else { Stmt::Continue }, true);
            }
            ast::StmtKind::Expr(expr) => {
                if let ast::ExprKind::Binary(op, ..) = &expr.kind {
                    let error = Diagnostic::new(expr.span, "Bu ifadenin sonucu kullanılmıyor.");
                    self.errors.push(if *op == BinaryOp::Equal { error.hint("Değer vermek için tek `=` yaz.") } else { error });
                }
                let checked = match &expr.kind {
                    ast::ExprKind::If { condition, then, otherwise } => {
                        self.if_expr(expr.span, condition, then, otherwise.as_ref(), Mode::Statement)
                    }
                    ast::ExprKind::Match { value, arms } => self.match_expr(expr.span, value, arms, Mode::Statement),
                    _ => self.expr(expr, None),
                };
                let diverges = checked.ty == Type::Never;
                return (Stmt::Expr(checked), diverges);
            }
        };
        (checked, false)
    }

    fn for_loop(&mut self, name: &Name, over: &ast::Iter, body: &ast::Block) -> Stmt {
        let (range, each, item) = match over {
            ast::Iter::Range { from, to, inclusive } => {
                let from = self.expr(from, Some(&Type::Int));
                self.expect(from.span, &from.ty, &Type::Int);
                let to = self.expr(to, Some(&Type::Int));
                self.expect(to.span, &to.ty, &Type::Int);
                (Some((from, to, *inclusive)), None, Type::Int)
            }
            ast::Iter::Each(value) => {
                let value = self.expr(value, None);
                let item = match self.shallow(&value.ty) {
                    Type::List(item) => (*item).clone(),
                    Type::Text => Type::Text,
                    Type::Error => Type::Error,
                    other => {
                        let message = format!("`{}` üzerinde dolaşılamaz.", self.show(&other));
                        let hint = if other == Type::Int {
                            "Sayılar için aralık yaz: her i içinde 0..n"
                        } else {
                            "Liste, metin ya da aralık olmalı."
                        };
                        self.error_hint(value.span, message, hint);
                        Type::Error
                    }
                };
                (None, Some(value), item)
            }
        };
        self.scopes.push(HashMap::new());
        let local = self.declare(name, item, false);
        self.frames.last_mut().unwrap().loops.push(false);
        let body = self.block(body, Mode::Statement);
        self.frames.last_mut().unwrap().loops.pop();
        self.scopes.pop();
        match (range, each) {
            (Some((from, to, inclusive)), _) => Stmt::ForRange { local, from, to, inclusive, body },
            (None, over) => Stmt::ForEach { local, over: over.unwrap(), body },
        }
    }

    fn assign(&mut self, target: &ast::Expr, op: Option<BinaryOp>, value: &ast::Expr, span: Span) -> Stmt {
        let place = match &target.kind {
            ast::ExprKind::Name(name) if self.lookup(name).is_none() => {
                let error = Diagnostic::new(target.span, format!("`{name}` tanımlı değil."));
                self.errors.push(error.hint(format!("Yeni değişken böyle başlar: değişken {name} = ...")));
                span_error(Type::Error, target.span)
            }
            _ => self.expr(target, None),
        };
        let value = self.expr(value, Some(&place.ty));
        match op {
            Some(op) => {
                self.arithmetic(op, &place.ty, &value.ty, span);
            }
            None => self.expect(value.span, &value.ty, &place.ty),
        }
        match place.kind {
            ExprKind::Local(local) => {
                if !self.locals[local].mutable {
                    let name = self.locals[local].name.clone();
                    let error = Diagnostic::new(target.span, format!("`{name}` değiştirilemez."));
                    self.errors.push(error.hint(format!("Değişecekse `değişken {name}` diye tanımla.")));
                }
                Stmt::Assign { local, op, value, span }
            }
            ExprKind::Field { object, field } => Stmt::SetField { object: *object, field, op, value, span },
            ExprKind::Index { object, index } => {
                if self.shallow(&object.ty) == Type::Text {
                    self.error_hint(target.span, "Metnin harfleri değiştirilemez.", "Yeni bir metin oluştur.");
                }
                Stmt::SetIndex { list: *object, index: *index, op, value, span }
            }
            ExprKind::Error => Stmt::Expr(value),
            _ => {
                self.error(target.span, "Buna değer verilemez.");
                Stmt::Expr(value)
            }
        }
    }

    // İfadeler

    fn condition(&mut self, expr: &ast::Expr) -> Expr {
        let checked = self.expr(expr, Some(&Type::Bool));
        self.expect(expr.span, &checked.ty, &Type::Bool);
        checked
    }

    fn expr(&mut self, expr: &ast::Expr, expected: Option<&Type>) -> Expr {
        let span = expr.span;
        let expected_type = expected.map(|ty| self.shallow(ty));
        let (kind, ty) = match &expr.kind {
            ast::ExprKind::Int(value) if expected_type == Some(Type::Float) => (ExprKind::Float(*value as f64), Type::Float),
            ast::ExprKind::Int(value) => (ExprKind::Int(*value), Type::Int),
            ast::ExprKind::Float(value) => (ExprKind::Float(*value), Type::Float),
            ast::ExprKind::Bool(value) => (ExprKind::Bool(*value), Type::Bool),
            ast::ExprKind::Text(parts) => (self.text(parts), Type::Text),
            ast::ExprKind::Name(name) => return self.name(name, span, expected_type.as_ref()),
            ast::ExprKind::List(items) => {
                let item = match &expected_type {
                    Some(Type::List(item)) => (**item).clone(),
                    _ => self.fresh(),
                };
                let mut checked = Vec::new();
                for value in items {
                    let value = self.expr(value, Some(&item));
                    self.expect(value.span, &value.ty, &item);
                    checked.push(value);
                }
                (ExprKind::List(checked), Type::List(item.into()))
            }
            ast::ExprKind::Not(value) => (ExprKind::Not(Box::new(self.condition(value))), Type::Bool),
            ast::ExprKind::Negate(value) => {
                let value = self.expr(value, expected);
                let ty = self.shallow(&value.ty);
                if !matches!(ty, Type::Int | Type::Float | Type::Error) {
                    let message = format!("`{}` türünün eksisi olmaz.", self.show(&ty));
                    self.error(span, message);
                }
                (ExprKind::Negate(Box::new(value)), ty)
            }
            ast::ExprKind::Binary(op, left, right) => return self.binary(*op, left, right, span, expected),
            ast::ExprKind::Call { callee, args } => return self.call(callee, args, span),
            ast::ExprKind::Method { object, name, args } => {
                let object = self.expr(object, None);
                let field = self.field_of(&object.ty, &name.text);
                if let Some((field, ty @ Type::Function(..))) = field {
                    let callee = Expr { span: object.span.to(name.span), ty, kind: ExprKind::Field { object: Box::new(object), field } };
                    return self.call_value(callee, args, span);
                }
                return self.call_named(name, Some(object), args, span);
            }
            ast::ExprKind::Construct { name, args, parens } => return self.construct(name, args, *parens, span, expected_type.as_ref()),
            ast::ExprKind::Field { object, name } => {
                let object = self.expr(object, None);
                match self.field_of(&object.ty, &name.text) {
                    Some((field, ty)) => (ExprKind::Field { object: Box::new(object), field }, ty),
                    None => {
                        self.no_field(&object.ty, name, object.span);
                        (ExprKind::Error, Type::Error)
                    }
                }
            }
            ast::ExprKind::Index { object, index } => {
                let object = self.expr(object, None);
                let index = self.expr(index, Some(&Type::Int));
                self.expect(index.span, &index.ty, &Type::Int);
                let ty = match self.shallow(&object.ty) {
                    Type::List(item) => (*item).clone(),
                    Type::Text => Type::Text,
                    Type::Error => Type::Error,
                    other => {
                        let error = Diagnostic::new(object.span, format!("`{}` türünde `[...]` kullanılamaz.", self.show(&other)));
                        let is_map = matches!(&other, Type::Struct(id, _) if self.program.map == Some(*id));
                        self.errors.push(if is_map { error.hint("Sözlükten okumak için `.al(anahtar)` kullan.") } else { error });
                        Type::Error
                    }
                };
                (ExprKind::Index { object: Box::new(object), index: Box::new(index) }, ty)
            }
            ast::ExprKind::If { condition, then, otherwise } => {
                return self.if_expr(span, condition, then, otherwise.as_ref(), Mode::Value(expected));
            }
            ast::ExprKind::Match { value, arms } => return self.match_expr(span, value, arms, Mode::Value(expected)),
            ast::ExprKind::Lambda { params, body } => self.lambda(params, body, expected_type.as_ref(), span),
            ast::ExprKind::Error => (ExprKind::Error, Type::Error),
        };
        Expr { kind, ty, span }
    }

    fn text(&mut self, parts: &[ast::TextPart]) -> ExprKind {
        if let [ast::TextPart::Text(text)] = parts {
            return ExprKind::Text(text.as_str().into());
        }
        let parts = parts.iter().map(|part| match part {
            ast::TextPart::Text(text) => Expr { kind: ExprKind::Text(text.as_str().into()), ty: Type::Text, span: Span::default() },
            ast::TextPart::Code(expr) => {
                let value = self.expr(expr, None);
                if self.shallow(&value.ty) == Type::Text { value } else { self.text_of(value) }
            }
        });
        ExprKind::Concat(parts.collect())
    }

    fn text_of(&mut self, value: Expr) -> Expr {
        let function = self.functions["metin"].iter().copied().find(|id| self.program.functions[*id].span.in_prelude()).unwrap();
        let span = value.span;
        Expr { kind: ExprKind::Call { function, types: vec![value.ty.clone()], args: vec![value] }, ty: Type::Text, span }
    }

    fn name(&mut self, name: &Rc<str>, span: Span, expected: Option<&Type>) -> Expr {
        if let Some(local) = self.lookup(name) {
            return Expr { kind: ExprKind::Local(local), ty: self.locals[local].ty.clone(), span };
        }
        let Some(candidates) = self.functions.get(name).cloned() else {
            self.unknown_name(name, span);
            return span_error(Type::Error, span);
        };
        let first = match expected {
            Some(Type::Function(params, _)) => params.first().map(|param| self.shallow(param)),
            _ => None,
        };
        let Some(function) = self.choose(&candidates, first.as_ref()) else {
            self.error_hint(
                span,
                format!("Birden çok `{name}` var, hangisi olduğu belli değil."),
                format!("Adsız işlev yaz: x -> {name}(x)"),
            );
            return span_error(Type::Error, span);
        };
        let types: Vec<Type> = self.program.functions[function].generics.clone().iter().map(|_| self.fresh()).collect();
        let signature = &self.program.functions[function];
        let params = signature.params.iter().map(|param| param.substitute(&types)).collect();
        let ty = Type::Function(params, signature.result.substitute(&types).into());
        Expr { kind: ExprKind::Function { function, types }, ty, span }
    }

    fn unknown_name(&mut self, name: &Rc<str>, span: Span) {
        let error = Diagnostic::new(span, format!("`{name}` tanımlı değil."));
        if self.top_names.contains(name) {
            self.errors.push(error.hint("Dosyanın üstündeki değişkenler işlevlerin içinden görünmez, parametre olarak ver."));
            return;
        }
        let locals = self.scopes.iter().flat_map(|scope| scope.keys());
        let known: Vec<Rc<str>> = locals.chain(self.functions.keys()).filter(|name| !name.starts_with('_')).cloned().collect();
        self.errors.push(suggest(error, closest(name, known.iter().map(|name| &**name))));
    }

    /// Aynı adlı işlevlerden ilk parametresi uyanı seçer.
    fn choose(&self, candidates: &[FunctionId], first: Option<&Type>) -> Option<FunctionId> {
        if let [only] = candidates {
            return Some(*only);
        }
        let head = |id: &FunctionId| self.program.functions[*id].params.first().and_then(head_of);
        let Some(first) = first else {
            return candidates.iter().find(|id| self.program.functions[**id].params.is_empty()).copied();
        };
        let wanted = head_of(first)?;
        candidates
            .iter()
            .find(|id| head(id) == Some(wanted))
            .or_else(|| candidates.iter().find(|id| head(id).is_none() && !self.program.functions[**id].params.is_empty()))
            .copied()
    }

    fn call(&mut self, callee: &ast::Expr, args: &[ast::Expr], span: Span) -> Expr {
        if let ast::ExprKind::Name(name) = &callee.kind
            && self.lookup(name).is_none()
        {
            return self.call_named(&Name { text: name.clone(), span: callee.span }, None, args, span);
        }
        let callee = self.expr(callee, None);
        self.call_value(callee, args, span)
    }

    fn call_value(&mut self, callee: Expr, args: &[ast::Expr], span: Span) -> Expr {
        let (params, result) = match self.shallow(&callee.ty) {
            Type::Function(params, result) => (params, (*result).clone()),
            Type::Error => {
                for arg in args {
                    self.expr(arg, None);
                }
                return span_error(Type::Error, span);
            }
            Type::Var(_) => {
                let params: Rc<[Type]> = args.iter().map(|_| self.fresh()).collect();
                let result = self.fresh();
                self.unify(&callee.ty, &Type::Function(params.clone(), result.clone().into()));
                (params, result)
            }
            other => {
                let message = format!("`{}` çağrılamaz, işlev değil.", self.show(&other));
                self.error(callee.span, message);
                return span_error(Type::Error, span);
            }
        };
        self.count(span, "İşlev", params.len(), args.len());
        let args = args.iter().zip(params.iter()).map(|(arg, param)| self.argument(arg, param)).collect();
        Expr { kind: ExprKind::CallValue { callee: Box::new(callee), args }, ty: result, span }
    }

    fn argument(&mut self, arg: &ast::Expr, param: &Type) -> Expr {
        let value = self.expr(arg, Some(param));
        self.expect(arg.span, &value.ty, param);
        value
    }

    fn count(&mut self, span: Span, what: &str, wanted: usize, given: usize) {
        if wanted != given {
            self.error(span, format!("{what} {wanted} değer ister, {given} verilmiş."));
        }
    }

    /// `first`, noktanın solundaki değerdir: `x.f(y)` ile `f(x, y)` aynıdır.
    fn call_named(&mut self, name: &Name, first: Option<Expr>, args: &[ast::Expr], span: Span) -> Expr {
        let Some(candidates) = self.functions.get(&name.text).cloned() else {
            match &first {
                Some(object) if self.shallow(&object.ty) != Type::Error => self.no_field(&object.ty, name, object.span),
                Some(_) => {}
                None => self.unknown_name(&name.text, name.span),
            }
            for arg in args {
                self.expr(arg, None);
            }
            return span_error(Type::Error, span);
        };
        let mut checked: Vec<Expr> = first.into_iter().collect();
        let mut rest = args.iter();
        if checked.is_empty() && candidates.len() > 1 {
            checked.extend(rest.next().map(|arg| self.expr(arg, None)));
        }
        let first_type = checked.first().map(|value| self.shallow(&value.ty));
        if first_type == Some(Type::Error) {
            for arg in rest {
                self.expr(arg, None);
            }
            return span_error(Type::Error, span);
        }
        let Some(function) = self.choose(&candidates, first_type.as_ref()) else {
            let message = match &first_type {
                Some(Type::Var(_)) => format!("`{}` için ilk değerin türü belli değil.", name.text),
                Some(ty) => format!("`{}`, `{}` türüyle çalışmaz.", name.text, self.show(ty)),
                None => format!("`{}` en az bir değer ister.", name.text),
            };
            let mut heads: Vec<String> = Vec::new();
            for id in &candidates {
                let generics = std::mem::replace(&mut self.generics, self.program.functions[*id].generics.clone());
                heads.extend(self.program.functions[*id].params.first().map(|param| format!("`{}`", self.show(param))));
                self.generics = generics;
            }
            self.error_hint(name.span, message, format!("Çalıştığı türler: {}", heads.join(", ")));
            return span_error(Type::Error, span);
        };
        let types: Vec<Type> = self.program.functions[function].generics.clone().iter().map(|_| self.fresh()).collect();
        let signature = &self.program.functions[function];
        let params: Vec<Type> = signature.params.iter().map(|param| param.substitute(&types)).collect();
        let result = signature.result.substitute(&types);
        if let Some(value) = checked.first() {
            let (span, ty) = (value.span, value.ty.clone());
            if let Some(param) = params.first() {
                self.expect(span, &ty, param);
            }
        }
        self.count(span, &format!("`{}`", name.text), params.len(), checked.len() + rest.len());
        let done = checked.len();
        for (arg, param) in rest.zip(params.iter().skip(done)) {
            let value = self.argument(arg, param);
            checked.push(value);
        }
        Expr { kind: ExprKind::Call { function, types, args: checked }, ty: result, span }
    }

    fn field_of(&self, ty: &Type, name: &str) -> Option<(usize, Type)> {
        let Type::Struct(id, args) = self.shallow(ty) else { return None };
        let index = self.program.structs[id].fields.iter().position(|(field, _)| &**field == name)?;
        Some((index, self.program.structs[id].fields[index].1.substitute(&args)))
    }

    fn no_field(&mut self, ty: &Type, name: &Name, object: Span) {
        let ty = self.shallow(ty);
        let error = match &ty {
            Type::Error => return,
            Type::Var(_) => Diagnostic::new(object, "Bu değerin türü burada belli değil.").hint("Parametrenin türünü yaz: (x: tam) -> ..."),
            Type::Struct(id, _) => {
                let error = Diagnostic::new(name.span, format!("`{}` içinde `{}` yok.", self.show(&ty), name.text));
                let fields = self.program.structs[*id].fields.iter().map(|(field, _)| &**field);
                suggest(error, closest(&name.text, fields.chain(self.functions.keys().map(|name| &**name))))
            }
            _ if self.functions.contains_key(&name.text) => Diagnostic::new(name.span, format!("`{}` bir işlev.", name.text))
                .hint(format!("Çağırmak için parantez koy: .{}()", name.text)),
            _ => {
                let error = Diagnostic::new(name.span, format!("`{}` türünde `{}` yok.", self.show(&ty), name.text));
                suggest(error, closest(&name.text, self.functions.keys().map(|name| &**name)))
            }
        };
        self.errors.push(error);
    }

    fn construct(&mut self, name: &Name, args: &[(Option<Name>, ast::Expr)], parens: bool, span: Span, expected: Option<&Type>) -> Expr {
        if let Some((id, variant)) = self.variants.get(&name.text).copied() {
            let types: Rc<[Type]> = match expected {
                Some(Type::Enum(wanted, args)) if *wanted == id => args.clone(),
                _ => (0..self.program.enums[id].generics.len()).map(|_| self.fresh()).collect(),
            };
            let fields: Vec<Type> = self.program.enums[id].variants[variant].1.iter().map(|field| field.substitute(&types)).collect();
            if fields.len() != args.len() || (parens && fields.is_empty()) {
                let message = match fields.len() {
                    0 => format!("`{}` değer almaz, parantezsiz yazılır.", name.text),
                    wanted => format!("`{}` {wanted} değer ister, {} verilmiş.", name.text, args.len()),
                };
                self.error(span, message);
            }
            if let Some(label) = args.iter().find_map(|(label, _)| label.as_ref()) {
                self.error(label.span, "Çeşit durumlarının değerleri adsız yazılır.");
            }
            let args = args.iter().zip(&fields).map(|((_, value), field)| self.argument(value, field)).collect();
            return Expr { kind: ExprKind::Variant { variant, args }, ty: Type::Enum(id, types), span };
        }
        let Some(TypeId::Struct(id)) = self.types.get(&name.text).copied() else {
            let error = Diagnostic::new(name.span, format!("`{}` diye bir yapı ya da durum yok.", name.text));
            let error = match self.types.get(&name.text) {
                Some(TypeId::Enum(id)) => {
                    let variants: Vec<String> = self.program.enums[*id].variants.iter().map(|(name, _)| format!("`{name}`")).collect();
                    error.hint(format!("`{}` bir çeşit, durumlarından birini yaz: {}", name.text, variants.join(", ")))
                }
                _ => {
                    let structs = self.program.structs.iter().map(|item| &*item.name);
                    suggest(error, closest(&name.text, structs.chain(self.variants.keys().map(|name| &**name))))
                }
            };
            self.errors.push(error);
            for (_, value) in args {
                self.expr(value, None);
            }
            return span_error(Type::Error, span);
        };
        let types: Rc<[Type]> = match expected {
            Some(Type::Struct(wanted, args)) if *wanted == id => args.clone(),
            _ => (0..self.program.structs[id].generics.len()).map(|_| self.fresh()).collect(),
        };
        let fields: Vec<(Rc<str>, Type)> =
            self.program.structs[id].fields.iter().map(|(name, ty)| (name.clone(), ty.substitute(&types))).collect();
        let mut values: Vec<(usize, Expr)> = Vec::new();
        for (label, value) in args {
            let Some(label) = label else {
                let form: Vec<String> = fields.iter().map(|(name, _)| format!("{name}: ...")).collect();
                self.error_hint(value.span, "Yapının alanları adıyla yazılır.", format!("{}({})", name.text, form.join(", ")));
                return span_error(Type::Struct(id, types), span);
            };
            let Some(index) = fields.iter().position(|(name, _)| *name == label.text) else {
                let error = Diagnostic::new(label.span, format!("`{}` içinde `{}` yok.", name.text, label.text));
                self.errors.push(suggest(error, closest(&label.text, fields.iter().map(|(name, _)| &**name))));
                self.expr(value, None);
                continue;
            };
            if values.iter().any(|(given, _)| *given == index) {
                self.error(label.span, format!("`{}` iki kez verilmiş.", label.text));
                continue;
            }
            let value = self.argument(value, &fields[index].1);
            values.push((index, value));
        }
        let missing: Vec<String> =
            (0..fields.len()).filter(|i| values.iter().all(|(given, _)| given != i)).map(|i| format!("`{}`", fields[i].0)).collect();
        if !missing.is_empty() && values.len() == args.len() {
            self.error(span, format!("`{}` için eksik alan: {}", name.text, missing.join(", ")));
        }
        Expr { kind: ExprKind::Struct(values), ty: Type::Struct(id, types), span }
    }

    fn binary(&mut self, op: BinaryOp, left: &ast::Expr, right: &ast::Expr, span: Span, expected: Option<&Type>) -> Expr {
        if matches!(op, BinaryOp::And | BinaryOp::Or) {
            let (left, right) = (self.condition(left), self.condition(right));
            return Expr { kind: ExprKind::Binary(op, Box::new(left), Box::new(right)), ty: Type::Bool, span };
        }
        let hint = if op.is_comparison() { None } else { expected };
        let mut a = self.expr(left, hint);
        let b = self.expr(right, Some(&a.ty.clone()));
        // `2 * x` içinde x kesirse 2 de kesirdir.
        if let (ExprKind::Int(value), Type::Float) = (&a.kind, self.shallow(&b.ty)) {
            a = Expr { kind: ExprKind::Float(*value as f64), ty: Type::Float, span: a.span };
        }
        let ty = if op.is_comparison() {
            if !self.unify(&a.ty, &b.ty) {
                let message = format!("`{}` ile `{}` karşılaştırılamaz.", self.show(&a.ty), self.show(&b.ty));
                self.error(span, message);
            } else if !matches!(op, BinaryOp::Equal | BinaryOp::NotEqual) {
                let ty = self.shallow(&a.ty);
                if !matches!(ty, Type::Int | Type::Float | Type::Text | Type::Error) {
                    let message = self.no_operator(op, &ty);
                    self.error(span, message);
                }
            }
            Type::Bool
        } else {
            self.arithmetic(op, &a.ty, &b.ty, span)
        };
        if ty == Type::Text {
            return Expr { kind: ExprKind::Concat(vec![a, b]), ty, span };
        }
        Expr { kind: ExprKind::Binary(op, Box::new(a), Box::new(b)), ty, span }
    }

    fn no_operator(&self, op: BinaryOp, ty: &Type) -> String {
        match ty {
            Type::Var(_) => "Bu değerin türü burada belli değil, parametrenin türünü yaz: (x: tam) -> ...".into(),
            _ => format!("`{}` türünde `{}` kullanılamaz.", self.show(ty), op.symbol()),
        }
    }

    fn arithmetic(&mut self, op: BinaryOp, a: &Type, b: &Type, span: Span) -> Type {
        let (left, right) = (self.shallow(a), self.shallow(b));
        if !self.unify(a, b) {
            let error =
                Diagnostic::new(span, format!("`{}` ile `{}` arasında `{}` kullanılamaz.", self.show(a), self.show(b), op.symbol()));
            self.errors.push(match (left, right) {
                (Type::Int, Type::Float) | (Type::Float, Type::Int) => error.hint("Tam sayıyı `kesir(...)` ile çevir."),
                (Type::Text, _) | (_, Type::Text) if op == BinaryOp::Add => error.hint("Metnin içine değer koymak için \"{...}\" yaz."),
                (Type::Enum(id, _), _) | (_, Type::Enum(id, _)) if &*self.program.enums[id].name == "Seçenek" => error.hint(MAYBE_MISSING),
                _ => error,
            });
            return Type::Error;
        }
        let ty = self.shallow(a);
        match ty {
            Type::Float if op == BinaryOp::Rem => {
                self.error_hint(span, "Kesirli sayılarda `%` yok.", "Kalan: x - taban(x / y) * y");
                ty
            }
            Type::Int | Type::Float | Type::Error => ty,
            Type::Text if op == BinaryOp::Add => ty,
            _ => {
                let message = self.no_operator(op, &ty);
                self.error(span, message);
                Type::Error
            }
        }
    }

    fn if_expr(&mut self, span: Span, condition: &ast::Expr, then: &ast::Block, otherwise: Option<&ast::Block>, mode: Mode) -> Expr {
        let condition = Box::new(self.condition(condition));
        let mode = if otherwise.is_none() { Mode::Statement } else { mode };
        let then_block = self.block(then, mode);
        let other_block = otherwise.map(|block| self.block(block, mode));
        let ty = match &other_block {
            None => Type::Unit,
            Some(other) => {
                let span = otherwise.and_then(|block| block.stmts.last()).map_or(span, |stmt| stmt.span);
                self.join(&then_block.ty, &other.ty, span)
            }
        };
        Expr { kind: ExprKind::If { condition, then: then_block, otherwise: other_block }, ty, span }
    }

    /// İki kolun ortak türü. Çıkıp giden kol karışmaz.
    fn join(&mut self, a: &Type, b: &Type, span: Span) -> Type {
        match (self.shallow(a), self.shallow(b)) {
            (Type::Never, other) | (other, Type::Never) => other,
            _ => {
                self.expect(span, b, a);
                a.clone()
            }
        }
    }

    fn match_expr(&mut self, span: Span, value: &ast::Expr, arms: &[ast::Arm], mode: Mode) -> Expr {
        let value = Box::new(self.expr(value, None));
        let mut ty = Type::Never;
        let mut checked = Vec::new();
        for arm in arms {
            self.scopes.push(HashMap::new());
            let pattern = self.pattern(&arm.pattern, &value.ty);
            let body = self.block(&arm.body, mode);
            self.scopes.pop();
            ty = self.join(&ty, &body.ty, arm.body.stmts.last().map_or(arm.body.span, |stmt| stmt.span));
            checked.push(Arm { pattern, span: arm.pattern.span, body });
        }
        if arms.is_empty() {
            self.error(span, "`seç` en az bir kol ister.");
        }
        Expr { kind: ExprKind::Match { value, arms: checked }, ty, span }
    }

    fn pattern(&mut self, pattern: &ast::Pattern, ty: &Type) -> Pattern {
        let (found, checked) = match &pattern.kind {
            ast::PatternKind::Any => return Pattern::Any,
            ast::PatternKind::Bind(name) => {
                if self.scopes.last().unwrap().contains_key(name) {
                    self.error(pattern.span, format!("`{name}` bu kalıpta iki kez geçiyor."));
                }
                return Pattern::Bind(self.declare(&Name { text: name.clone(), span: pattern.span }, ty.clone(), false));
            }
            ast::PatternKind::Int(value) => (Type::Int, Pattern::Int(*value)),
            ast::PatternKind::Bool(value) => (Type::Bool, Pattern::Bool(*value)),
            ast::PatternKind::Text(value) => (Type::Text, Pattern::Text(value.as_str().into())),
            ast::PatternKind::Variant(name, inner) => {
                let Some((id, index)) = self.variants.get(name).copied() else {
                    let error = Diagnostic::new(pattern.span, format!("`{name}` diye bir durum yok."));
                    self.errors.push(suggest(error, closest(name, self.variants.keys().map(|name| &**name))));
                    for inner in inner {
                        self.pattern(inner, &Type::Error);
                    }
                    return Pattern::Any;
                };
                let types: Rc<[Type]> = (0..self.program.enums[id].generics.len()).map(|_| self.fresh()).collect();
                let fields: Vec<Type> = self.program.enums[id].variants[index].1.iter().map(|field| field.substitute(&types)).collect();
                self.expect(pattern.span, &Type::Enum(id, types), ty);
                if fields.len() != inner.len() {
                    self.error(pattern.span, format!("`{name}` {} değer taşır, kalıpta {} var.", fields.len(), inner.len()));
                }
                let mut inner: Vec<Pattern> = inner.iter().zip(&fields).map(|(inner, field)| self.pattern(inner, field)).collect();
                inner.resize(fields.len(), Pattern::Any);
                return Pattern::Variant(index, inner);
            }
        };
        self.expect(pattern.span, &found, ty);
        checked
    }

    fn lambda(&mut self, params: &[(Name, Option<TypeExpr>)], body: &ast::Block, expected: Option<&Type>, span: Span) -> (ExprKind, Type) {
        let (wanted, result) = match expected {
            Some(Type::Function(wanted, result)) => (wanted.to_vec(), (**result).clone()),
            _ => (Vec::new(), self.fresh()),
        };
        self.frames.push(Frame { result: result.clone(), captures: Vec::new(), loops: Vec::new() });
        self.scopes.push(HashMap::new());
        let mut types = Vec::new();
        let mut ids = Vec::new();
        for (i, (name, ty)) in params.iter().enumerate() {
            let ty = match (ty, wanted.get(i)) {
                (Some(ty), _) => self.value_type(ty),
                (None, Some(wanted)) => wanted.clone(),
                (None, None) => self.fresh(),
            };
            if &*name.text != "_" && self.scopes.last().unwrap().contains_key(&name.text) {
                self.error(name.span, format!("`{}` parametresi iki kez yazılmış.", name.text));
            }
            types.push(ty.clone());
            ids.push(self.declare(name, ty, false));
        }
        let body = self.body(body, &result, span);
        self.scopes.pop();
        let captures = self.frames.pop().unwrap().captures;
        let ty = Type::Function(types.into(), result.clone().into());
        (ExprKind::Lambda(Box::new(Lambda { params: ids, captures, result, body })), ty)
    }

    // Son geçiş: bulunan türleri yerine yazar, belirsiz kalanı bildirir

    fn finish(&mut self, mut block: Block) -> Body {
        self.broken = self.errors.len() > self.errors_before;
        self.finish_block(&mut block);
        let mut locals = std::mem::take(&mut self.locals);
        for local in &mut locals {
            local.ty = self.known(&local.ty, local.span);
        }
        Body::Code { locals, block }
    }

    fn known(&mut self, ty: &Type, span: Span) -> Type {
        let resolved = self.resolve(ty);
        if let Some(problem) = unfinished(&resolved) {
            match problem {
                Unfinished::Var(index) => {
                    let error = Diagnostic::new(span, "Türü belirlenemedi.");
                    let hint = match resolved {
                        Type::List(_) => "Boş listenin türünü yaz: değişken liste: [tam] = []",
                        _ => "Türünü yaz: sabit ad: tür = ...",
                    };
                    if !self.broken {
                        self.errors.push(error.hint(hint));
                    }
                    self.vars[index as usize] = Some(Type::Error);
                }
                Unfinished::Unit => self.error(span, "Bu ifadenin değeri yok, burada kullanılamaz."),
            }
            return Type::Error;
        }
        resolved
    }

    fn finish_block(&mut self, block: &mut Block) {
        for stmt in &mut block.stmts {
            match stmt {
                Stmt::Let(_, value) | Stmt::Expr(value) | Stmt::Return(Some(value)) | Stmt::Assign { value, .. } => self.finish_expr(value),
                Stmt::SetField { object, value, .. } => {
                    self.finish_expr(object);
                    self.finish_expr(value);
                }
                Stmt::SetIndex { list, index, value, .. } => {
                    self.finish_expr(list);
                    self.finish_expr(index);
                    self.finish_expr(value);
                }
                Stmt::While { condition, body } => {
                    self.finish_expr(condition);
                    self.finish_block(body);
                }
                Stmt::ForRange { from, to, body, .. } => {
                    self.finish_expr(from);
                    self.finish_expr(to);
                    self.finish_block(body);
                }
                Stmt::ForEach { over, body, .. } => {
                    self.finish_expr(over);
                    self.finish_block(body);
                }
                Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
            }
        }
        if let Some(value) = &mut block.value {
            self.finish_expr(value);
        }
        block.ty = self.resolve(&block.ty);
    }

    fn finish_expr(&mut self, expr: &mut Expr) {
        match &mut expr.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Text(_) | ExprKind::Local(_) | ExprKind::Error => {}
            ExprKind::Concat(items) | ExprKind::List(items) | ExprKind::Variant { args: items, .. } => {
                items.iter_mut().for_each(|item| self.finish_expr(item));
            }
            ExprKind::Struct(fields) => fields.iter_mut().for_each(|(_, value)| self.finish_expr(value)),
            ExprKind::Not(value) | ExprKind::Negate(value) | ExprKind::Field { object: value, .. } => self.finish_expr(value),
            ExprKind::Binary(_, a, b) | ExprKind::Index { object: a, index: b } => {
                self.finish_expr(a);
                self.finish_expr(b);
            }
            ExprKind::Call { types, args, .. } => {
                args.iter_mut().for_each(|arg| self.finish_expr(arg));
                *types = types.iter().map(|ty| self.known(ty, expr.span)).collect();
            }
            ExprKind::CallValue { callee, args } => {
                self.finish_expr(callee);
                args.iter_mut().for_each(|arg| self.finish_expr(arg));
            }
            ExprKind::Function { types, .. } => *types = types.iter().map(|ty| self.known(ty, expr.span)).collect(),
            ExprKind::Lambda(lambda) => {
                self.finish_block(&mut lambda.body);
                lambda.result = self.resolve(&lambda.result);
            }
            ExprKind::If { condition, then, otherwise } => {
                self.finish_expr(condition);
                self.finish_block(then);
                otherwise.iter_mut().for_each(|block| self.finish_block(block));
            }
            ExprKind::Match { value, arms } => {
                self.finish_expr(value);
                arms.iter_mut().for_each(|arm| self.finish_block(&mut arm.body));
                self.coverage(&value.ty, value.span, arms);
            }
        }
        expr.ty = match self.shallow(&expr.ty) {
            ty @ (Type::Unit | Type::Never) => ty,
            ty => self.known(&ty, expr.span),
        };
    }

    fn coverage(&mut self, ty: &Type, span: Span, arms: &[Arm]) {
        if *ty == Type::Error {
            return;
        }
        let patterns: Vec<&Pattern> = arms.iter().map(|arm| &arm.pattern).collect();
        let mut errors = Vec::new();
        for (i, arm) in arms.iter().enumerate() {
            if !coverage::reachable(&self.program, ty, &patterns[..i], &arm.pattern) {
                errors.push(Diagnostic::new(arm.span, "Bu kola hiç gelinmez, öncekiler hepsini karşılıyor."));
            }
        }
        if let Some(example) = coverage::missing(&self.program, ty, &patterns).filter(|_| !arms.is_empty()) {
            let hint = if example == "_" {
                "Kalanlar için `_ -> ...` ekle.".into()
            } else {
                format!("`{example} -> ...` ya da `_ -> ...` ekle.")
            };
            errors.push(Diagnostic::new(span, format!("Karşılanmayan durum var: `{example}`")).hint(hint));
        }
        self.errors.append(&mut errors);
    }
}

enum Unfinished {
    Var(u32),
    Unit,
}

/// Türün içinde kalan belirsizlik ya da değer taşıyamayacak bir yer.
fn unfinished(ty: &Type) -> Option<Unfinished> {
    match ty {
        Type::Var(index) => Some(Unfinished::Var(*index)),
        Type::Unit | Type::Never => Some(Unfinished::Unit),
        Type::List(item) => unfinished(item),
        Type::Struct(_, args) | Type::Enum(_, args) => args.iter().find_map(unfinished),
        Type::Function(params, result) => params
            .iter()
            .find_map(unfinished)
            .or_else(|| if matches!(**result, Type::Unit | Type::Never) { None } else { unfinished(result) }),
        _ => None,
    }
}

/// Aynı adlı işlevleri ayıran şey ilk parametrenin en dıştaki türüdür.
#[derive(Clone, Copy, PartialEq)]
enum Head {
    Int,
    Float,
    Bool,
    Text,
    List,
    Function,
    Struct(StructId),
    Enum(EnumId),
}

fn head_of(ty: &Type) -> Option<Head> {
    Some(match ty {
        Type::Int => Head::Int,
        Type::Float => Head::Float,
        Type::Bool => Head::Bool,
        Type::Text => Head::Text,
        Type::List(_) => Head::List,
        Type::Function(..) => Head::Function,
        Type::Struct(id, _) => Head::Struct(*id),
        Type::Enum(id, _) => Head::Enum(*id),
        _ => return None,
    })
}

fn top_names(main: &ast::Block) -> Vec<Rc<str>> {
    let name = |stmt: &ast::Stmt| match &stmt.kind {
        ast::StmtKind::Let { name, .. } => Some(name.text.clone()),
        _ => None,
    };
    main.stmts.iter().filter_map(name).collect()
}

fn names(names: &[Name]) -> Vec<Rc<str>> {
    names.iter().map(|name| name.text.clone()).collect()
}

fn suggest(error: Diagnostic, name: Option<&str>) -> Diagnostic {
    match name {
        Some(name) => error.hint(format!("`{name}` mi demek istedin?")),
        None => error,
    }
}

fn type_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "int" | "Int" | "sayı" | "tamsayı" | "integer" => "tam",
        "float" | "double" | "ondalık" => "kesir",
        "bool" | "boolean" => "mantık",
        "string" | "String" | "str" | "yazı" => "metin",
        "void" | "boş" => "hiç",
        _ => return None,
    })
}
