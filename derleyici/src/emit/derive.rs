//! Yapı ve çeşitler için kendiliğinden gelen eşitlik, özet ve metin.
//!
//! Gövdeler hece ağacı olarak kurulur, sonrası sıradan bir işlev gibi üretilir.

use super::{Compiled, Emitter, function};
use crate::diagnostic::{PRELUDE_START, Span};
use crate::hir::*;

const NOWHERE: Span = Span { start: PRELUDE_START, end: PRELUDE_START };

fn expr(kind: ExprKind, ty: Type) -> Expr {
    Expr { kind, ty, span: NOWHERE }
}

fn literal(value: impl AsRef<str>) -> Expr {
    expr(ExprKind::Text(value.as_ref().into()), Type::Text)
}

fn boolean(value: bool) -> Expr {
    expr(ExprKind::Bool(value), Type::Bool)
}

fn block(value: Expr) -> Block {
    Block { stmts: Vec::new(), ty: value.ty.clone(), value: Some(Box::new(value)) }
}

#[derive(Default)]
struct Builder {
    locals: Vec<Local>,
}

impl Builder {
    fn local(&mut self, ty: &Type) -> LocalId {
        self.locals.push(Local { name: "değer".into(), span: NOWHERE, ty: ty.clone(), mutable: false, captured: false });
        self.locals.len() - 1
    }

    fn get(&self, local: LocalId) -> Expr {
        expr(ExprKind::Local(local), self.locals[local].ty.clone())
    }

    fn finish(self, emitter: &mut Emitter, params: usize, value: Expr) -> Compiled {
        let result = value.ty.clone();
        function::named(emitter, params, &result, &self.locals, &block(value), [].into())
    }
}

fn helper(program: &Program, name: &str, types: Vec<Type>, args: Vec<Expr>, result: Type) -> Expr {
    expr(ExprKind::Call { function: program.helpers[name], types, args }, result)
}

fn fields_of(program: &Program, ty: &Type) -> Vec<(String, Type)> {
    let Type::Struct(id, args) = ty else { return Vec::new() };
    program.structs[*id].fields.iter().map(|(name, ty)| (name.to_string(), ty.substitute(args))).collect()
}

fn variants_of(program: &Program, ty: &Type) -> Vec<(String, Vec<Type>)> {
    let Type::Enum(id, args) = ty else { return Vec::new() };
    program.enums[*id]
        .variants
        .iter()
        .map(|(name, fields)| (name.to_string(), fields.iter().map(|ty| ty.substitute(args)).collect()))
        .collect()
}

fn all(conditions: Vec<Expr>) -> Expr {
    let join = |a, b| expr(ExprKind::Binary(BinaryOp::And, Box::new(a), Box::new(b)), Type::Bool);
    conditions.into_iter().reduce(join).unwrap_or_else(|| boolean(true))
}

fn same(a: Expr, b: Expr) -> Expr {
    expr(ExprKind::Binary(BinaryOp::Equal, Box::new(a), Box::new(b)), Type::Bool)
}

fn field(object: Expr, index: usize, ty: &Type) -> Expr {
    expr(ExprKind::Field { object: Box::new(object), field: index }, ty.clone())
}

/// Her durum için bir kol; `body` durumun sırasını ve alanlarını taşıyan değişkenleri alır.
fn match_all(
    builder: &mut Builder,
    program: &Program,
    value: Expr,
    result: Type,
    mut body: impl FnMut(&mut Builder, usize, &str, &[LocalId]) -> Expr,
) -> Expr {
    let variants = variants_of(program, &value.ty).into_iter().enumerate();
    let arms = variants.map(|(i, (name, fields))| {
        let locals: Vec<LocalId> = fields.iter().map(|ty| builder.local(ty)).collect();
        let body = block(body(builder, i, &name, &locals));
        Arm { pattern: Pattern::Variant(i, locals.into_iter().map(Pattern::Bind).collect()), span: NOWHERE, body }
    });
    let arms = arms.collect();
    expr(ExprKind::Match { value: Box::new(value), arms }, result)
}

