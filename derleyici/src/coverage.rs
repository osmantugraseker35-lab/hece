//! `seç` bütün durumları karşılıyor mu, hiç ulaşılmayan kol var mı?
//!
//! Yöntem: Maranget, "Warnings for pattern matching" (2007). Kalıplar bir tablodur; ilk sütunun her durumu için
//! tablo daraltılıp kalan sütunlara bakılır.

use std::rc::Rc;

use crate::hir::{Pattern, Program, Type};

/// Kolların hiçbirinin karşılamadığı bir değer örneği.
pub fn missing(program: &Program, ty: &Type, patterns: &[&Pattern]) -> Option<String> {
    let rows: Vec<Vec<&Pattern>> = patterns.iter().map(|pattern| vec![*pattern]).collect();
    find_missing(program, &rows, std::slice::from_ref(ty)).map(|mut row| row.remove(0))
}

/// `pattern`, öncekilerden sonra hâlâ bir değere denk gelebilir mi?
pub fn reachable(program: &Program, ty: &Type, before: &[&Pattern], pattern: &Pattern) -> bool {
    let rows: Vec<Vec<&Pattern>> = before.iter().map(|pattern| vec![*pattern]).collect();
    useful(program, &rows, &[pattern], std::slice::from_ref(ty))
}

/// İlk sütunda görülebilecek bir durum.
#[derive(Clone, PartialEq)]
enum Case {
    Variant(usize),
    Bool(bool),
    Int(i64),
    Text(Rc<str>),
}

fn case_of(pattern: &Pattern) -> Option<Case> {
    match pattern {
        Pattern::Any | Pattern::Bind(_) => None,
        Pattern::Int(value) => Some(Case::Int(*value)),
        Pattern::Bool(value) => Some(Case::Bool(*value)),
        Pattern::Text(value) => Some(Case::Text(value.clone())),
        Pattern::Variant(index, _) => Some(Case::Variant(*index)),
    }
}

/// Türün bütün durumları. Sayı ve metinde sonsuzdur.
fn all_cases(program: &Program, ty: &Type) -> Option<Vec<Case>> {
    match ty {
        Type::Bool => Some(vec![Case::Bool(true), Case::Bool(false)]),
        Type::Enum(id, _) => Some((0..program.enums[*id].variants.len()).map(Case::Variant).collect()),
        _ => None,
    }
}

fn field_types(program: &Program, ty: &Type, case: &Case) -> Vec<Type> {
    match (ty, case) {
        (Type::Enum(id, args), Case::Variant(index)) => {
            program.enums[*id].variants[*index].1.iter().map(|field| field.substitute(args)).collect()
        }
        _ => Vec::new(),
    }
}

/// İlk sütunu `case` olan satırlar; durumun alanları öne sütun olarak açılır.
fn specialize<'a>(rows: &[Vec<&'a Pattern>], case: &Case, fields: usize) -> Vec<Vec<&'a Pattern>> {
    rows.iter()
        .filter_map(|row| {
            let mut opened: Vec<&Pattern> = match (row[0], case_of(row[0])) {
                (_, None) => vec![&Pattern::Any; fields],
                (Pattern::Variant(_, inner), Some(found)) if found == *case => inner.iter().collect(),
                (_, Some(found)) if found == *case => Vec::new(),
                _ => return None,
            };
            opened.extend(&row[1..]);
            Some(opened)
        })
        .collect()
}

fn defaults<'a>(rows: &[Vec<&'a Pattern>]) -> Vec<Vec<&'a Pattern>> {
    rows.iter().filter(|row| case_of(row[0]).is_none()).map(|row| row[1..].to_vec()).collect()
}

fn seen_cases(rows: &[Vec<&Pattern>]) -> Vec<Case> {
    let mut seen = Vec::new();
    for case in rows.iter().filter_map(|row| case_of(row[0])) {
        if !seen.contains(&case) {
            seen.push(case);
        }
    }
    seen
}

fn find_missing(program: &Program, rows: &[Vec<&Pattern>], types: &[Type]) -> Option<Vec<String>> {
    let Some(ty) = types.first() else {
        return if rows.is_empty() { Some(Vec::new()) } else { None };
    };
    let seen = seen_cases(rows);
    let all = all_cases(program, ty);
    if let Some(all) = all.as_ref().filter(|all| all.iter().all(|case| seen.contains(case))) {
        return all.iter().find_map(|case| {
            let fields = field_types(program, ty, case);
            let columns: Vec<Type> = fields.iter().chain(&types[1..]).cloned().collect();
            let mut row = find_missing(program, &specialize(rows, case, fields.len()), &columns)?;
            let rest = row.split_off(fields.len());
            Some(std::iter::once(show(program, ty, case, &row)).chain(rest).collect())
        });
    }
    let rest = find_missing(program, &defaults(rows), &types[1..])?;
    let first = match all.and_then(|all| all.into_iter().find(|case| !seen.contains(case))) {
        Some(case) if !seen.is_empty() => {
            let fields = field_types(program, ty, &case).len();
            show(program, ty, &case, &vec!["_".to_string(); fields])
        }
        _ => "_".into(),
    };
    Some(std::iter::once(first).chain(rest).collect())
}

fn useful(program: &Program, rows: &[Vec<&Pattern>], row: &[&Pattern], types: &[Type]) -> bool {
    let Some(ty) = types.first() else {
        return rows.is_empty();
    };
    let narrowed = |case: &Case| {
        let fields = field_types(program, ty, case);
        let columns: Vec<Type> = fields.iter().chain(&types[1..]).cloned().collect();
        let row = specialize(&[row.to_vec()], case, fields.len());
        row.first().is_some_and(|row| useful(program, &specialize(rows, case, fields.len()), row, &columns))
    };
    if let Some(case) = case_of(row[0]) {
        return narrowed(&case);
    }
    let seen = seen_cases(rows);
    match all_cases(program, ty) {
        Some(all) if all.iter().all(|case| seen.contains(case)) => all.iter().any(narrowed),
        _ => useful(program, &defaults(rows), &row[1..], &types[1..]),
    }
}

fn show(program: &Program, ty: &Type, case: &Case, fields: &[String]) -> String {
    match (ty, case) {
        (Type::Enum(id, _), Case::Variant(index)) => {
            let name = &program.enums[*id].variants[*index].0;
            if fields.is_empty() { name.to_string() } else { format!("{name}({})", fields.join(", ")) }
        }
        (_, Case::Bool(value)) => if *value { "doğru" } else { "yanlış" }.into(),
        (_, Case::Int(value)) => value.to_string(),
        (_, Case::Text(value)) => format!("{value:?}"),
        _ => "_".into(),
    }
}
