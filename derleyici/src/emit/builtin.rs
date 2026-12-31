//! Gövdesi elle yazılan işlevler: listelerin büyümesi, metin belleği, taşma denetimli çarpma.

use std::rc::Rc;

use wasm_encoder::{BlockType, Instruction as I, MemArg, MemArgTarget, ValType};

use super::function::Func;
use super::types::reference;
use super::{Compiled, Emitter, Fault, Key, POSITION, Runtime, import};
use crate::hir::{FunctionId, Type};

const WORD: MemArg = MemArg { offset: 0, align: 2, target: MemArgTarget::Memory(0), ordering: None };

impl Func<'_, '_> {
    fn all<const N: usize>(&mut self, instructions: [I<'static>; N]) {
        instructions.into_iter().for_each(|instruction| self.push(instruction));
    }

    /// Hazır işlevlerde hata yeri, çağıranın bıraktığı konumdur.
    fn fail_here(&mut self, fault: Fault, a: I<'static>, b: I<'static>) {
        self.fail_if(fault, |func| func.push(I::GlobalGet(POSITION)), [a, b]);
    }

    /// `index` 0'dan `end`e giderken gövdeyi yineler. İkisi de `i32`.
    fn count(&mut self, index: u32, end: u32, body: impl FnOnce(&mut Self)) {
        self.all([I::I32Const(0), I::LocalSet(index)]);
        let leave = self.open(I::Block(BlockType::Empty));
        let top = self.open(I::Loop(BlockType::Empty));
        self.all([I::LocalGet(index), I::LocalGet(end), I::I32GeU, I::BrIf(self.label(leave))]);
        body(self);
        self.all([I::LocalGet(index), I::I32Const(1), I::I32Add, I::LocalSet(index), I::Br(self.label(top))]);
        self.close();
        self.close();
    }
}

fn func<'e, 'p>(emitter: &'e mut Emitter<'p>, params: usize) -> Func<'e, 'p> {
    Func::new(emitter, params as u32, [].into(), [].into())
}

/// Bütün işlev değerleri kendilerini ilk değer olarak alır, adlı işlev almaz: araya bu girer.
pub fn thunk(emitter: &mut Emitter, id: FunctionId, args: Rc<[Type]>) -> Compiled {
    let signature = &emitter.program.functions[id];
    let params: Rc<[Type]> = signature.params.iter().map(|param| param.substitute(&args)).collect();
    let ty = Type::Function(params.clone(), signature.result.substitute(&args).into());
    let code = emitter.types.code(emitter.program, &ty);
    let first = params.first().cloned();
    let name = signature.name.clone();
    let builtin = matches!(signature.body, crate::hir::Body::Builtin);
    let mut func = func(emitter, params.len() + 1);
    (0..params.len() as u32).for_each(|i| func.push(I::LocalGet(i + 1)));
    // Çağrı yerinde açılan yerleşiklerin ayrı bir gövdesi yoktur.
    match (builtin, &*name, &first) {
        (true, "metin", Some(first)) => func.text_of(first),
        (true, "özet", Some(first)) => func.hash_of(first),
        _ => {
            let target = func.emitter.function(Key::Function(id, args));
            func.push(I::Call(target));
        }
    }
    func.finish(code)
}

pub fn compile(emitter: &mut Emitter, id: FunctionId, args: Rc<[Type]>) -> Compiled {
    let program = emitter.program;
    let signature = &program.functions[id];
    let types: Vec<Type> = signature.params.iter().map(|param| param.substitute(&args)).collect();
    let params: Vec<ValType> = types.iter().map(|ty| emitter.value(ty).unwrap()).collect();
    let result = emitter.value(&signature.result.substitute(&args));
    let ty = emitter.types.signature(params.clone(), result);
    let text = emitter.types.text();
    let mut func = func(emitter, params.len());
    let first_is_text = types.first() == Some(&Type::Text);
    match &*signature.name {
        "_yaz" => {
            let out = func.emitter.runtime(Runtime::TextOut);
            func.all([I::LocalGet(0), I::Call(out), I::Call(import("yaz"))]);
        }
        "_satır" => func.all([I::Call(import("oku")), I::I64ExtendI32S]),
        "_bellekten" => {
            let read = func.emitter.runtime(Runtime::TextIn);
            func.all([I::LocalGet(0), I::I32WrapI64, I::Call(read)]);
        }
        "dur" => {
            let out = func.emitter.runtime(Runtime::TextOut);
            let length = func.scratch(ValType::I32);
            func.all([I::LocalGet(0), I::Call(out), I::LocalSet(length), I::I32Const(Fault::Stop as i32), I::GlobalGet(POSITION)]);
            func.all([I::LocalGet(length), I::I64ExtendI32U, I::I64Const(0), I::Call(import("hata")), I::Unreachable]);
        }
        "rastgele" => func.push(I::Call(import("rastgele"))),
        "zaman" => func.push(I::Call(import("zaman"))),
        "sin" | "cos" | "ln" => func.all([I::LocalGet(0), I::Call(import(&signature.name))]),
        "üs" => func.all([I::LocalGet(0), I::LocalGet(1), I::Call(import("us"))]),
        "kesir" => func.all([I::LocalGet(0), I::F64ConvertI64S]),
        "karekök" => func.all([I::LocalGet(0), I::F64Sqrt]),
        "taban" => func.all([I::LocalGet(0), I::F64Floor]),
        "tavan" => func.all([I::LocalGet(0), I::F64Ceil]),
        "tam" => {
            // 2^63 tam sınırdır; NaN iki karşılaştırmayı da geçemez.
            func.all([I::LocalGet(0), I::F64Const((-9223372036854775808.0).into()), I::F64Ge]);
            func.all([I::LocalGet(0), I::F64Const(9223372036854775808.0.into()), I::F64Lt, I::I32And, I::I32Eqz]);
            func.fail_here(Fault::FloatToInt, I::I64Const(0), I::I64Const(0));
            func.all([I::LocalGet(0), I::I64TruncF64S]);
        }
        "_kesir_metni" => {
            let read = func.emitter.runtime(Runtime::TextIn);
            func.all([I::LocalGet(0), I::Call(import("kesir_metni")), I::Call(read)]);
        }
        "_kesire" => {
            let out = func.emitter.runtime(Runtime::TextOut);
            func.all([I::LocalGet(0), I::Call(out), I::Call(import("metin_kesri"))]);
        }
        "_karıştır" => {
            let x = func.scratch(ValType::I64);
            func.all([I::LocalGet(0), I::I64Const(HASH_FACTOR), I::I64Mul, I::LocalGet(1), I::I64Add, I::LocalTee(x), I::LocalGet(x)]);
            func.all([I::I64Const(32), I::I64ShrU, I::I64Xor, I::I64Const(HASH_FACTOR), I::I64Mul, I::LocalTee(x)]);
            func.all([I::LocalGet(x), I::I64Const(29), I::I64ShrU, I::I64Xor, I::I64Const(i64::MAX), I::I64And]);
        }
        "uzunluk" if first_is_text => func.all([I::LocalGet(0), I::ArrayLen, I::I64ExtendI32U]),
        "dilim" if first_is_text => {
            let length = func.scratch(ValType::I32);
            func.all([I::LocalGet(0), I::ArrayLen, I::LocalSet(length)]);
            slice(&mut func, length, text, |func| func.push(I::LocalGet(0)));
        }
        "_kod" => {
            let length = func.scratch(ValType::I64);
            func.all([I::LocalGet(1), I::LocalGet(0), I::ArrayLen, I::I64ExtendI32U, I::LocalTee(length), I::I64GeU]);
            func.fail_here(Fault::OutOfBounds, I::LocalGet(1), I::LocalGet(length));
            func.all([I::LocalGet(0), I::LocalGet(1), I::I32WrapI64, I::ArrayGet(text), I::I64ExtendI32U]);
        }
        "kodlar" => {
            let items = func.emitter.types.items(program, &Type::Int);
            let list = func.emitter.types.list(program, &Type::Int);
            let (codes, i, length) = (func.scratch(reference(items)), func.new_local(ValType::I32), func.new_local(ValType::I32));
            func.all([I::LocalGet(0), I::ArrayLen, I::LocalTee(length), I::ArrayNewDefault(items), I::LocalSet(codes)]);
            func.count(i, length, |func| {
                func.all([I::LocalGet(codes), I::LocalGet(i), I::LocalGet(0), I::LocalGet(i), I::ArrayGet(text)]);
                func.all([I::I64ExtendI32U, I::ArraySet(items)]);
            });
            func.all([I::LocalGet(length), I::LocalGet(codes), I::StructNew(list)]);
        }
        "kodlardan" => {
            let items = func.emitter.types.items(program, &Type::Int);
            let list = func.emitter.types.list(program, &Type::Int);
            let (made, i, length) = (func.scratch(reference(text)), func.new_local(ValType::I32), func.new_local(ValType::I32));
            let code = func.scratch(ValType::I64);
            func.all([I::LocalGet(0), I::StructGet { struct_type_index: list, field_index: 0 }, I::LocalTee(length)]);
            func.all([I::ArrayNewDefault(text), I::LocalSet(made)]);
            func.count(i, length, |func| {
                func.all([I::LocalGet(0), I::StructGet { struct_type_index: list, field_index: 1 }, I::LocalGet(i), I::ArrayGet(items)]);
                func.all([I::LocalTee(code), I::I64Const(0x110000), I::I64GeU]);
                // Vekil kodlar (D800-DFFF) tek başına harf değildir.
                func.all([I::LocalGet(code), I::I64Const(11), I::I64ShrU, I::I64Const(0x1b), I::I64Eq, I::I32Or]);
                func.fail_here(Fault::NotACharacter, I::LocalGet(code), I::I64Const(0));
                func.all([I::LocalGet(made), I::LocalGet(i), I::LocalGet(code), I::I32WrapI64, I::ArraySet(text)]);
            });
            func.push(I::LocalGet(made));
        }
        name @ ("uzunluk" | "ekle" | "çıkar" | "liste" | "dilim") => {
            let item = match (&types[0], name) {
                (_, "liste") => types[1].clone(),
                (Type::List(item), _) => (**item).clone(),
                _ => unreachable!(),
            };
            list_function(&mut func, name, &item);
        }
        // `metin` ve benzerleri çağrı yerinde açılır.
        name => unreachable!("gövdesi olmayan yerleşik: {name}"),
    }
    func.finish(ty)
}

pub const HASH_FACTOR: i64 = 0x9E37_79B9_7F4A_7C15_u64 as i64;

/// `dilim(kaynak, baş, son)`: denetler ve yeni diziyi yığına koyar. `length` kaynağın `i32` uzunluğudur.
fn slice(func: &mut Func, length: u32, array: u32, source: impl FnOnce(&mut Func)) {
    let (made, wide) = (func.scratch(reference(array)), func.scratch(ValType::I64));
    func.all([I::LocalGet(1), I::LocalGet(2), I::I64GtU]);
    func.fail_here(Fault::BadRange, I::LocalGet(1), I::LocalGet(2));
    func.all([I::LocalGet(2), I::LocalGet(length), I::I64ExtendI32U, I::LocalTee(wide), I::I64GtU]);
    func.fail_here(Fault::RangeTooLong, I::LocalGet(2), I::LocalGet(wide));
    func.all([I::LocalGet(2), I::LocalGet(1), I::I64Sub, I::I32WrapI64, I::ArrayNewDefault(array), I::LocalTee(made), I::I32Const(0)]);
    source(func);
    func.all([I::LocalGet(1), I::I32WrapI64, I::LocalGet(made), I::ArrayLen]);
    func.all([I::ArrayCopy { array_type_index_dst: array, array_type_index_src: array }, I::LocalGet(made)]);
}

fn list_function(func: &mut Func, name: &str, item: &Type) {
    let program = func.emitter.program;
    let items = func.emitter.types.items(program, item);
    let list = func.emitter.types.list(program, item);
    let (length, array) =
        (I::StructGet { struct_type_index: list, field_index: 0 }, I::StructGet { struct_type_index: list, field_index: 1 });
    match name {
        "uzunluk" => func.all([I::LocalGet(0), length, I::I64ExtendI32U]),
        "dilim" => {
            let (n, made) = (func.scratch(ValType::I32), func.scratch(reference(items)));
            func.all([I::LocalGet(0), length.clone(), I::LocalSet(n)]);
            slice(func, n, items, |func| func.all([I::LocalGet(0), array]));
            func.all([I::LocalSet(made), I::LocalGet(made), I::ArrayLen, I::LocalGet(made), I::StructNew(list)]);
        }
        "ekle" => {
            let (n, old, new) = (func.scratch(ValType::I32), func.scratch(reference(items)), func.new_local(reference(items)));
            func.all([I::LocalGet(0), length, I::LocalTee(n), I::LocalGet(0), array, I::LocalTee(old), I::ArrayLen, I::I32Eq]);
            func.open(I::If(BlockType::Empty));
            // Dolunca iki katına çıkar, eklemenin ortalama maliyeti sabit kalır.
            func.all([I::LocalGet(n), I::I32Const(1), I::I32Shl, I::I32Const(4), I::I32Add, I::ArrayNewDefault(items), I::LocalSet(new)]);
            func.all([I::LocalGet(new), I::I32Const(0), I::LocalGet(old), I::I32Const(0), I::LocalGet(n)]);
            func.push(I::ArrayCopy { array_type_index_dst: items, array_type_index_src: items });
            func.all([I::LocalGet(0), I::LocalGet(new), I::StructSet { struct_type_index: list, field_index: 1 }]);
            func.all([I::LocalGet(new), I::LocalSet(old)]);
            func.close();
            func.all([I::LocalGet(old), I::LocalGet(n), I::LocalGet(1), I::ArraySet(items)]);
            func.all([I::LocalGet(0), I::LocalGet(n), I::I32Const(1), I::I32Add, I::StructSet { struct_type_index: list, field_index: 0 }]);
        }
        "çıkar" => {
            let n = func.scratch(ValType::I32);
            func.all([I::LocalGet(0), length, I::LocalTee(n), I::I32Eqz]);
            func.fail_here(Fault::EmptyList, I::I64Const(0), I::I64Const(0));
            func.all([I::LocalGet(0), I::LocalGet(n), I::I32Const(1), I::I32Sub, I::LocalTee(n)]);
            func.push(I::StructSet { struct_type_index: list, field_index: 0 });
            func.all([I::LocalGet(0), array, I::LocalGet(n)]);
            func.push(if *item == Type::Bool { I::ArrayGetU(items) } else { I::ArrayGet(items) });
        }
        _ => {
            func.all([I::LocalGet(0), I::I64Const(0), I::I64LtS]);
            func.fail_here(Fault::NegativeSize, I::LocalGet(0), I::I64Const(0));
            // Belleğe sığmayacak boyda motor kendisi durur.
            func.all([I::LocalGet(0), I::I64Const(i32::MAX as i64), I::I64GtS]);
            func.fail_here(Fault::Overflow, I::I64Const(0), I::I64Const(0));
            func.all([
                I::LocalGet(0),
                I::I32WrapI64,
                I::LocalGet(1),
                I::LocalGet(0),
                I::I32WrapI64,
                I::ArrayNew(items),
                I::StructNew(list),
            ]);
        }
    }
}

pub fn runtime(emitter: &mut Emitter, runtime: Runtime) -> Compiled {
    let text = emitter.types.text();
    let string = reference(text);
    let (params, result) = match runtime {
        Runtime::TextOut => (vec![string], ValType::I32),
        Runtime::TextIn => (vec![ValType::I32], string),
        Runtime::Concat => (vec![string, string], string),
        Runtime::TextEqual => (vec![string, string], ValType::I32),
        Runtime::Multiply | Runtime::Divide => (vec![ValType::I64, ValType::I64, ValType::I32], ValType::I64),
    };
    let ty = emitter.types.signature(params.clone(), Some(result));
    let mut func = func(emitter, params.len());
    match runtime {
        Runtime::TextOut => {
            let (length, i, pages) = (func.new_local(ValType::I32), func.new_local(ValType::I32), func.new_local(ValType::I32));
            func.all([I::LocalGet(0), I::ArrayLen, I::LocalTee(length), I::I32Const(14), I::I32ShrU, I::I32Const(1), I::I32Add]);
            func.all([I::MemorySize(0), I::I32Sub, I::LocalTee(pages), I::I32Const(0), I::I32GtS]);
            func.open(I::If(BlockType::Empty));
            func.all([I::LocalGet(pages), I::MemoryGrow(0), I::Drop]);
            func.close();
            func.count(i, length, |func| {
                func.all([I::LocalGet(i), I::I32Const(2), I::I32Shl, I::LocalGet(0), I::LocalGet(i), I::ArrayGet(text), I::I32Store(WORD)]);
            });
            func.push(I::LocalGet(length));
        }
        Runtime::TextIn => {
            let (made, i) = (func.scratch(string), func.new_local(ValType::I32));
            func.all([I::LocalGet(0), I::ArrayNewDefault(text), I::LocalSet(made)]);
            func.count(i, 0, |func| {
                func.all([
                    I::LocalGet(made),
                    I::LocalGet(i),
                    I::LocalGet(i),
                    I::I32Const(2),
                    I::I32Shl,
                    I::I32Load(WORD),
                    I::ArraySet(text),
                ]);
            });
            func.push(I::LocalGet(made));
        }
        Runtime::Concat => {
            let made = func.scratch(string);
            let copy = I::ArrayCopy { array_type_index_dst: text, array_type_index_src: text };
            func.all([I::LocalGet(0), I::ArrayLen, I::LocalGet(1), I::ArrayLen, I::I32Add, I::ArrayNewDefault(text), I::LocalTee(made)]);
            func.all([I::I32Const(0), I::LocalGet(0), I::I32Const(0), I::LocalGet(0), I::ArrayLen, copy.clone()]);
            func.all([I::LocalGet(made), I::LocalGet(0), I::ArrayLen, I::LocalGet(1), I::I32Const(0), I::LocalGet(1), I::ArrayLen, copy]);
            func.push(I::LocalGet(made));
        }
        Runtime::TextEqual => {
            let (length, i) = (func.new_local(ValType::I32), func.new_local(ValType::I32));
            func.all([I::LocalGet(0), I::ArrayLen, I::LocalTee(length), I::LocalGet(1), I::ArrayLen, I::I32Ne]);
            func.open(I::If(BlockType::Empty));
            func.all([I::I32Const(0), I::Return]);
            func.close();
            func.count(i, length, |func| {
                func.all([I::LocalGet(0), I::LocalGet(i), I::ArrayGet(text), I::LocalGet(1), I::LocalGet(i), I::ArrayGet(text), I::I32Ne]);
                func.open(I::If(BlockType::Empty));
                func.all([I::I32Const(0), I::Return]);
                func.close();
            });
            func.push(I::I32Const(1));
        }
        Runtime::Multiply => {
            let product = func.scratch(ValType::I64);
            let position = |func: &mut Func| func.push(I::LocalGet(2));
            func.all([I::LocalGet(0), I::LocalGet(1), I::I64Mul, I::LocalSet(product)]);
            // İkisi de 32 bite sığıyorsa taşamaz, çoğu çarpma buradan çıkar.
            func.all([
                I::LocalGet(0),
                I::I64Extend32S,
                I::LocalGet(0),
                I::I64Eq,
                I::LocalGet(1),
                I::I64Extend32S,
                I::LocalGet(1),
                I::I64Eq,
                I::I32And,
            ]);
            func.open(I::If(BlockType::Empty));
            func.all([I::LocalGet(product), I::Return]);
            func.close();
            func.all([I::LocalGet(0), I::I64Eqz]);
            func.open(I::If(BlockType::Empty));
            func.all([I::I64Const(0), I::Return]);
            func.close();
            // -1 ile en küçük sayının çarpımı sığmaz, geri bölme de bu durumda motoru durdurur.
            func.all([I::LocalGet(0), I::I64Const(-1), I::I64Eq]);
            func.open(I::If(BlockType::Empty));
            func.all([I::LocalGet(1), I::I64Const(i64::MIN), I::I64Eq]);
            func.fail_if(Fault::Overflow, position, [I::I64Const(0), I::I64Const(0)]);
            func.all([I::LocalGet(product), I::Return]);
            func.close();
            func.all([I::LocalGet(product), I::LocalGet(0), I::I64DivS, I::LocalGet(1), I::I64Ne]);
            func.fail_if(Fault::Overflow, position, [I::I64Const(0), I::I64Const(0)]);
            func.push(I::LocalGet(product));
        }
        Runtime::Divide => {
            let position = |func: &mut Func| func.push(I::LocalGet(2));
            func.all([I::LocalGet(1), I::I64Eqz]);
            func.fail_if(Fault::DivisionByZero, position, [I::I64Const(0), I::I64Const(0)]);
            func.all([I::LocalGet(0), I::I64Const(i64::MIN), I::I64Eq, I::LocalGet(1), I::I64Const(-1), I::I64Eq, I::I32And]);
            func.fail_if(Fault::Overflow, position, [I::I64Const(0), I::I64Const(0)]);
            func.all([I::LocalGet(0), I::LocalGet(1), I::I64DivS]);
        }
    }
    func.finish(ty)
}