pub fn equal(emitter: &mut Emitter, ty: &Type) -> Compiled {
    let program = emitter.program;
    let mut builder = Builder::default();
    let (a, b) = (builder.local(ty), builder.local(ty));
    let value = if let Type::Struct(..) = ty {
        let fields = fields_of(program, ty).into_iter().enumerate();
        all(fields.map(|(i, (_, ty))| same(field(builder.get(a), i, &ty), field(builder.get(b), i, &ty))).collect())
    } else {
        let count = variants_of(program, ty).len();
        let left = builder.get(a);
        match_all(&mut builder, program, left, Type::Bool, |builder, variant, _, mine| {
            let theirs: Vec<LocalId> = mine.iter().map(|local| builder.local(&builder.locals[*local].ty.clone())).collect();
            let equal = all(mine.iter().zip(&theirs).map(|(x, y)| same(builder.get(*x), builder.get(*y))).collect());
            let pattern = Pattern::Variant(variant, theirs.into_iter().map(Pattern::Bind).collect());
            let mut arms = vec![Arm { pattern, span: NOWHERE, body: block(equal) }];
            if count > 1 {
                arms.push(Arm { pattern: Pattern::Any, span: NOWHERE, body: block(boolean(false)) });
            }
            expr(ExprKind::Match { value: Box::new(builder.get(b)), arms }, Type::Bool)
        })
    };
    builder.finish(emitter, 2, value)
}

fn hash_all(program: &Program, start: i64, values: Vec<Expr>) -> Expr {
    let hash = program.functions.iter().position(|function| &*function.name == "özet" && function.span.in_prelude()).unwrap();
    values.into_iter().fold(expr(ExprKind::Int(start), Type::Int), |so_far, value| {
        let one = expr(ExprKind::Call { function: hash, types: vec![value.ty.clone()], args: vec![value] }, Type::Int);
        helper(program, "_karıştır", Vec::new(), vec![so_far, one], Type::Int)
    })
}

pub fn hash(emitter: &mut Emitter, ty: &Type) -> Compiled {
    let program = emitter.program;
    let mut builder = Builder::default();
    let this = builder.local(ty);
    let value = match ty {
        Type::Struct(..) => {
            let fields = fields_of(program, ty).into_iter().enumerate();
            hash_all(program, 1, fields.map(|(i, (_, ty))| field(builder.get(this), i, &ty)).collect())
        }
        Type::Enum(..) => {
            let value = builder.get(this);
            match_all(&mut builder, program, value, Type::Int, |builder, variant, _, locals| {
                hash_all(program, variant as i64 + 1, locals.iter().map(|local| builder.get(*local)).collect())
            })
        }
        // İşlevlerin içine bakılamaz.
        _ => expr(ExprKind::Int(0), Type::Int),
    };
    builder.finish(emitter, 1, value)
}

fn inner_text(program: &Program, value: Expr) -> Expr {
    helper(program, "_iç_metin", vec![value.ty.clone()], vec![value], Type::Text)
}

pub fn text(emitter: &mut Emitter, ty: &Type) -> Compiled {
    let program = emitter.program;
    let mut builder = Builder::default();
    let this = builder.local(ty);
    let value = match ty {
        Type::Struct(id, _) => {
            let mut parts = vec![literal(format!("{}(", program.structs[*id].name))];
            for (i, (name, ty)) in fields_of(program, ty).into_iter().enumerate() {
                parts.push(literal(format!("{}{name}: ", if i > 0 { ", " } else { "" })));
                parts.push(inner_text(program, field(builder.get(this), i, &ty)));
            }
            parts.push(literal(")"));
            expr(ExprKind::Concat(parts), Type::Text)
        }
        Type::Enum(..) => {
            let value = builder.get(this);
            match_all(&mut builder, program, value, Type::Text, |builder, _, name, locals| {
                if locals.is_empty() {
                    return literal(name);
                }
                let mut parts = vec![literal(format!("{name}("))];
                for (i, local) in locals.iter().enumerate() {
                    if i > 0 {
                        parts.push(literal(", "));
                    }
                    parts.push(inner_text(program, builder.get(*local)));
                }
                parts.push(literal(")"));
                expr(ExprKind::Concat(parts), Type::Text)
            })
        }
        Type::Bool => expr(
            ExprKind::If {
                condition: Box::new(builder.get(this)),
                then: block(literal("doğru")),
                otherwise: Some(block(literal("yanlış"))),
            },
            Type::Text,
        ),
        _ => literal("<işlev>"),
    };
    builder.finish(emitter, 1, value)
}
