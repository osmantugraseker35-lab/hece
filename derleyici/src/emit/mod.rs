//! WebAssembly üretimi.
//!
//! Tür parametreli işlevler kullanıldıkları her tür için ayrı ayrı üretilir. Listeler, yapılar, metinler ve adsız
//! işlevler WasmGC nesneleridir, belleği tarayıcının ya da wasmtime'ın çöp toplayıcısı yönetir.

mod builtin;
mod derive;
mod function;
mod types;

use std::collections::HashMap;
use std::rc::Rc;

use wasm_encoder::*;

use crate::hir::{Body, FunctionId, Lambda, LocalId, Program, Type};
use types::Types;

/// Çalışırken çıkabilecek hatalar. Sayı, `hata` içe aktarımının ilk değeridir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Fault {
    /// İki değer: istenen yer ve uzunluk.
    OutOfBounds = 1,
    DivisionByZero = 2,
    Overflow = 3,
    EmptyList = 4,
    /// İleti bellektedir, ilk değer uzunluğudur.
    Stop = 5,
    FloatToInt = 6,
    NegativeSize = 7,
    NotACharacter = 8,
    /// İki değer: baş ve son.
    BadRange = 9,
    /// İki değer: son ve uzunluk.
    RangeTooLong = 10,
}

impl Fault {
    pub fn from_code(code: i32) -> Option<Fault> {
        use Fault::*;
        [OutOfBounds, DivisionByZero, Overflow, EmptyList, Stop, FloatToInt, NegativeSize, NotACharacter, BadRange, RangeTooLong]
            .into_iter()
            .find(|fault| *fault as i32 == code)
    }

    /// `message`: `Stop` için bellekten okunan ileti.
    pub fn text(self, a: i64, b: i64, message: &str) -> String {
        match self {
            Fault::OutOfBounds if b == 0 => format!("{a}. öğe istendi ama içi boş."),
            Fault::OutOfBounds => format!("{a}. öğe istendi, geçerli yerler 0 ile {} arası.", b - 1),
            Fault::DivisionByZero => "Sıfıra bölme.".into(),
            Fault::Overflow => "Sonuç `tam` türüne sığmadı.".into(),
            Fault::EmptyList => "Boş listeden öğe çıkarılamaz.".into(),
            Fault::Stop => message.into(),
            Fault::FloatToInt => "Bu kesir `tam` türüne çevrilemez.".into(),
            Fault::NegativeSize => format!("{a} uzunluğunda liste olmaz."),
            Fault::NotACharacter => format!("{a} bir harf kodu değil."),
            Fault::BadRange => format!("{a} ile {b} arası kesilemez, baş sıfırdan küçük ya da sondan büyük olamaz."),
            Fault::RangeTooLong => format!("{a}. yere kadar istendi, uzunluk {b}."),
        }
    }
}

/// Dışarıdan alınan işlevler. Metinler bellekte, harf başına 4 bayt.
pub const IMPORTS: &[(&str, &[ValType], &[ValType])] = &[
    ("yaz", &[ValType::I32], &[]),
    ("oku", &[], &[ValType::I32]),
    ("hata", &[ValType::I32, ValType::I32, ValType::I64, ValType::I64], &[]),
    ("kesir_metni", &[ValType::F64], &[ValType::I32]),
    ("metin_kesri", &[ValType::I32], &[ValType::F64]),
    ("rastgele", &[], &[ValType::F64]),
    ("zaman", &[], &[ValType::F64]),
    ("sin", &[ValType::F64], &[ValType::F64]),
    ("cos", &[ValType::F64], &[ValType::F64]),
    ("ln", &[ValType::F64], &[ValType::F64]),
    ("us", &[ValType::F64, ValType::F64], &[ValType::F64]),
];

fn import(name: &str) -> u32 {
    IMPORTS.iter().position(|(import, ..)| *import == name).unwrap() as u32
}

/// `konum` global'i: hazır işlevlerin içinde çıkan hata, onu çağıran satırda gösterilsin diye.
const POSITION: u32 = 0;

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Function(FunctionId, Rc<[Type]>),
    /// Adlı işlevi değer olarak kullanınca araya giren sarmalayıcı.
    Thunk(FunctionId, Rc<[Type]>),
    Equal(Type),
    Hash(Type),
    Text(Type),
    Runtime(Runtime),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Runtime {
    /// Metni belleğe yazar, uzunluğunu verir.
    TextOut,
    TextIn,
    Concat,
    TextEqual,
    Multiply,
    Divide,
}

struct LambdaWork {
    lambda: Lambda,
    args: Rc<[Type]>,
    locals: Rc<[crate::hir::Local]>,
    /// Yakalananları taşıyan yapının sırası.
    env: u32,
    ty: Type,
}

enum Work {
    Key(Key),
    Lambda(Box<LambdaWork>),
}

struct Compiled {
    ty: u32,
    body: Function,
    locals: Vec<(u32, String)>,
}

