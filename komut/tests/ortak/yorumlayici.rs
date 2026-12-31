//! Denetlenmiş ağacı doğrudan yürüten yorumlayıcı.
//!
//! Üretilen WebAssembly'nin doğruluğu buna karşı denenir. Hızı önemsizdir, bilerek en düz yolla yazılmıştır: türe
//! göre ayrı kod üretmez, eşitlik ve metne çevirme gibi işleri değerin kendisine bakarak yapar.

use std::cell::RefCell;
use std::rc::Rc;

use calistirici::Failure;
use hece::diagnostic::{PRELUDE_START, Span};
use hece::emit::Fault;
use hece::hir::*;
use hece::number;

#[derive(Clone)]
pub enum Value {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Text(Rc<[char]>),
    List(Rc<RefCell<Vec<Value>>>),
    Struct(StructId, Rc<RefCell<Vec<Value>>>),
    Enum(EnumId, usize, Rc<[Value]>),
    Named(FunctionId),
    Lambda(Rc<Closure>),
}

pub struct Closure {
    lambda: Lambda,
    captured: Vec<(LocalId, Cell)>,
}

type Cell = Rc<RefCell<Value>>;

/// İfadenin yarıda kesilme nedeni.
enum Exit {
    Return(Value),
    Break,
    Continue,
    Failed(Failure),
}

type Eval<T> = Result<T, Exit>;

pub struct Interpreter<'p> {
    program: &'p Program,
    output: String,
    position: u32,
}

struct Frame {
    locals: Vec<Option<Cell>>,
}

pub fn interpret(program: &Program, main: FunctionId) -> (String, Option<Failure>) {
    let mut interpreter = Interpreter { program, output: String::new(), position: 0 };
    let failure = match interpreter.call(main, Vec::new()) {
        Err(Exit::Failed(failure)) => Some(failure),
        _ => None,
    };
    (interpreter.output, failure)
}

fn text(value: &str) -> Value {
    Value::Text(value.chars().collect())
}

impl Value {
    fn int(&self) -> i64 {
        if let Value::Int(value) = self { *value } else { panic!("tam değil") }
    }

    fn float(&self) -> f64 {
        if let Value::Float(value) = self { *value } else { panic!("kesir değil") }
    }

    fn bool(&self) -> bool {
        if let Value::Bool(value) = self { *value } else { panic!("mantık değil") }
    }

    fn chars(&self) -> Rc<[char]> {
        if let Value::Text(value) = self { value.clone() } else { panic!("metin değil") }
    }

    fn list(&self) -> Rc<RefCell<Vec<Value>>> {
        if let Value::List(value) = self { value.clone() } else { panic!("liste değil") }
    }
}

