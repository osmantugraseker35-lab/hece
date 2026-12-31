//! İşlev gövdelerinin üretimi.

use std::rc::Rc;

use wasm_encoder::{BlockType, HeapType, Instruction as I, ValType};

use super::types::reference;
use super::{Compiled, Emitter, Fault, Key, LambdaWork, POSITION, Runtime, Slot, Slots, Work, import, is_unit};
use crate::diagnostic::Span;
use crate::hir::*;

pub struct Func<'e, 'p> {
    pub emitter: &'e mut Emitter<'p>,
    /// Bu üretimde tür parametrelerinin yerine geçenler.
    args: Rc<[Type]>,
    source: Rc<[Local]>,
    slots: Slots,
    params: u32,
    locals: Vec<ValType>,
    names: Vec<(u32, String)>,
    /// Yeniden kullanılabilecek geçici yerler.
    free: Vec<(ValType, u32)>,
    pub code: Vec<I<'static>>,
    depth: u32,
    loops: Vec<Loop>,
}

struct Loop {
    leave: u32,
    next: u32,
}

/// Adı olan işlev. `args` boş değilse tür parametreli işlevin o türler için üretilmişi.
pub fn named(emitter: &mut Emitter, params: usize, result: &Type, locals: &[Local], block: &Block, args: Rc<[Type]>) -> Compiled {
    let types: Vec<Type> = locals[..params].iter().map(|local| local.ty.substitute(&args)).collect();
    let params: Vec<ValType> = types.iter().map(|ty| emitter.value(ty).unwrap()).collect();
    let result = result.substitute(&args);
    let mut func = Func::new(emitter, params.len() as u32, args, locals.into());
    for local in 0..params.len() {
        func.slots.insert(local, Slot { index: local as u32, cell: None });
        func.names.push((local as u32, func.source[local].name.to_string()));
    }
    func.body(block, &result);
    let result = func.emitter.value(&result);
    let ty = func.emitter.types.signature(params, result);
    func.finish(ty)
}

pub fn lambda(emitter: &mut Emitter, work: LambdaWork) -> Compiled {
    let LambdaWork { lambda, args, locals, env, ty } = work;
    let code = emitter.types.code(emitter.program, &ty);
    let mut func = Func::new(emitter, lambda.params.len() as u32 + 1, args, locals);
    func.names.push((0, "kendisi".into()));
    for (i, local) in lambda.params.iter().enumerate() {
        func.slots.insert(*local, Slot { index: i as u32 + 1, cell: None });
        func.names.push((i as u32 + 1, func.source[*local].name.to_string()));
    }
    if !lambda.captures.is_empty() {
        let this = func.scratch(reference(env));
        func.push(I::LocalGet(0));
        func.push(I::RefCastNonNull(HeapType::Concrete(env)));
        func.push(I::LocalSet(this));
        for (i, local) in lambda.captures.iter().enumerate() {
            let slot = func.define(*local);
            func.push(I::LocalGet(this));
            func.push(I::StructGet { struct_type_index: env, field_index: i as u32 + 1 });
            func.push(I::LocalSet(slot.index));
        }
    }
    let result = func.ty(&lambda.result);
    func.body(&lambda.body, &result);
    func.finish(code)
}

impl<'e, 'p> Func<'e, 'p> {
    pub fn new(emitter: &'e mut Emitter<'p>, params: u32, args: Rc<[Type]>, source: Rc<[Local]>) -> Self {
        Func {
            emitter,
            args,
            source,
            slots: Slots::new(),
            params,
            locals: Vec::new(),
            names: Vec::new(),
            free: Vec::new(),
            code: Vec::new(),
            depth: 0,
            loops: Vec::new(),
        }
    }

    pub fn finish(self, ty: u32) -> Compiled {
        let mut body = wasm_encoder::Function::new(self.locals.iter().map(|ty| (1, *ty)));
        for instruction in &self.code {
            body.instruction(instruction);
        }
        body.instruction(&I::End);
        Compiled { ty, body, locals: self.names }
    }

    pub fn push(&mut self, instruction: I<'static>) {
        self.code.push(instruction);
    }

    fn ty(&self, ty: &Type) -> Type {
        ty.substitute(&self.args)
    }

    fn value_type(&mut self, ty: &Type) -> Option<ValType> {
        let ty = self.ty(ty);
        self.emitter.value(&ty)
    }

    fn block_type(&mut self, ty: &Type) -> BlockType {
        self.value_type(ty).map_or(BlockType::Empty, BlockType::Result)
    }

    pub fn new_local(&mut self, ty: ValType) -> u32 {
        self.locals.push(ty);
        self.params + self.locals.len() as u32 - 1
    }