struct Emitter<'a> {
    program: &'a Program,
    types: Types,
    indices: HashMap<Key, u32>,
    /// Sıra, işlevin (içe aktarılanlardan sonraki) numarasıdır.
    queue: Vec<Work>,
    names: Vec<String>,
    /// Değer olarak kullanılan işlevler önceden bildirilmelidir.
    referenced: Vec<u32>,
    literals: HashMap<Rc<str>, u32>,
    literal_order: Vec<Rc<str>>,
}

pub fn emit(program: &Program, main: FunctionId) -> Vec<u8> {
    let mut emitter = Emitter {
        program,
        types: Types::new(IMPORTS.len() as u32),
        indices: HashMap::new(),
        queue: Vec::new(),
        names: Vec::new(),
        referenced: Vec::new(),
        literals: HashMap::new(),
        literal_order: Vec::new(),
    };
    emitter.function(Key::Function(main, [].into()));
    let mut compiled = Vec::new();
    while compiled.len() < emitter.queue.len() {
        let work = std::mem::replace(&mut emitter.queue[compiled.len()], Work::Key(Key::Runtime(Runtime::TextIn)));
        compiled.push(match work {
            Work::Key(key) => emitter.compile(key),
            Work::Lambda(work) => function::lambda(&mut emitter, *work),
        });
    }
    let start = emitter.start_function();
    emitter.module(compiled, start)
}