impl Interpreter<'_> {
    fn fail<T>(&self, fault: Fault, a: i64, b: i64, position: u32) -> Eval<T> {
        Err(Exit::Failed(Failure { message: fault.text(a, b, "", hece::message::Lang::Tr), position: Some(position) }))
    }

    fn at(&self, span: Span) -> u32 {
        if span.in_prelude() { self.position } else { span.start }
    }

    fn call(&mut self, id: FunctionId, args: Vec<Value>) -> Eval<Value> {
        let function = &self.program.functions[id];
        let Body::Code { locals, block } = &function.body else {
            return self.builtin(&function.name, args);
        };
        let mut frame = Frame { locals: vec![None; locals.len()] };
        for (i, arg) in args.into_iter().enumerate() {
            frame.locals[i] = Some(Rc::new(RefCell::new(arg)));
        }
        self.finish(block, &mut frame)
    }

    fn finish(&mut self, block: &Block, frame: &mut Frame) -> Eval<Value> {
        match self.block(block, frame) {
            Err(Exit::Return(value)) => Ok(value),
            other => other,
        }
    }

    fn call_value(&mut self, callee: &Value, args: Vec<Value>) -> Eval<Value> {
        match callee {
            Value::Named(id) => self.call(*id, args),
            Value::Lambda(closure) => {
                let mut frame = Frame { locals: Vec::new() };
                let mut set = |local: LocalId, cell: Cell| {
                    if frame.locals.len() <= local {
                        frame.locals.resize(local + 1, None);
                    }
                    frame.locals[local] = Some(cell);
                };
                closure.captured.iter().for_each(|(local, cell)| set(*local, cell.clone()));
                closure.lambda.params.iter().zip(args).for_each(|(local, arg)| set(*local, Rc::new(RefCell::new(arg))));
                self.finish(&closure.lambda.body, &mut frame)
            }
            _ => panic!("çağrılamaz"),
        }
    }

    fn set(&self, frame: &mut Frame, local: LocalId, value: Value) {
        if frame.locals.len() <= local {
            frame.locals.resize(local + 1, None);
        }
        frame.locals[local] = Some(Rc::new(RefCell::new(value)));
    }

    fn block(&mut self, block: &Block, frame: &mut Frame) -> Eval<Value> {
        for stmt in &block.stmts {
            self.stmt(stmt, frame)?;
        }
        block.value.as_ref().map_or(Ok(Value::Unit), |value| self.expr(value, frame))
    }

    /// Döngü gövdesi. `false`: döngü bitti.
    fn turn(&mut self, body: &Block, frame: &mut Frame) -> Eval<bool> {
        match self.block(body, frame) {
            Ok(_) | Err(Exit::Continue) => Ok(true),
            Err(Exit::Break) => Ok(false),
            Err(other) => Err(other),
        }
    }

    fn stmt(&mut self, stmt: &Stmt, frame: &mut Frame) -> Eval<()> {
        match stmt {
            Stmt::Let(local, value) => {
                let value = self.expr(value, frame)?;
                self.set(frame, *local, value);
            }
            Stmt::Assign { local, op, value, span } => {
                let cell = frame.locals[*local].clone().unwrap();
                let mut value = self.expr(value, frame)?;
                if let Some(op) = op {
                    let old = cell.borrow().clone();
                    value = self.arithmetic(*op, old, value, *span)?;
                }
                *cell.borrow_mut() = value;
            }
            Stmt::SetField { object, field, op, value, span } => {
                let Value::Struct(_, fields) = self.expr(object, frame)? else { panic!("yapı değil") };
                let mut value = self.expr(value, frame)?;
                if let Some(op) = op {
                    let old = fields.borrow()[*field].clone();
                    value = self.arithmetic(*op, old, value, *span)?;
                }
                fields.borrow_mut()[*field] = value;
            }
            Stmt::SetIndex { list, index, op, value, span } => {
                let list = self.expr(list, frame)?.list();
                let at = self.expr(index, frame)?.int();
                let mut value = self.expr(value, frame)?;
                let length = list.borrow().len();
                if at < 0 || at >= length as i64 {
                    return self.fail(Fault::OutOfBounds, at, length as i64, self.at(index.span));
                }
                if let Some(op) = op {
                    let old = list.borrow()[at as usize].clone();
                    value = self.arithmetic(*op, old, value, *span)?;
                }
                list.borrow_mut()[at as usize] = value;
            }
            Stmt::While { condition, body } => while self.expr(condition, frame)?.bool() && self.turn(body, frame)? {},
            Stmt::ForRange { local, from, to, inclusive, body } => {
                let (from, to) = (self.expr(from, frame)?.int(), self.expr(to, frame)?.int());
                let mut i = from;
                while i < to || (*inclusive && i == to) {
                    self.set(frame, *local, Value::Int(i));
                    if !self.turn(body, frame)? || i == to {
                        break;
                    }
                    i += 1;
                }
            }
            Stmt::ForEach { local, over, body } => {
                let over = self.expr(over, frame)?;
                let mut i = 0;
                loop {
                    let item = match &over {
                        Value::Text(chars) => chars.get(i).map(|c| Value::Text([*c].into())),
                        other => other.list().borrow().get(i).cloned(),
                    };
                    let Some(item) = item else { break };
                    self.set(frame, *local, item);
                    if !self.turn(body, frame)? {
                        break;
                    }
                    i += 1;
                }
            }
            Stmt::Return(value) => {
                let value = value.as_ref().map_or(Ok(Value::Unit), |value| self.expr(value, frame))?;
                return Err(Exit::Return(value));
            }
            Stmt::Break => return Err(Exit::Break),
            Stmt::Continue => return Err(Exit::Continue),
            Stmt::Expr(value) => {
                self.expr(value, frame)?;
            }
        }
        Ok(())
    }

    fn all(&mut self, exprs: &[Expr], frame: &mut Frame) -> Eval<Vec<Value>> {
        exprs.iter().map(|expr| self.expr(expr, frame)).collect()
    }

    fn expr(&mut self, expr: &Expr, frame: &mut Frame) -> Eval<Value> {
        Ok(match &expr.kind {
            ExprKind::Int(value) => Value::Int(*value),
            ExprKind::Float(value) => Value::Float(*value),
            ExprKind::Bool(value) => Value::Bool(*value),
            ExprKind::Text(value) => text(value),
            ExprKind::Concat(parts) => {
                let parts = self.all(parts, frame)?;
                Value::Text(parts.iter().flat_map(|part| part.chars().to_vec()).collect())
            }
            ExprKind::Local(local) => frame.locals[*local].as_ref().unwrap().borrow().clone(),
            ExprKind::List(items) => Value::List(Rc::new(RefCell::new(self.all(items, frame)?))),
            ExprKind::Not(value) => Value::Bool(!self.expr(value, frame)?.bool()),
            ExprKind::Negate(value) => match self.expr(value, frame)? {
                Value::Float(value) => Value::Float(-value),
                value => self.arithmetic(BinaryOp::Sub, Value::Int(0), value, expr.span)?,
            },
            ExprKind::Binary(op, left, right) => {
                let left = self.expr(left, frame)?;
                match op {
                    BinaryOp::And if !left.bool() => return Ok(Value::Bool(false)),
                    BinaryOp::Or if left.bool() => return Ok(Value::Bool(true)),
                    BinaryOp::And | BinaryOp::Or => return self.expr(right, frame),
                    _ => {}
                }
                let right = self.expr(right, frame)?;
                self.binary(*op, left, right, expr.span)?
            }
            ExprKind::Call { function, args, .. } => {
                let args = self.all(args, frame)?;
                if self.program.functions[*function].span.in_prelude() && !expr.span.in_prelude() {
                    self.position = expr.span.start;
                }
                self.call(*function, args)?
            }
            ExprKind::CallValue { callee, args } => {
                let callee = self.expr(callee, frame)?;
                let args = self.all(args, frame)?;
                self.call_value(&callee, args)?
            }
            ExprKind::Function { function, .. } => Value::Named(*function),
            ExprKind::Lambda(lambda) => {
                let captured = lambda.captures.iter().map(|local| (*local, frame.locals[*local].clone().unwrap())).collect();
                Value::Lambda(Rc::new(Closure { lambda: (**lambda).clone(), captured }))
            }
            ExprKind::Struct(values) => {
                let mut fields = vec![Value::Unit; values.len()];
                for (field, value) in values {
                    fields[*field] = self.expr(value, frame)?;
                }
                let Type::Struct(id, _) = expr.ty else { panic!("yapı türü değil") };
                Value::Struct(id, Rc::new(RefCell::new(fields)))
            }
            ExprKind::Variant { variant, args } => {
                let args = self.all(args, frame)?;
                let Type::Enum(id, _) = expr.ty else { panic!("çeşit türü değil") };
                Value::Enum(id, *variant, args.into())
            }
            ExprKind::Field { object, field } => {
                let Value::Struct(_, fields) = self.expr(object, frame)? else { panic!("yapı değil") };
                fields.borrow()[*field].clone()
            }
            ExprKind::Index { object, index } => {
                let object = self.expr(object, frame)?;
                let at = self.expr(index, frame)?.int();
                let (length, item) = match &object {
                    Value::Text(chars) => (chars.len(), chars.get(at as usize).map(|c| Value::Text([*c].into()))),
                    other => {
                        let list = other.list();
                        let list = list.borrow();
                        (list.len(), list.get(at as usize).cloned())
                    }
                };
                match item.filter(|_| at >= 0) {
                    Some(item) => item,
                    None => return self.fail(Fault::OutOfBounds, at, length as i64, self.at(index.span)),
                }
            }
            ExprKind::If { condition, then, otherwise } => match (self.expr(condition, frame)?.bool(), otherwise) {
                (true, _) => self.block(then, frame)?,
                (false, Some(otherwise)) => self.block(otherwise, frame)?,
                (false, None) => Value::Unit,
            },
            ExprKind::Match { value, arms } => {
                let value = self.expr(value, frame)?;
                for arm in arms {
                    if self.matches(&arm.pattern, &value, frame) {
                        return self.block(&arm.body, frame);
                    }
                }
                panic!("hiçbir kol uymadı, denetim bunu yakalamalıydı");
            }
            ExprKind::Error => panic!("hatalı ağaç"),
        })
    }

    fn matches(&self, pattern: &Pattern, value: &Value, frame: &mut Frame) -> bool {
        match (pattern, value) {
            (Pattern::Any, _) => true,
            (Pattern::Bind(local), value) => {
                self.set(frame, *local, value.clone());
                true
            }
            (Pattern::Int(a), Value::Int(b)) => a == b,
            (Pattern::Bool(a), Value::Bool(b)) => a == b,
            (Pattern::Text(a), Value::Text(b)) => a.chars().eq(b.iter().copied()),
            (Pattern::Variant(a, inner), Value::Enum(_, b, fields)) => {
                a == b && inner.iter().zip(fields.iter()).all(|(pattern, field)| self.matches(pattern, field, frame))
            }
            _ => panic!("kalıp ile değerin türü ayrı"),
        }
    }

    fn arithmetic(&self, op: BinaryOp, a: Value, b: Value, span: Span) -> Eval<Value> {
        let (a, b) = match (a, b) {
            (Value::Int(a), Value::Int(b)) => (a, b),
            (Value::Float(a), Value::Float(b)) => {
                return Ok(Value::Float(match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    _ => a / b,
                }));
            }
            (a, b) => return Ok(Value::Text(a.chars().iter().chain(b.chars().iter()).copied().collect())),
        };
        if b == 0 && matches!(op, BinaryOp::Div | BinaryOp::Rem) {
            return self.fail(Fault::DivisionByZero, 0, 0, self.at(span));
        }
        let result = match op {
            BinaryOp::Add => a.checked_add(b),
            BinaryOp::Sub => a.checked_sub(b),
            BinaryOp::Mul => a.checked_mul(b),
            BinaryOp::Div => a.checked_div(b),
            _ => Some(a.wrapping_rem(b)),
        };
        result.map_or_else(|| self.fail(Fault::Overflow, 0, 0, self.at(span)), |value| Ok(Value::Int(value)))
    }

    fn binary(&mut self, op: BinaryOp, a: Value, b: Value, span: Span) -> Eval<Value> {
        use BinaryOp::*;
        Ok(Value::Bool(match op {
            Equal => self.equal(&a, &b),
            NotEqual => !self.equal(&a, &b),
            Less | LessEqual | Greater | GreaterEqual => {
                let order = match (&a, &b) {
                    (Value::Int(a), Value::Int(b)) => a.partial_cmp(b),
                    (Value::Float(a), Value::Float(b)) => a.partial_cmp(b),
                    _ => Some(alphabetical(&a.chars(), &b.chars())),
                };
                match op {
                    Less => order.is_some_and(|order| order.is_lt()),
                    LessEqual => order.is_some_and(|order| order.is_le()),
                    Greater => order.is_some_and(|order| order.is_gt()),
                    _ => order.is_some_and(|order| order.is_ge()),
                }
            }
            _ => return self.arithmetic(op, a, b, span),
        }))
    }

    fn equal(&self, a: &Value, b: &Value) -> bool {
        let all = |xs: &[Value], ys: &[Value]| xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.equal(x, y));
        match (a, b) {
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::List(a), Value::List(b)) => all(&a.borrow(), &b.borrow()),
            (Value::Struct(id, a), Value::Struct(_, b)) if self.program.map == Some(*id) => {
                let (a, b) = (entries(&a.borrow()), entries(&b.borrow()));
                a.len() == b.len() && a.iter().all(|(k, v)| b.iter().any(|(l, w)| self.equal(k, l) && self.equal(v, w)))
            }
            (Value::Struct(_, a), Value::Struct(_, b)) => all(&a.borrow(), &b.borrow()),
            (Value::Enum(_, a, xs), Value::Enum(_, b, ys)) => a == b && all(xs, ys),
            _ => panic!("karşılaştırılamaz"),
        }
    }

    fn show(&self, value: &Value) -> String {
        let all = |values: &[Value]| values.iter().map(|value| self.show(value)).collect::<Vec<_>>().join(", ");
        match value {
            Value::Unit => panic!("değer yok"),
            Value::Int(value) => value.to_string(),
            Value::Float(value) => number::show(*value),
            Value::Bool(value) => if *value { "doğru" } else { "yanlış" }.into(),
            Value::Text(chars) => {
                let mut out = String::from("\"");
                for c in chars.iter() {
                    match c {
                        '"' | '\\' => out.extend(['\\', *c]),
                        '\n' => out.push_str("\\n"),
                        c => out.push(*c),
                    }
                }
                out + "\""
            }
            Value::List(items) => format!("[{}]", all(&items.borrow())),
            Value::Struct(id, fields) if self.program.map == Some(*id) => {
                let entries = entries(&fields.borrow());
                let entries: Vec<String> = entries.iter().map(|(k, v)| format!("{}: {}", self.show(k), self.show(v))).collect();
                format!("Sözlük({})", entries.join(", "))
            }
            Value::Struct(id, fields) => {
                let item = &self.program.structs[*id];
                let fields = fields.borrow();
                let fields: Vec<String> =
                    item.fields.iter().zip(fields.iter()).map(|((name, _), value)| format!("{name}: {}", self.show(value))).collect();
                format!("{}({})", item.name, fields.join(", "))
            }
            Value::Enum(id, variant, fields) => {
                let name = &self.program.enums[*id].variants[*variant].0;
                if fields.is_empty() { name.to_string() } else { format!("{name}({})", all(fields)) }
            }
            Value::Named(_) | Value::Lambda(_) => "<işlev>".into(),
        }
    }

    fn builtin(&mut self, name: &str, args: Vec<Value>) -> Eval<Value> {
        let here = self.position;
        let index = |value: &Value| value.int() as usize;
        Ok(match (name, &args[..]) {
            ("_yaz", [value]) => {
                self.output.extend(value.chars().iter());
                self.output.push('\n');
                Value::Unit
            }
            ("dur", [message]) => {
                return Err(Exit::Failed(Failure { message: message.chars().iter().collect(), position: Some(here) }));
            }
            ("metin", [Value::Text(value)]) => Value::Text(value.clone()),
            ("metin" | "_iç_metin", [value]) => text(&self.show(value)),
            ("_kesir_metni", [value]) => text(&number::show(value.float())),
            ("_kesire", [value]) => Value::Float(number::read(&value.chars().iter().collect::<String>())),
            // Özetin değeri görünmez, yalnızca eşitlerin aynı olması gerekir.
            ("özet", [value]) => {
                Value::Int(self.show(value).replace("-0.0", "0.0").bytes().fold(7, |h, b| (h * 31 + b as i64) % 1_000_003))
            }
            ("_karıştır", [a, b]) => Value::Int((a.int() % 1_000_003 * 31 + b.int() % 1_000_003) % 1_000_003),
            ("kesir", [value]) => Value::Float(value.int() as f64),
            ("tam", [value]) => {
                let value = value.float();
                if !(-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&value) {
                    return self.fail(Fault::FloatToInt, 0, 0, here);
                }
                Value::Int(value as i64)
            }
            ("karekök", [value]) => Value::Float(value.float().sqrt()),
            ("taban", [value]) => Value::Float(value.float().floor()),
            ("tavan", [value]) => Value::Float(value.float().ceil()),
            ("uzunluk", [Value::Text(value)]) => Value::Int(value.len() as i64),
            ("uzunluk", [value]) => Value::Int(value.list().borrow().len() as i64),
            ("ekle", [list, value]) => {
                list.list().borrow_mut().push(value.clone());
                Value::Unit
            }
            ("çıkar", [list]) => match list.list().borrow_mut().pop() {
                Some(value) => value,
                None => return self.fail(Fault::EmptyList, 0, 0, here),
            },
            ("liste", [count, value]) => {
                if count.int() < 0 {
                    return self.fail(Fault::NegativeSize, count.int(), 0, here);
                }
                Value::List(Rc::new(RefCell::new(vec![value.clone(); index(count)])))
            }
            ("dilim", [value, from, to]) => {
                let length = if let Value::Text(chars) = value { chars.len() } else { value.list().borrow().len() } as i64;
                let (from, to) = (from.int(), to.int());
                if from as u64 > to as u64 {
                    return self.fail(Fault::BadRange, from, to, here);
                }
                if to > length || to < 0 {
                    return self.fail(Fault::RangeTooLong, to, length, here);
                }
                let range = from as usize..to as usize;
                match value {
                    Value::Text(chars) => Value::Text(chars[range].into()),
                    _ => Value::List(Rc::new(RefCell::new(value.list().borrow()[range].to_vec()))),
                }
            }
            ("_kod", [value, at]) => Value::Int(value.chars()[index(at)] as i64),
            ("kodlar", [value]) => Value::List(Rc::new(RefCell::new(value.chars().iter().map(|c| Value::Int(*c as i64)).collect()))),
            ("kodlardan", [codes]) => {
                let mut chars = Vec::new();
                for code in codes.list().borrow().iter() {
                    match u32::try_from(code.int()).ok().and_then(char::from_u32) {
                        Some(c) => chars.push(c),
                        None => return self.fail(Fault::NotACharacter, code.int(), 0, here),
                    }
                }
                Value::Text(chars.into())
            }
            _ => panic!("yorumlayıcıda olmayan yerleşik: {name}"),
        })
    }
}

/// Sözlüğün iç alanlarından canlı girdiler, eklenme sırasıyla.
fn entries(fields: &[Value]) -> Vec<(Value, Value)> {
    let (keys, values, live) = (fields[0].list(), fields[1].list(), fields[3].list());
    let (keys, values, live) = (keys.borrow(), values.borrow(), live.borrow());
    (0..keys.len()).filter(|i| live[*i].bool()).map(|i| (keys[i].clone(), values[i].clone())).collect()
}

/// Hazır işlevlerdekinden bağımsız yazılmış alfabe sırası.
fn alphabetical(a: &[char], b: &[char]) -> std::cmp::Ordering {
    let key = |c: &char| {
        let lower = match c {
            'I' => 'ı',
            'İ' => 'i',
            c => c.to_lowercase().next().unwrap(),
        };
        match lower {
            'ç' => ('c', 1),
            'ğ' => ('g', 1),
            'ı' => ('h', 1),
            'ö' => ('o', 1),
            'ş' => ('s', 1),
            'ü' => ('u', 1),
            c => (c, 0),
        }
    };
    a.iter().map(key).cmp(b.iter().map(key)).then_with(|| a.cmp(b))
}

pub fn is_prelude(position: u32) -> bool {
    position >= PRELUDE_START
}
