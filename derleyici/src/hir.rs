//! Adları çözülmüş, her ifadesinin türü bilinen ağaç.

use std::collections::HashMap;
use std::rc::Rc;

pub use crate::ast::BinaryOp;
use crate::diagnostic::Span;

pub type FunctionId = usize;
pub type StructId = usize;
pub type EnumId = usize;
/// Bir işlevin (içindeki adsız işlevlerle birlikte) yerel değişkenleri tek listededir.
pub type LocalId = usize;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Int,
    Float,
    Bool,
    Text,
    /// Değer yok.
    Unit,
    /// Buraya hiç gelinmez: `dön`, `kır`, `dur(...)`.
    Never,
    /// Hatası bildirilmiş ifade. Her türle uyuşur ki aynı hata tekrar tekrar çıkmasın.
    Error,
    List(Rc<Type>),
    Struct(StructId, Rc<[Type]>),
    Enum(EnumId, Rc<[Type]>),
    Function(Rc<[Type]>, Rc<Type>),
    /// Sahibinin kaçıncı tür parametresi olduğu.
    Param(u32),
    /// Denetim sırasında henüz bilinmeyen tür.
    Var(u32),
}

impl Type {
    /// Tür parametrelerinin yerine verilenleri koyar.
    pub fn substitute(&self, args: &[Type]) -> Type {
        if args.is_empty() {
            return self.clone();
        }
        let all = |types: &[Type]| types.iter().map(|ty| ty.substitute(args)).collect();
        match self {
            Type::Param(index) => args[*index as usize].clone(),
            Type::List(item) => Type::List(item.substitute(args).into()),
            Type::Struct(id, types) => Type::Struct(*id, all(types)),
            Type::Enum(id, types) => Type::Enum(*id, all(types)),
            Type::Function(params, result) => Type::Function(all(params), result.substitute(args).into()),
            other => other.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub structs: Vec<Struct>,
    pub enums: Vec<Enum>,
    /// Derleyicinin kendisinin çağırdığı hazır işlevler, adları `_` ile başlar.
    pub helpers: HashMap<Rc<str>, FunctionId>,
    pub map: Option<StructId>,
}

#[derive(Debug)]
pub struct Struct {
    pub name: Rc<str>,
    pub generics: Vec<Rc<str>>,
    pub fields: Vec<(Rc<str>, Type)>,
}

#[derive(Debug)]
pub struct Enum {
    pub name: Rc<str>,
    pub generics: Vec<Rc<str>>,
    pub variants: Vec<(Rc<str>, Vec<Type>)>,
}

#[derive(Debug)]
pub struct Function {
    pub name: Rc<str>,
    pub span: Span,
    pub generics: Vec<Rc<str>>,
    pub params: Vec<Type>,
    pub result: Type,
    pub body: Body,
}

#[derive(Debug)]
pub enum Body {
    Builtin,
    /// İlk yerel değişkenler parametrelerdir.
    Code {
        locals: Vec<Local>,
        block: Block,
    },
}

#[derive(Clone, Debug)]
pub struct Local {
    pub name: Rc<str>,
    pub span: Span,
    pub ty: Type,
    pub mutable: bool,
    /// Adsız bir işlev bunu kullanıyor.
    pub captured: bool,
}

impl Local {
    /// Hem değişen hem yakalanan değişken, iki taraf da aynı yeri görsün diye kutuda durur.
    pub fn boxed(&self) -> bool {
        self.mutable && self.captured
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub value: Option<Box<Expr>>,
    pub ty: Type,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Let(LocalId, Expr),
    Assign { local: LocalId, op: Option<BinaryOp>, value: Expr, span: Span },
    SetField { object: Expr, field: usize, op: Option<BinaryOp>, value: Expr, span: Span },
    SetIndex { list: Expr, index: Expr, op: Option<BinaryOp>, value: Expr, span: Span },
    While { condition: Expr, body: Block },
    ForRange { local: LocalId, from: Expr, to: Expr, inclusive: bool, body: Block },
    ForEach { local: LocalId, over: Expr, body: Block },
    Return(Option<Expr>),
    Break,
    Continue,
    Expr(Expr),
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: Type,
    pub span: Span,
}

impl Expr {
    /// Hesaplanırken hiçbir değişkeni ya da listeyi değiştiremeyeceği belli olan ifade.
    pub fn is_still(&self) -> bool {
        match &self.kind {
            ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Text(_) | ExprKind::Local(_) => true,
            ExprKind::Not(value) | ExprKind::Negate(value) => value.is_still(),
            ExprKind::Field { object, .. } => object.is_still(),
            ExprKind::Binary(_, a, b) | ExprKind::Index { object: a, index: b } => a.is_still() && b.is_still(),
            _ => false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(Rc<str>),
    /// Metinleri uç uca ekler.
    Concat(Vec<Expr>),
    Local(LocalId),
    List(Vec<Expr>),
    Not(Box<Expr>),
    Negate(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Call {
        function: FunctionId,
        types: Vec<Type>,
        args: Vec<Expr>,
    },
    CallValue {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// Adı verilmiş işlevin değer olarak kullanılması.
    Function {
        function: FunctionId,
        types: Vec<Type>,
    },
    Lambda(Box<Lambda>),
    /// Alanlar yazıldıkları sırada hesaplanır.
    Struct(Vec<(usize, Expr)>),
    Variant {
        variant: usize,
        args: Vec<Expr>,
    },
    Field {
        object: Box<Expr>,
        field: usize,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    If {
        condition: Box<Expr>,
        then: Block,
        otherwise: Option<Block>,
    },
    Match {
        value: Box<Expr>,
        arms: Vec<Arm>,
    },
    Error,
}

#[derive(Clone, Debug)]
pub struct Lambda {
    pub params: Vec<LocalId>,
    pub captures: Vec<LocalId>,
    pub result: Type,
    pub body: Block,
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub pattern: Pattern,
    pub span: Span,
    pub body: Block,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pattern {
    Any,
    Bind(LocalId),
    Int(i64),
    Bool(bool),
    Text(Rc<str>),
    Variant(usize, Vec<Pattern>),
}