impl Emitter<'_> {
    fn enqueue(&mut self, work: Work, name: String) -> u32 {
        self.queue.push(work);
        self.names.push(name);
        (IMPORTS.len() + self.queue.len()) as u32 - 1
    }

    fn function(&mut self, key: Key) -> u32 {
        if let Some(index) = self.indices.get(&key) {
            return *index;
        }
        let name = self.key_name(&key);
        let index = self.enqueue(Work::Key(key.clone()), name);
        self.indices.insert(key, index);
        index
    }

    fn runtime(&mut self, runtime: Runtime) -> u32 {
        self.function(Key::Runtime(runtime))
    }

    /// Derleyicinin kullandığı hazır işlev, örneğin `_liste_metni`.
    fn helper(&mut self, name: &str, args: &[Type]) -> u32 {
        self.function(Key::Function(self.program.helpers[name], args.into()))
    }

    fn reference(&mut self, function: u32) {
        if !self.referenced.contains(&function) {
            self.referenced.push(function);
        }
    }

    fn key_name(&self, key: &Key) -> String {
        match key {
            Key::Function(id, args) if args.is_empty() => self.program.functions[*id].name.to_string(),
            Key::Function(id, args) => format!("{}{}", self.program.functions[*id].name, self.show_args(args)),
            Key::Thunk(id, args) => format!("{}{} değeri", self.program.functions[*id].name, self.show_args(args)),
            Key::Equal(ty) => format!("{} eşit", self.show(ty)),
            Key::Hash(ty) => format!("{} özeti", self.show(ty)),
            Key::Text(ty) => format!("{} metni", self.show(ty)),
            Key::Runtime(runtime) => match runtime {
                Runtime::TextOut => "belleğe",
                Runtime::TextIn => "bellekten",
                Runtime::Concat => "ekle",
                Runtime::TextEqual => "metin eşit",
                Runtime::Multiply => "çarp",
                Runtime::Divide => "böl",
            }
            .into(),
        }
    }

    fn show_args(&self, args: &[Type]) -> String {
        if args.is_empty() { String::new() } else { format!("<{}>", args.iter().map(|arg| self.show(arg)).collect::<Vec<_>>().join(", ")) }
    }

    fn show(&self, ty: &Type) -> String {
        match ty {
            Type::Int => "tam".into(),
            Type::Float => "kesir".into(),
            Type::Bool => "mantık".into(),
            Type::Text => "metin".into(),
            Type::List(item) => format!("[{}]", self.show(item)),
            Type::Struct(id, args) => format!("{}{}", self.program.structs[*id].name, self.show_args(args)),
            Type::Enum(id, args) => format!("{}{}", self.program.enums[*id].name, self.show_args(args)),
            Type::Function(params, result) => {
                format!("({}) -> {}", params.iter().map(|param| self.show(param)).collect::<Vec<_>>().join(", "), self.show(result))
            }
            _ => "hiç".into(),
        }
    }

    fn compile(&mut self, key: Key) -> Compiled {
        match key {
            Key::Function(id, args) => match &self.program.functions[id].body {
                Body::Builtin => builtin::compile(self, id, args),
                Body::Code { locals, block } => {
                    let signature = &self.program.functions[id];
                    function::named(self, signature.params.len(), &signature.result, locals, block, args)
                }
            },
            Key::Thunk(id, args) => builtin::thunk(self, id, args),
            Key::Equal(ty) => derive::equal(self, &ty),
            Key::Hash(ty) => derive::hash(self, &ty),
            Key::Text(ty) => derive::text(self, &ty),
            Key::Runtime(runtime) => builtin::runtime(self, runtime),
        }
    }

    /// Metin değişmezinin tutulduğu global. Hepsi program başlarken bir kez kurulur.
    fn literal(&mut self, text: &Rc<str>) -> u32 {
        if let Some(global) = self.literals.get(text) {
            return *global;
        }
        let global = POSITION + 1 + self.literal_order.len() as u32;
        self.literals.insert(text.clone(), global);
        self.literal_order.push(text.clone());
        global
    }

    fn start_function(&mut self) -> Function {
        let text = self.types.text();
        let mut start = Function::new([]);
        let mut offset = 0;
        for (i, literal) in self.literal_order.iter().enumerate() {
            let length = literal.chars().count() as i32;
            start.instruction(&Instruction::I32Const(offset));
            start.instruction(&Instruction::I32Const(length));
            start.instruction(&Instruction::ArrayNewData { array_type_index: text, array_data_index: 0 });
            start.instruction(&Instruction::GlobalSet(POSITION + 1 + i as u32));
            offset += length * 4;
        }
        start.instruction(&Instruction::Call(IMPORTS.len() as u32));
        start.instruction(&Instruction::End);
        start
    }

    fn module(mut self, compiled: Vec<Compiled>, start: Function) -> Vec<u8> {
        let text = self.types.text();
        let mut types = TypeSection::new();
        for (_, params, results) in IMPORTS {
            types.ty().function(params.iter().copied(), results.iter().copied());
        }
        let (subtypes, type_names) = self.types.finish();
        types.ty().rec(subtypes);
        // Başlangıç işlevinin türü özyineli gruptan sonra gelir.
        let start_type = IMPORTS.len() as u32 + type_names.len() as u32;
        types.ty().function([], []);

        let mut imports = ImportSection::new();
        for (i, (name, ..)) in IMPORTS.iter().enumerate() {
            imports.import("hece", name, EntityType::Function(i as u32));
        }
        let mut functions = FunctionSection::new();
        let mut code = CodeSection::new();
        let mut local_names = IndirectNameMap::new();
        for (i, function) in compiled.iter().enumerate() {
            functions.function(function.ty);
            code.function(&function.body);
            let mut names = NameMap::new();
            for (index, name) in &function.locals {
                names.append(*index, name);
            }
            local_names.append((IMPORTS.len() + i) as u32, &names);
        }
        functions.function(start_type);
        code.function(&start);
        let start_index = (IMPORTS.len() + compiled.len()) as u32;

        let mut memories = MemorySection::new();
        memories.memory(MemoryType { minimum: 1, maximum: None, memory64: false, shared: false, page_size_log2: None });
        let mut globals = GlobalSection::new();
        globals.global(GlobalType { val_type: ValType::I32, mutable: true, shared: false }, &ConstExpr::i32_const(0));
        for _ in &self.literal_order {
            let val_type = types::reference(text);
            globals.global(GlobalType { val_type, mutable: true, shared: false }, &ConstExpr::ref_null(HeapType::Concrete(text)));
        }
        let mut exports = ExportSection::new();
        exports.export("bellek", ExportKind::Memory, 0);
        exports.export("basla", ExportKind::Func, start_index);
        let mut elements = ElementSection::new();
        elements.declared(Elements::Functions(self.referenced.as_slice().into()));
        let bytes: Vec<u8> = self.literal_order.iter().flat_map(|text| text.chars()).flat_map(|c| (c as u32).to_le_bytes()).collect();
        let mut data = DataSection::new();
        data.passive(bytes);

        let mut names = NameSection::new();
        let mut function_names = NameMap::new();
        for (i, (name, ..)) in IMPORTS.iter().enumerate() {
            function_names.append(i as u32, &format!("dış.{name}"));
        }
        for (i, name) in self.names.iter().enumerate() {
            function_names.append((IMPORTS.len() + i) as u32, name);
        }
        function_names.append(start_index, "başla");
        names.functions(&function_names);
        names.locals(&local_names);
        let mut type_map = NameMap::new();
        for (i, name) in type_names.iter().enumerate() {
            type_map.append((IMPORTS.len() + i) as u32, name);
        }
        names.types(&type_map);

        let mut module = Module::new();
        module.section(&types).section(&imports).section(&functions).section(&memories).section(&globals).section(&exports);
        module.section(&elements).section(&DataCountSection { count: 1 }).section(&code).section(&data).section(&names);
        module.finish()
    }

    /// Tür değeri taşımıyorsa `None`.
    fn value(&mut self, ty: &Type) -> Option<ValType> {
        self.types.value(self.program, ty)
    }
}

fn is_unit(ty: &Type) -> bool {
    matches!(ty, Type::Unit | Type::Never)
}

/// Bir işlevin gövdesini üretirken yerel değişkenin nerede durduğu.
#[derive(Clone, Copy)]
struct Slot {
    index: u32,
    /// Kutudaysa kutunun türü.
    cell: Option<u32>,
}

type Slots = HashMap<LocalId, Slot>;