    pub fn scratch(&mut self, ty: ValType) -> u32 {
        match self.free.iter().position(|(free, _)| *free == ty) {
            Some(i) => self.free.swap_remove(i).1,
            None => self.new_local(ty),
        }
    }

    pub fn release(&mut self, ty: ValType, index: u32) {
        self.free.push((ty, index));
    }

    pub fn open(&mut self, instruction: I<'static>) -> u32 {
        self.push(instruction);
        self.depth += 1;
        self.depth
    }

    pub fn close(&mut self) {
        self.push(I::End);
        self.depth -= 1;
    }

    pub fn label(&self, opened: u32) -> u32 {
        self.depth - opened
    }

    /// Kaynaktaki değişkene yer açar.
    fn define(&mut self, local: LocalId) -> Slot {
        let ty = self.ty(&self.source[local].ty);
        let (value, cell) = if self.source[local].boxed() {
            let cell = self.emitter.types.cell(self.emitter.program, &ty);
            (reference(cell), Some(cell))
        } else {
            (self.emitter.value(&ty).unwrap(), None)
        };
        let slot = Slot { index: self.new_local(value), cell };
        self.names.push((slot.index, self.source[local].name.to_string()));
        self.slots.insert(local, slot);
        slot
    }

    /// Yığının tepesindeki değeri yeni değişkene koyar.
    fn bind(&mut self, local: LocalId) {
        let slot = self.define(local);
        if let Some(cell) = slot.cell {
            self.push(I::StructNew(cell));
        }
        self.push(I::LocalSet(slot.index));
    }

    fn position(&mut self, span: Span) {
        self.push(if span.in_prelude() { I::GlobalGet(POSITION) } else { I::I32Const(span.start as i32) });
    }

