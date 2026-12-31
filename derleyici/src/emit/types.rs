//! hece türlerinin WasmGC karşılıkları.

use std::collections::HashMap;

use wasm_encoder::*;

use super::is_unit;
use crate::hir::{Program, Type};

#[derive(Clone, PartialEq, Eq, Hash)]
enum Layout {
    /// Harf kodları dizisi.
    Text,
    /// Öğelerin durduğu dizi.
    Items(Type),
    /// Dolu öğe sayısı ve dizi. Dizi dolunca büyüğüyle değişir.
    List(Type),
    Struct(Type),
    /// Çeşidin ortak bölümü: durumun sırası.
    Enum(Type),
    Case(Type, usize),
    /// Bir işlev türünün kodu ve o koda işaret eden değer.
    Code(Type),
    Closure(Type),
    Cell(Type),
}

/// Bütün türler birbirini gösterebildiği için tek özyineli gruptadır.
pub struct Types {
    first: u32,
    entries: Vec<Option<SubType>>,
    names: Vec<String>,
    known: HashMap<Layout, u32>,
    signatures: HashMap<(Vec<ValType>, Option<ValType>), u32>,
}

pub fn reference(index: u32) -> ValType {
    ValType::Ref(RefType { nullable: true, heap_type: HeapType::Concrete(index) })
}

fn field(ty: ValType) -> FieldType {
    FieldType { element_type: StorageType::Val(ty), mutable: true }
}

fn composite(inner: CompositeInnerType) -> CompositeType {
    CompositeType { inner, shared: false, descriptor: None, describes: None }
}

fn final_type(inner: CompositeInnerType) -> SubType {
    SubType { is_final: true, supertype_idxs: Vec::new(), composite_type: composite(inner) }
}

fn structure(fields: Vec<FieldType>) -> CompositeInnerType {
    CompositeInnerType::Struct(StructType { fields: fields.into() })
}

impl Types {
    pub fn new(first: u32) -> Self {
        Types { first, entries: Vec::new(), names: Vec::new(), known: HashMap::new(), signatures: HashMap::new() }
    }

    pub fn finish(&mut self) -> (Vec<SubType>, Vec<String>) {
        (std::mem::take(&mut self.entries).into_iter().map(Option::unwrap).collect(), std::mem::take(&mut self.names))
    }

    /// Önce sıra ayrılır, içerik sonra dolar: tür kendini gösterebilir.
    fn reserve(&mut self, name: String) -> u32 {
        self.entries.push(None);
        self.names.push(name);
        self.first + self.entries.len() as u32 - 1
    }

    fn fill(&mut self, index: u32, ty: SubType) {
        self.entries[(index - self.first) as usize] = Some(ty);
    }

    fn layout(&mut self, layout: Layout, name: String, build: impl FnOnce(&mut Self, u32) -> SubType) -> u32 {
        if let Some(index) = self.known.get(&layout) {
            return *index;
        }
        let index = self.reserve(name);
        self.known.insert(layout, index);
        let ty = build(self, index);
        self.fill(index, ty);
        index
    }

    pub fn value(&mut self, program: &Program, ty: &Type) -> Option<ValType> {
        Some(match ty {
            _ if is_unit(ty) => return None,
            Type::Int => ValType::I64,
            Type::Float => ValType::F64,
            Type::Bool => ValType::I32,
            Type::Text => reference(self.text()),
            Type::List(item) => reference(self.list(program, item)),
            Type::Struct(..) => reference(self.structure(program, ty)),
            Type::Enum(..) => reference(self.enumeration(program, ty)),
            Type::Function(..) => reference(self.closure(program, ty)),
            _ => unreachable!("denetimden geçmemiş tür: {ty:?}"),
        })
    }

    pub fn text(&mut self) -> u32 {
        self.layout(Layout::Text, "metin".into(), |_, _| final_type(CompositeInnerType::Array(ArrayType(field(ValType::I32)))))
    }

    pub fn items(&mut self, program: &Program, item: &Type) -> u32 {
        self.layout(Layout::Items(item.clone()), "öğeler".into(), |types, _| {
            let element_type = match item {
                Type::Bool => StorageType::I8,
                _ => StorageType::Val(types.value(program, item).unwrap()),
            };
            final_type(CompositeInnerType::Array(ArrayType(FieldType { element_type, mutable: true })))
        })
    }

