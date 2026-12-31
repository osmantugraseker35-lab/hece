//! Çözümleyicinin ürettiği ağaç. Türler ve adlar henüz denetlenmemiştir.

use std::rc::Rc;

use crate::diagnostic::Span;

#[derive(Clone, Debug)]
pub struct Name {
    pub text: Rc<str>,
    pub span: Span,
}

#[derive(Debug, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub structs: Vec<Struct>,
    pub enums: Vec<Enum>,
    /// İşlevlerin dışında kalan deyimler, program çalışınca sırayla yürür.
    pub main: Block,
}

#[derive(Debug)]
pub struct Function {
    pub name: Name,
    pub generics: Vec<Name>,
    pub params: Vec<Field>,
    pub result: Option<TypeExpr>,
    /// Gövdesi olmayanı derleyici üretir, yalnızca hazır işlevlerde olur.
    pub body: Option<Block>,
}

#[derive(Debug)]
pub struct Field {
    pub name: Name,
    pub ty: TypeExpr,
}

#[derive(Debug)]
pub struct Struct {
    pub name: Name,
    pub generics: Vec<Name>,
    pub fields: Vec<Field>,
}

#[derive(Debug)]
pub struct Enum {
    pub name: Name,
    pub generics: Vec<Name>,
    pub variants: Vec<(Name, Vec<TypeExpr>)>,
}

#[derive(Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum TypeExprKind {
    Name(Rc<str>, Vec<TypeExpr>),
    List(Box<TypeExpr>),
    Function(Vec<TypeExpr>, Box<TypeExpr>),
}

#[derive(Debug, Default)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum StmtKind {
    Let { name: Name, mutable: bool, ty: Option<TypeExpr>, value: Expr },
    Assign { target: Expr, op: Option<BinaryOp>, value: Expr },
    While { condition: Expr, body: Block },
    For { name: Name, over: Iter, body: Block },
    Return(Option<Expr>),
    Break,
    Continue,
    Expr(Expr),
}

#[derive(Debug)]
pub enum Iter {
    Range { from: Expr, to: Expr, inclusive: bool },
    Each(Expr),
}

#[derive(Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(Vec<TextPart>),
    Name(Rc<str>),
    List(Vec<Expr>),
    Not(Box<Expr>),
    Negate(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
    /// `Nokta(x: 1.0, y: 2.0)`, `Var(3)` ya da `Yok`.
    Construct {
        name: Name,
        args: Vec<(Option<Name>, Expr)>,
        parens: bool,
    },
    Method {
        object: Box<Expr>,
        name: Name,
        args: Vec<Expr>,
    },
    Field {
        object: Box<Expr>,
        name: Name,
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
    Lambda {
        params: Vec<(Name, Option<TypeExpr>)>,
        body: Block,
    },
    /// Çözümlenemeyen yer. Hatası bildirilmiştir.
    Error,
}

#[derive(Debug)]
pub enum TextPart {
    Text(String),
    Code(Expr),
}

#[derive(Debug)]
pub struct Arm {
    pub pattern: Pattern,
    pub body: Block,
}

#[derive(Debug)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug)]
pub enum PatternKind {
    Any,
    Bind(Rc<str>),
    Int(i64),
    Bool(bool),
    Text(String),
    Variant(Rc<str>, Vec<Pattern>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    And,
    Or,
}

impl BinaryOp {
    pub fn symbol(self) -> &'static str {
        use BinaryOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Rem => "%",
            Equal => "==",
            NotEqual => "!=",
            Less => "<",
            LessEqual => "<=",
            Greater => ">",
            GreaterEqual => ">=",
            And => "ve",
            Or => "veya",
        }
    }

    pub fn is_comparison(self) -> bool {
        use BinaryOp::*;
        matches!(self, Equal | NotEqual | Less | LessEqual | Greater | GreaterEqual)
    }
}