    /// Koşul yığındadır. Tutuyorsa program hatayla durur; iki değer hatanın ayrıntısıdır.
    pub fn fail_if(&mut self, fault: Fault, position: impl FnOnce(&mut Self), details: [I<'static>; 2]) {
        self.open(I::If(BlockType::Empty));
        self.push(I::I32Const(fault as i32));
        position(self);
        details.into_iter().for_each(|detail| self.push(detail));
        self.push(I::Call(import("hata")));
        self.push(I::Unreachable);
        self.close();
    }

    fn fail_if_at(&mut self, fault: Fault, span: Span) {
        self.fail_if(fault, |func| func.position(span), [I::I64Const(0), I::I64Const(0)]);
    }

    // Deyimler

    fn body(&mut self, block: &Block, result: &Type) {
        self.block(block);
        if is_unit(result) && !is_unit(&self.ty(&block.ty)) {
            self.push(I::Drop);
        }
    }

    fn block(&mut self, block: &Block) {
        for stmt in &block.stmts {
            self.stmt(stmt);
        }
        if let Some(value) = &block.value {
            self.expr(value);
        }
        if block.ty == Type::Never {
            self.push(I::Unreachable);
        }
    }

    fn stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Let(local, value) => {
                self.expr(value);
                self.bind(*local);
            }
            Stmt::Assign { local, op, value, span } => {
                let slot = self.slots[local];
                let ty = self.ty(&self.source[*local].ty);
                if slot.cell.is_some() {
                    self.push(I::LocalGet(slot.index));
                }
                match op {
                    Some(op) => self.update(*op, &ty, value, *span, |this| this.read(slot)),
                    None => self.expr(value),
                }
                self.push(match slot.cell {
                    Some(cell) => I::StructSet { struct_type_index: cell, field_index: 0 },
                    None => I::LocalSet(slot.index),
                });
            }
            Stmt::SetField { object, field, op, value, span } => {
                let ty = self.ty(&object.ty);
                let index = self.emitter.types.structure(self.emitter.program, &ty);
                let place = (index, *field as u32);
                self.expr(object);
                if let Some(op) = op {
                    let this = self.scratch(reference(index));
                    self.push(I::LocalTee(this));
                    let ty = self.ty(&value.ty);
                    self.update(*op, &ty, value, *span, |func| {
                        func.push(I::LocalGet(this));
                        func.push(I::StructGet { struct_type_index: place.0, field_index: place.1 });
                    });
                    self.release(reference(index), this);
                } else {
                    self.expr(value);
                }
                self.push(I::StructSet { struct_type_index: place.0, field_index: place.1 });
            }
            Stmt::SetIndex { list, index, op, value, span } => {
                let Type::List(item) = self.ty(&list.ty) else { unreachable!() };
                let items = self.emitter.types.items(self.emitter.program, &item);
                // Değer hesaplanırken liste büyüyüp başka diziye taşınabilir, dizi ondan sonra alınır.
                let place = self.place(list, index);
                let stored = self.emitter.value(&item).unwrap();
                let new = self.scratch(stored);
                self.expr(value);
                self.push(I::LocalSet(new));
                self.element(place, &list.ty, index.span);
                if let Some(op) = op {
                    let (array, at) = (self.scratch(reference(items)), self.scratch(ValType::I32));
                    self.push(I::LocalSet(at));
                    self.push(I::LocalTee(array));
                    self.push(I::LocalGet(at));
                    self.push(I::LocalGet(array));
                    self.push(I::LocalGet(at));
                    self.push(I::ArrayGet(items));
                    self.push(I::LocalGet(new));
                    self.arithmetic(*op, &item, value, *span);
                    self.release(reference(items), array);
                    self.release(ValType::I32, at);
                } else {
                    self.push(I::LocalGet(new));
                }
                self.push(I::ArraySet(items));
                self.release(stored, new);
            }
            Stmt::While { condition, body } => {
                let leave = self.open(I::Block(BlockType::Empty));
                let next = self.open(I::Loop(BlockType::Empty));
                if !matches!(condition.kind, ExprKind::Bool(true)) {
                    self.expr(condition);
                    self.push(I::I32Eqz);
                    self.push(I::BrIf(self.label(leave)));
                }
                self.loops.push(Loop { leave, next });
                self.block(body);
                self.loops.pop();
                self.push(I::Br(self.label(next)));
                self.close();
                self.close();
            }
            Stmt::ForRange { local, from, to, inclusive, body } => self.for_range(*local, from, to, *inclusive, body),
            Stmt::ForEach { local, over, body } => self.for_each(*local, over, body),
            Stmt::Return(value) => {
                if let Some(value) = value {
                    self.expr(value);
                }
                self.push(I::Return);
            }
            Stmt::Break => self.push(I::Br(self.label(self.loops.last().unwrap().leave))),
            Stmt::Continue => self.push(I::Br(self.label(self.loops.last().unwrap().next))),
            Stmt::Expr(value) => {
                self.expr(value);
                if !is_unit(&value.ty) {
                    self.push(I::Drop);
                }
            }
        }
    }

    fn for_range(&mut self, local: LocalId, from: &Expr, to: &Expr, inclusive: bool, body: &Block) {
        self.expr(from);
        self.expr(to);
        let end = self.scratch(ValType::I64);
        self.push(I::LocalSet(end));
        self.bind(local);
        let index = self.slots[&local].index;
        let leave = self.open(I::Block(BlockType::Empty));
        let top = self.open(I::Loop(BlockType::Empty));
        self.push(I::LocalGet(index));
        self.push(I::LocalGet(end));
        self.push(if inclusive { I::I64GtS } else { I::I64GeS });
        self.push(I::BrIf(self.label(leave)));
        let next = self.open(I::Block(BlockType::Empty));
        self.loops.push(Loop { leave, next });
        self.block(body);
        self.loops.pop();
        self.close();
        if inclusive {
            // Son değer en büyük `tam` olabilir, artırmadan önce çıkılır.
            self.push(I::LocalGet(index));
            self.push(I::LocalGet(end));
            self.push(I::I64Eq);
            self.push(I::BrIf(self.label(leave)));
        }
        self.push(I::LocalGet(index));
        self.push(I::I64Const(1));
        self.push(I::I64Add);
        self.push(I::LocalSet(index));
        self.push(I::Br(self.label(top)));
        self.close();
        self.close();
        self.release(ValType::I64, end);
    }

    /// Uzunluğa her adımda bakılır: döngüde eklenen öğeye de sıra gelir.
    fn for_each(&mut self, local: LocalId, over: &Expr, body: &Block) {
        let ty = self.ty(&over.ty);
        let whole = self.emitter.value(&ty).unwrap();
        let (source, index) = (self.scratch(whole), self.scratch(ValType::I32));
        self.expr(over);
        self.push(I::LocalSet(source));
        self.push(I::I32Const(0));
        self.push(I::LocalSet(index));
        let leave = self.open(I::Block(BlockType::Empty));
        let top = self.open(I::Loop(BlockType::Empty));
        self.push(I::LocalGet(index));
        self.push(I::LocalGet(source));
        self.length(&ty);
        self.push(I::I32GeU);
        self.push(I::BrIf(self.label(leave)));
        self.push(I::LocalGet(source));
        if let Type::List(item) = &ty {
            let list = self.emitter.types.list(self.emitter.program, item);
            self.push(I::StructGet { struct_type_index: list, field_index: 1 });
            self.push(I::LocalGet(index));
            self.get_item(item);
        } else {
            self.push(I::LocalGet(index));
            self.letter();
        }
        self.bind(local);
        let next = self.open(I::Block(BlockType::Empty));
        self.loops.push(Loop { leave, next });
        self.block(body);
        self.loops.pop();
        self.close();
        self.push(I::LocalGet(index));
        self.push(I::I32Const(1));
        self.push(I::I32Add);
        self.push(I::LocalSet(index));
        self.push(I::Br(self.label(top)));
        self.close();
        self.close();
        self.release(whole, source);
        self.release(ValType::I32, index);
    }

    // İfadeler

    fn read(&mut self, slot: Slot) {
        self.push(I::LocalGet(slot.index));
        if let Some(cell) = slot.cell {
            self.push(I::StructGet { struct_type_index: cell, field_index: 0 });
        }
    }

    /// Liste ya da metin yığında; `i32` uzunluğunu bırakır.
    fn length(&mut self, ty: &Type) {
        match ty {
            Type::List(item) => {
                let list = self.emitter.types.list(self.emitter.program, item);
                self.push(I::StructGet { struct_type_index: list, field_index: 0 });
            }
            _ => self.push(I::ArrayLen),
        }
    }

    fn get_item(&mut self, item: &Type) {
        let items = self.emitter.types.items(self.emitter.program, item);
        self.push(if *item == Type::Bool { I::ArrayGetU(items) } else { I::ArrayGet(items) });
    }

    /// Metin ve yeri yığında; tek harflik metin bırakır.
    fn letter(&mut self) {
        let text = self.emitter.types.text();
        self.push(I::ArrayGet(text));
        self.push(I::ArrayNewFixed { array_type_index: text, array_size: 1 });
    }

    /// `yer op= değer` işleminin sonucunu yığına koyar. Değer önce hesaplanır; yeri kendisi de değiştirebilir.
    fn update(&mut self, op: BinaryOp, ty: &Type, value: &Expr, span: Span, read: impl FnOnce(&mut Self)) {
        if value.is_still() {
            read(self);
            self.expr(value);
        } else {
            let stored = self.emitter.value(ty).unwrap();
            let new = self.scratch(stored);
            self.expr(value);
            self.push(I::LocalSet(new));
            read(self);
            self.push(I::LocalGet(new));
            self.release(stored, new);
        }
        self.arithmetic(op, ty, value, span);
    }

    /// `kaynak[yer]` için iki geçici değişken: kaynak ve `i64` yer.
    fn place(&mut self, object: &Expr, index: &Expr) -> (u32, u32) {
        let ty = self.ty(&object.ty);
        let whole = self.emitter.value(&ty).unwrap();
        let source = self.scratch(whole);
        let at = self.scratch(ValType::I64);
        self.expr(object);
        self.push(I::LocalSet(source));
        self.expr(index);
        self.push(I::LocalSet(at));
        (source, at)
    }

    /// Sınırı denetler, diziyi ve `i32` yeri yığına koyar. Geçici değişkenleri bırakır.
    fn element(&mut self, (source, at): (u32, u32), ty: &Type, span: Span) {
        let ty = self.ty(ty);
        let whole = self.emitter.value(&ty).unwrap();
        self.push(I::LocalGet(at));
        self.push(I::LocalGet(source));
        self.length(&ty);
        self.push(I::I64ExtendI32U);
        self.push(I::I64GeU);
        self.open(I::If(BlockType::Empty));
        self.push(I::I32Const(Fault::OutOfBounds as i32));
        self.position(span);
        self.push(I::LocalGet(at));
        self.push(I::LocalGet(source));
        self.length(&ty);
        self.push(I::I64ExtendI32U);
        self.push(I::Call(import("hata")));
        self.push(I::Unreachable);
        self.close();
        self.push(I::LocalGet(source));
        if let Type::List(item) = &ty {
            let list = self.emitter.types.list(self.emitter.program, item);
            self.push(I::StructGet { struct_type_index: list, field_index: 1 });
        }
        self.push(I::LocalGet(at));
        self.push(I::I32WrapI64);
        self.release(whole, source);
        self.release(ValType::I64, at);
    }

    pub fn expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Int(value) => self.push(I::I64Const(*value)),
            ExprKind::Float(value) => self.push(I::F64Const((*value).into())),
            ExprKind::Bool(value) => self.push(I::I32Const((*value).into())),
            ExprKind::Text(text) => {
                let global = self.emitter.literal(text);
                self.push(I::GlobalGet(global));
            }
            ExprKind::Concat(parts) => {
                for (i, part) in parts.iter().enumerate() {
                    self.expr(part);
                    if i > 0 {
                        let concat = self.emitter.runtime(Runtime::Concat);
                        self.push(I::Call(concat));
                    }
                }
            }
            ExprKind::Local(local) => self.read(self.slots[local]),
            ExprKind::List(items) => {
                let Type::List(item) = self.ty(&expr.ty) else { unreachable!() };
                let array = self.emitter.types.items(self.emitter.program, &item);
                let list = self.emitter.types.list(self.emitter.program, &item);
                self.push(I::I32Const(items.len() as i32));
                // Motorların tek seferde kabul ettiği öğe sayısı sınırlıdır, uzun liste parça parça dolar.
                if items.len() <= 1000 {
                    items.iter().for_each(|item| self.expr(item));
                    self.push(I::ArrayNewFixed { array_type_index: array, array_size: items.len() as u32 });
                } else {
                    let target = self.scratch(reference(array));
                    self.push(I::I32Const(items.len() as i32));
                    self.push(I::ArrayNewDefault(array));
                    self.push(I::LocalSet(target));
                    for (i, item) in items.iter().enumerate() {
                        self.push(I::LocalGet(target));
                        self.push(I::I32Const(i as i32));
                        self.expr(item);
                        self.push(I::ArraySet(array));
                    }
                    self.push(I::LocalGet(target));
                    self.release(reference(array), target);
                }
                self.push(I::StructNew(list));
            }
            ExprKind::Not(value) => {
                self.expr(value);
                self.push(I::I32Eqz);
            }
            ExprKind::Negate(value) => {
                if self.ty(&value.ty) == Type::Float {
                    self.expr(value);
                    self.push(I::F64Neg);
                } else {
                    self.push(I::I64Const(0));
                    self.expr(value);
                    self.arithmetic(BinaryOp::Sub, &Type::Int, value, expr.span);
                }
            }
            ExprKind::Binary(op, left, right) => self.binary(*op, left, right, expr.span),
            ExprKind::Call { function, types, args } => self.call(*function, types, args, expr.span),
            ExprKind::CallValue { callee, args } => {
                let ty = self.ty(&callee.ty);
                let closure = self.emitter.types.closure(self.emitter.program, &ty);
                let code = self.emitter.types.code(self.emitter.program, &ty);
                let target = self.scratch(reference(closure));
                self.expr(callee);
                self.push(I::LocalTee(target));
                args.iter().for_each(|arg| self.expr(arg));
                self.push(I::LocalGet(target));
                self.push(I::StructGet { struct_type_index: closure, field_index: 0 });
                self.push(I::CallRef(code));
                self.release(reference(closure), target);
            }
            ExprKind::Function { function, types } => {
                let types: Rc<[Type]> = types.iter().map(|ty| self.ty(ty)).collect();
                let ty = self.ty(&expr.ty);
                let closure = self.emitter.types.closure(self.emitter.program, &ty);
                let thunk = self.emitter.function(Key::Thunk(*function, types));
                self.emitter.reference(thunk);
                self.push(I::RefFunc(thunk));
                self.push(I::StructNew(closure));
            }
            ExprKind::Lambda(lambda) => self.lambda(lambda, &expr.ty),
            ExprKind::Struct(values) => self.construct(values, &expr.ty),
            ExprKind::Variant { variant, args } => {
                let ty = self.ty(&expr.ty);
                self.push(I::I32Const(*variant as i32));
                args.iter().for_each(|arg| self.expr(arg));
                let index = if args.is_empty() {
                    self.emitter.types.enumeration(self.emitter.program, &ty)
                } else {
                    self.emitter.types.case(self.emitter.program, &ty, *variant)
                };
                self.push(I::StructNew(index));
            }
            ExprKind::Field { object, field } => {
                let ty = self.ty(&object.ty);
                let index = self.emitter.types.structure(self.emitter.program, &ty);
                self.expr(object);
                self.push(I::StructGet { struct_type_index: index, field_index: *field as u32 });
            }
            ExprKind::Index { object, index } => {
                let place = self.place(object, index);
                self.element(place, &object.ty, index.span);
                match self.ty(&object.ty) {
                    Type::List(item) => self.get_item(&item),
                    _ => self.letter(),
                }
            }
            ExprKind::If { condition, then, otherwise } => {
                let ty = self.block_type(&expr.ty);
                self.expr(condition);
                self.open(I::If(ty));
                self.block(then);
                if let Some(otherwise) = otherwise {
                    self.push(I::Else);
                    self.block(otherwise);
                }
                self.close();
            }
            ExprKind::Match { value, arms } => self.match_expr(value, arms, &expr.ty),
            ExprKind::Error => unreachable!("hatalı program üretime geçti"),
        }
        if expr.ty == Type::Never {
            self.push(I::Unreachable);
        }
    }

    fn lambda(&mut self, lambda: &Lambda, ty: &Type) {
        let ty = self.ty(ty);
        let slots: Vec<Slot> = lambda.captures.iter().map(|local| self.slots[local]).collect();
        let captures: Vec<ValType> = lambda
            .captures
            .iter()
            .zip(&slots)
            .map(|(local, slot)| match slot.cell {
                Some(cell) => reference(cell),
                None => self.value_type(&self.source[*local].ty.clone()).unwrap(),
            })
            .collect();
        let env = self.emitter.types.environment(self.emitter.program, &ty, &captures);
        let work = LambdaWork { lambda: lambda.clone(), args: self.args.clone(), locals: self.source.clone(), env, ty };
        let index = self.emitter.enqueue(Work::Lambda(Box::new(work)), "adsız".into());
        self.emitter.reference(index);
        self.push(I::RefFunc(index));
        slots.iter().for_each(|slot| self.push(I::LocalGet(slot.index)));
        self.push(I::StructNew(env));
    }

    fn construct(&mut self, values: &[(usize, Expr)], ty: &Type) {
        let ty = self.ty(ty);
        let index = self.emitter.types.structure(self.emitter.program, &ty);
        if values.iter().enumerate().all(|(i, (field, _))| i == *field) {
            values.iter().for_each(|(_, value)| self.expr(value));
        } else {
            // Alanlar başka sırada yazılmış: yazıldığı sırada hesaplanır, tanımdaki sırada yığına konur.
            let mut held = Vec::new();
            for (field, value) in values {
                let ty = self.value_type(&value.ty).unwrap_or(ValType::I32);
                self.expr(value);
                let place = self.scratch(ty);
                self.push(I::LocalSet(place));
                held.push((*field, ty, place));
            }
            held.sort_by_key(|(field, ..)| *field);
            for (_, ty, place) in held {
                self.push(I::LocalGet(place));
                self.release(ty, place);
            }
        }
        self.push(I::StructNew(index));
    }

    fn call(&mut self, function: FunctionId, types: &[Type], args: &[Expr], span: Span) {
        args.iter().for_each(|arg| self.expr(arg));
        let types: Rc<[Type]> = types.iter().map(|ty| self.ty(ty)).collect();
        let target = &self.emitter.program.functions[function];
        if matches!(target.body, Body::Builtin) {
            let first = target.params.first().map(|param| param.substitute(&types));
            match (&*target.name, &first) {
                ("uzunluk", Some(ty)) => {
                    self.length(ty);
                    return self.push(I::I64ExtendI32U);
                }
                ("kesir", _) => return self.push(I::F64ConvertI64S),
                ("karekök", _) => return self.push(I::F64Sqrt),
                ("taban", _) => return self.push(I::F64Floor),
                ("tavan", _) => return self.push(I::F64Ceil),
                ("metin", Some(ty)) => return self.text_of(ty),
                ("_iç_metin", Some(ty)) => return self.inner_text(ty),
                ("özet", Some(ty)) => return self.hash_of(ty),
                _ => {}
            }
        }
        if target.span.in_prelude() && !span.in_prelude() {
            self.push(I::I32Const(span.start as i32));
            self.push(I::GlobalSet(POSITION));
        }
        let index = self.emitter.function(Key::Function(function, types));
        self.push(I::Call(index));
    }

    /// Yığındaki değerin metni.
    pub fn text_of(&mut self, ty: &Type) {
        let index = match ty {
            Type::Text => return,
            Type::Int => self.emitter.helper("_tam_metni", &[]),
            Type::Float => self.emitter.helper("_kesir_metni", &[]),
            Type::List(item) => self.emitter.helper("_liste_metni", &[(**item).clone()]),
            Type::Struct(id, args) if self.emitter.program.map == Some(*id) => self.emitter.helper("_sözlük_metni", args),
            _ => self.emitter.function(Key::Text(ty.clone())),
        };
        self.push(I::Call(index));
    }

    /// Başka bir değerin içindeki metin tırnaklı yazılır.
    fn inner_text(&mut self, ty: &Type) {
        if *ty == Type::Text {
            let quote = self.emitter.helper("_tırnakla", &[]);
            return self.push(I::Call(quote));
        }
        self.text_of(ty);
    }

    pub fn hash_of(&mut self, ty: &Type) {
        let index = match ty {
            Type::Int | Type::Bool | Type::Float => {
                match ty {
                    Type::Bool => self.push(I::I64ExtendI32U),
                    Type::Float => {
                        // -0.0 ile 0.0 eşittir, özetleri de aynı olmalı.
                        self.push(I::F64Const(0.0.into()));
                        self.push(I::F64Add);
                        self.push(I::I64ReinterpretF64);
                    }
                    _ => {}
                }
                self.push(I::I64Const(17));
                self.emitter.helper("_karıştır", &[])
            }
            Type::Text => self.emitter.helper("_metin_özeti", &[]),
            Type::List(item) => self.emitter.helper("_liste_özeti", &[(**item).clone()]),
            Type::Struct(id, args) if self.emitter.program.map == Some(*id) => self.emitter.helper("_sözlük_özeti", args),
            _ => self.emitter.function(Key::Hash(ty.clone())),
        };
        self.push(I::Call(index));
    }

    pub fn equal(&mut self, ty: &Type) {
        let index = match ty {
            Type::Int => return self.push(I::I64Eq),
            Type::Float => return self.push(I::F64Eq),
            Type::Bool => return self.push(I::I32Eq),
            Type::Function(..) => return self.push(I::RefEq),
            Type::Text => self.emitter.runtime(Runtime::TextEqual),
            Type::List(item) => self.emitter.helper("_liste_eşit", &[(**item).clone()]),
            Type::Struct(id, args) if self.emitter.program.map == Some(*id) => self.emitter.helper("_sözlük_eşit", args),
            _ => self.emitter.function(Key::Equal(ty.clone())),
        };
        self.push(I::Call(index));
    }

    fn binary(&mut self, op: BinaryOp, left: &Expr, right: &Expr, span: Span) {
        use BinaryOp::*;
        self.expr(left);
        if matches!(op, And | Or) {
            self.open(I::If(BlockType::Result(ValType::I32)));
            if op == Or {
                self.push(I::I32Const(1));
                self.push(I::Else);
            }
            self.expr(right);
            if op == And {
                self.push(I::Else);
                self.push(I::I32Const(0));
            }
            return self.close();
        }
        self.expr(right);
        let ty = self.ty(&left.ty);
        match (op, &ty) {
            (Equal | NotEqual, _) => {
                self.equal(&ty);
                if op == NotEqual {
                    self.push(I::I32Eqz);
                }
            }
            (Less | LessEqual | Greater | GreaterEqual, Type::Float) => self.push(match op {
                Less => I::F64Lt,
                LessEqual => I::F64Le,
                Greater => I::F64Gt,
                _ => I::F64Ge,
            }),
            (Less | LessEqual | Greater | GreaterEqual, _) => {
                if ty == Type::Text {
                    let compare = self.emitter.program.functions.iter().position(|function| &*function.name == "karşılaştır").unwrap();
                    let compare = self.emitter.function(Key::Function(compare, [].into()));
                    self.push(I::Call(compare));
                    self.push(I::I64Const(0));
                }
                self.push(match op {
                    Less => I::I64LtS,
                    LessEqual => I::I64LeS,
                    Greater => I::I64GtS,
                    _ => I::I64GeS,
                });
            }
            _ => self.arithmetic(op, &ty, right, span),
        }
    }

    /// İki değer yığında. `right` yalnızca sabit mi diye bakmak içindir.
    fn arithmetic(&mut self, op: BinaryOp, ty: &Type, right: &Expr, span: Span) {
        use BinaryOp::*;
        match ty {
            Type::Text => {
                let concat = self.emitter.runtime(Runtime::Concat);
                return self.push(I::Call(concat));
            }
            Type::Float => {
                return self.push(match op {
                    Add => I::F64Add,
                    Sub => I::F64Sub,
                    Mul => I::F64Mul,
                    _ => I::F64Div,
                });
            }
            _ => {}
        }
        let constant = if let ExprKind::Int(value) = right.kind { Some(value) } else { None };
        match op {
            Add | Sub => {
                let (a, b, sum) = (self.scratch(ValType::I64), self.scratch(ValType::I64), self.scratch(ValType::I64));
                self.push(I::LocalSet(b));
                self.push(I::LocalTee(a));
                self.push(I::LocalGet(b));
                self.push(if op == Add { I::I64Add } else { I::I64Sub });
                self.push(I::LocalTee(sum));
                self.push(I::LocalGet(a));
                match constant {
                    // Sabitin işareti belliyse taşma tek karşılaştırmayla anlaşılır.
                    Some(value) => self.push(if (value >= 0) == (op == Add) { I::I64LtS } else { I::I64GtS }),
                    None => {
                        self.push(I::I64Xor);
                        self.push(I::LocalGet(b));
                        self.push(I::LocalGet(if op == Add { sum } else { a }));
                        self.push(I::I64Xor);
                        self.push(I::I64And);
                        self.push(I::I64Const(0));
                        self.push(I::I64LtS);
                    }
                }
                self.fail_if_at(Fault::Overflow, span);
                self.push(I::LocalGet(sum));
                [a, b, sum].into_iter().for_each(|local| self.release(ValType::I64, local));
            }
            Div if constant.is_some_and(|value| value != 0 && value != -1) => self.push(I::I64DivS),
            Rem if constant.is_some_and(|value| value != 0) => self.push(I::I64RemS),
            Rem => {
                let b = self.scratch(ValType::I64);
                self.push(I::LocalTee(b));
                self.push(I::I64Eqz);
                self.fail_if_at(Fault::DivisionByZero, span);
                self.push(I::LocalGet(b));
                self.push(I::I64RemS);
                self.release(ValType::I64, b);
            }
            _ => {
                self.position(span);
                let index = self.emitter.runtime(if op == Mul { Runtime::Multiply } else { Runtime::Divide });
                self.push(I::Call(index));
            }
        }
    }

    fn match_expr(&mut self, value: &Expr, arms: &[Arm], result: &Type) {
        let ty = self.ty(&value.ty);
        let whole = self.emitter.value(&ty).unwrap_or(ValType::I32);
        let subject = self.scratch(whole);
        self.expr(value);
        self.push(I::LocalSet(subject));
        let block_type = self.block_type(result);
        let end = self.open(I::Block(block_type));
        for arm in arms {
            let fail = self.open(I::Block(BlockType::Empty));
            self.pattern(&arm.pattern, &ty, subject, fail);
            self.block(&arm.body);
            self.push(I::Br(self.label(end)));
            self.close();
        }
        self.push(I::Unreachable);
        self.close();
        self.release(whole, subject);
    }

    /// `subject` yerindeki değer kalıba uymuyorsa `fail`e atlar.
    fn pattern(&mut self, pattern: &Pattern, ty: &Type, subject: u32, fail: u32) {
        match pattern {
            Pattern::Any => return,
            Pattern::Bind(local) => {
                self.push(I::LocalGet(subject));
                return self.bind(*local);
            }
            Pattern::Int(value) => {
                self.push(I::LocalGet(subject));
                self.push(I::I64Const(*value));
                self.push(I::I64Ne);
            }
            Pattern::Bool(value) => {
                self.push(I::LocalGet(subject));
                if *value {
                    self.push(I::I32Eqz);
                }
            }
            Pattern::Text(text) => {
                self.push(I::LocalGet(subject));
                let global = self.emitter.literal(text);
                self.push(I::GlobalGet(global));
                self.equal(&Type::Text);
                self.push(I::I32Eqz);
            }
            Pattern::Variant(variant, inner) => {
                let Type::Enum(id, args) = ty else { unreachable!() };
                let program = self.emitter.program;
                let base = self.emitter.types.enumeration(program, ty);
                if program.enums[*id].variants.len() > 1 {
                    self.push(I::LocalGet(subject));
                    self.push(I::StructGet { struct_type_index: base, field_index: 0 });
                    self.push(I::I32Const(*variant as i32));
                    self.push(I::I32Ne);
                    self.push(I::BrIf(self.label(fail)));
                }
                if inner.iter().all(|pattern| *pattern == Pattern::Any) {
                    return;
                }
                let case = self.emitter.types.case(program, ty, *variant);
                let opened = self.scratch(reference(case));
                self.push(I::LocalGet(subject));
                self.push(I::RefCastNonNull(HeapType::Concrete(case)));
                self.push(I::LocalSet(opened));
                for (i, pattern) in inner.iter().enumerate().filter(|(_, pattern)| **pattern != Pattern::Any) {
                    let ty = program.enums[*id].variants[*variant].1[i].substitute(args);
                    let value = self.emitter.value(&ty).unwrap();
                    self.push(I::LocalGet(opened));
                    self.push(I::StructGet { struct_type_index: case, field_index: i as u32 + 1 });
                    if let Pattern::Bind(local) = pattern {
                        self.bind(*local);
                        continue;
                    }
                    let place = self.scratch(value);
                    self.push(I::LocalSet(place));
                    self.pattern(pattern, &ty, place, fail);
                    self.release(value, place);
                }
                self.release(reference(case), opened);
                return;
            }
        }
        self.push(I::BrIf(self.label(fail)));
    }
}