    pub fn list(&mut self, program: &Program, item: &Type) -> u32 {
        self.layout(Layout::List(item.clone()), "liste".into(), |types, _| {
            let items = types.items(program, item);
            final_type(structure(vec![field(ValType::I32), field(reference(items))]))
        })
    }

    pub fn structure(&mut self, program: &Program, ty: &Type) -> u32 {
        let Type::Struct(id, args) = ty else { unreachable!() };
        self.layout(Layout::Struct(ty.clone()), program.structs[*id].name.to_string(), |types, _| {
            let fields = program.structs[*id].fields.iter();
            let fields = fields.map(|(_, ty)| field(types.value(program, &ty.substitute(args)).unwrap())).collect();
            final_type(structure(fields))
        })
    }

    pub fn enumeration(&mut self, program: &Program, ty: &Type) -> u32 {
        let Type::Enum(id, _) = ty else { unreachable!() };
        self.layout(Layout::Enum(ty.clone()), program.enums[*id].name.to_string(), |_, _| SubType {
            is_final: false,
            supertype_idxs: Vec::new(),
            composite_type: composite(structure(vec![field(ValType::I32)])),
        })
    }

    pub fn case(&mut self, program: &Program, ty: &Type, variant: usize) -> u32 {
        let base = self.enumeration(program, ty);
        let Type::Enum(id, args) = ty else { unreachable!() };
        let (name, fields) = &program.enums[*id].variants[variant];
        self.layout(Layout::Case(ty.clone(), variant), name.to_string(), |types, _| {
            let mut all = vec![field(ValType::I32)];
            all.extend(fields.iter().map(|ty| field(types.value(program, &ty.substitute(args)).unwrap())));
            SubType { is_final: true, supertype_idxs: vec![base], composite_type: composite(structure(all)) }
        })
    }

    /// İşlev değerinin kodu: ilk değer işlev değerinin kendisidir, yakaladıklarını oradan okur.
    pub fn code(&mut self, program: &Program, ty: &Type) -> u32 {
        let Type::Function(params, result) = ty else { unreachable!() };
        self.layout(Layout::Code(ty.clone()), "kod".into(), |types, _| {
            let mut all = vec![reference(types.closure(program, ty))];
            all.extend(params.iter().map(|param| types.value(program, param).unwrap()));
            let result = types.value(program, result);
            final_type(CompositeInnerType::Func(FuncType::new(all, result)))
        })
    }

    pub fn closure(&mut self, program: &Program, ty: &Type) -> u32 {
        self.layout(Layout::Closure(ty.clone()), "işlev".into(), |types, _| {
            let code = types.code(program, ty);
            SubType { is_final: false, supertype_idxs: Vec::new(), composite_type: composite(structure(vec![field(reference(code))])) }
        })
    }

    /// Yakalananları da taşıyan işlev değeri. Her adsız işlevin kendininki vardır.
    pub fn environment(&mut self, program: &Program, ty: &Type, captures: &[ValType]) -> u32 {
        let base = self.closure(program, ty);
        let code = self.code(program, ty);
        let index = self.reserve("yakalananlar".into());
        let mut all = vec![field(reference(code))];
        all.extend(captures.iter().map(|capture| field(*capture)));
        self.fill(index, SubType { is_final: true, supertype_idxs: vec![base], composite_type: composite(structure(all)) });
        index
    }

    pub fn cell(&mut self, program: &Program, ty: &Type) -> u32 {
        self.layout(Layout::Cell(ty.clone()), "kutu".into(), |types, _| {
            let value = types.value(program, ty).unwrap();
            final_type(structure(vec![field(value)]))
        })
    }

    pub fn signature(&mut self, params: Vec<ValType>, result: Option<ValType>) -> u32 {
        let key = (params, result);
        if let Some(index) = self.signatures.get(&key) {
            return *index;
        }
        let index = self.reserve("imza".into());
        self.fill(index, final_type(CompositeInnerType::Func(FuncType::new(key.0.clone(), key.1))));
        self.signatures.insert(key, index);
        index
    }
}
