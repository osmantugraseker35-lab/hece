//! Rastgele ama her zaman derlenmesi gereken programlar yazar.

use std::fmt::Write;

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T: ?Sized>(&mut self, items: &[&'a T]) -> &'a T {
        items[self.below(items.len())]
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Ty {
    Int,
    Float,
    Bool,
    Text,
    List(Box<Ty>),
    Option(Box<Ty>),
    Map(Box<Ty>),
    Point,
    Shape,
}

impl Ty {
    fn name(&self) -> String {
        match self {
            Ty::Int => "tam".into(),
            Ty::Float => "kesir".into(),
            Ty::Bool => "mantık".into(),
            Ty::Text => "metin".into(),
            Ty::List(item) => format!("[{}]", item.name()),
            Ty::Option(item) => format!("Seçenek<{}>", item.name()),
            Ty::Map(item) => format!("Sözlük<tam, {}>", item.name()),
            Ty::Point => "Konum".into(),
            Ty::Shape => "Şekil".into(),
        }
    }
}

struct Var {
    name: String,
    ty: Ty,
    mutable: bool,
}

struct Function {
    name: String,
    params: Vec<Ty>,
    result: Ty,
}

pub struct Generator {
    random: Random,
    out: String,
    indent: usize,
    vars: Vec<Var>,
    functions: Vec<Function>,
    names: usize,
    /// Açık döngü sayısı; adsız işlevin içinde sıfırlanır.
    loops: usize,
    result: Option<Ty>,
    /// İç içe döngülerin toplam işi küçük kalsın.
    budget: usize,
}

const TYPES: &str = "\
yapı Konum { x: tam, y: kesir, ad: metin }

çeşit Şekil {
  Boş
  Daire(kesir)
  Kutu(tam, metin)
  İkili(Konum, [tam])
  Kap(Seçenek<tam>)
}

işlev değiştir_ilk<T>(liste: [T], yeni: T) -> [T] {
  eğer liste.boş_mu() { dön [yeni, yeni] }
  liste[0] = yeni
  liste
}

işlev uygula<A, B>(x: A, f: (A) -> B) -> B { f(x) }

// Döngüde kendine eklenen metin katlanarak büyümesin.
işlev kısa(m: metin) -> metin { m.dilim(0, küçüğü(20, m.uzunluk())) }
";

pub fn program(seed: u64) -> String {
    let mut generator = Generator {
        random: Random::new(seed),
        out: TYPES.into(),
        indent: 0,
        vars: Vec::new(),
        functions: Vec::new(),
        names: 0,
        loops: 0,
        result: None,
        budget: 60,
    };
    for _ in 0..generator.random.below(4) {
        generator.function();
    }
    generator.budget = 90;
    for _ in 0..4 + generator.random.below(10) {
        generator.stmt(3);
    }
    let names: Vec<String> = generator.vars.iter().map(|var| var.name.clone()).collect();
    for name in names {
        generator.line(&format!("yaz(\"{name} = {{{name}}}\")"));
    }
    generator.out
}

impl Generator {
    fn line(&mut self, text: &str) {
        let _ = writeln!(self.out, "{:width$}{text}", "", width = self.indent * 2);
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.names += 1;
        format!("{prefix}{}", self.names)
    }

    fn ty(&mut self, depth: usize) -> Ty {
        match self.random.below(if depth == 0 { 4 } else { 11 }) {
            0 | 4 => Ty::Int,
            1 => Ty::Float,
            2 => Ty::Bool,
            3 => Ty::Text,
            5 | 6 => Ty::List(Box::new(self.ty(depth - 1))),
            7 => Ty::Option(Box::new(self.ty(depth - 1))),
            8 => Ty::Point,
            9 => Ty::Map(Box::new(self.ty(depth - 1))),
            _ => Ty::Shape,
        }
    }

    fn scoped(&mut self, body: impl FnOnce(&mut Self)) {
        let (vars, functions) = (self.vars.len(), self.functions.len());
        self.indent += 1;
        body(self);
        self.indent -= 1;
        self.vars.truncate(vars);
        self.functions.truncate(functions);
    }

    fn function(&mut self) {
        let name = self.fresh("f");
        let params: Vec<Ty> = (0..self.random.below(4)).map(|_| self.ty(2)).collect();
        let result = self.ty(2);
        let outer = std::mem::take(&mut self.vars);
        let list: Vec<String> = params.iter().enumerate().map(|(i, ty)| format!("p{i}: {}", ty.name())).collect();
        self.line(&format!("\nişlev {name}({}) -> {} {{", list.join(", "), result.name()));
        self.vars = params.iter().enumerate().map(|(i, ty)| Var { name: format!("p{i}"), ty: ty.clone(), mutable: false }).collect();
        self.result = Some(result.clone());
        self.scoped(|this| {
            for _ in 0..this.random.below(5) {
                this.stmt(2);
            }
            let value = this.expr(&result, 3);
            this.line(&value);
        });
        self.line("}");
        self.result = None;
        self.vars = outer;
        self.functions.push(Function { name, params, result });
    }

    fn stmts(&mut self, depth: usize) {
        self.scoped(|this| {
            for _ in 0..1 + this.random.below(3) {
                this.stmt(depth - 1);
            }
        });
    }

    fn stmt(&mut self, depth: usize) {
        if self.budget == 0 {
            return self.line("yaz(0)");
        }
        self.budget -= 1;
        match self.random.below(if depth == 0 { 8 } else { 19 }) {
            0..=2 => {
                let ty = self.ty(2);
                let value = self.expr(&ty, 3);
                let mutable = self.random.chance(60);
                let name = self.fresh("d");
                self.line(&format!("{} {name}: {} = {value}", if mutable { "değişken" } else { "sabit" }, ty.name()));
                self.vars.push(Var { name, ty, mutable });
            }
            3 | 4 => self.assign(),
            5 | 6 => self.mutate(),
            7 => {
                let ty = self.ty(2);
                let value = self.annotated(&ty, 3);
                self.line(&format!("yaz({value})"));
            }
            8..=10 => {
                let condition = self.expr(&Ty::Bool, 2);
                self.line(&format!("eğer {condition} {{"));
                self.stmts(depth);
                if self.random.chance(50) {
                    self.line("} değilse {");
                    self.stmts(depth);
                }
                self.line("}");
            }
            11 | 12 => {
                let name = self.fresh("i");
                let (from, count) = (self.random.below(7) as i64 - 3, self.random.below(5) as i64);
                let dots = self.random.pick(&["..", "..="]);
                self.line(&format!("her {name} içinde {from}{dots}{} {{", from + count));
                self.for_body(name, Ty::Int, depth);
            }
            13 => {
                // Gövdede uzayabilecek bir listede dolaşmak bitmeyebilir, kopyasında dolaşılır.
                let item = self.ty(1);
                let name = self.fresh("x");
                let list = self.fresh("l");
                let value = self.expr(&Ty::List(Box::new(item.clone())), 2);
                self.line(&format!("sabit {list}: [{}] = {value}", item.name()));
                self.line(&format!("her {name} içinde {list}.dilim(0, küçüğü(3, {list}.uzunluk())) {{"));
                self.for_body(name, item, depth);
            }
            14 => {
                let name = self.fresh("s");
                let count = self.random.below(5);
                self.line(&format!("değişken {name} = {count}"));
                self.line(&format!("sürece {name} > 0 {{"));
                self.indent += 1;
                self.line(&format!("{name} -= 1"));
                self.indent -= 1;
                self.loops += 1;
                self.stmts(depth);
                self.loops -= 1;
                self.line("}");
                self.vars.push(Var { name, ty: Ty::Int, mutable: false });
            }
            15 | 16 => self.counter(),
            17 => {
                let value = self.expr(&Ty::Shape, 2);
                self.line(&format!("seç {value} {{"));
                self.indent += 1;
                self.line("Daire(_) -> yaz(1)");
                self.line("Kutu(3, metni) -> yaz(metni)");
                self.line("Kutu(sayı, \"a\") -> yaz(sayı)");
                self.line("İkili(k, _) -> yaz(k)");
                self.line("Kap(Var(iç)) -> yaz(iç)");
                self.line("_ -> yaz(\"başka\")");
                self.indent -= 1;
                self.line("}");
            }
            _ => {
                let condition = self.expr(&Ty::Bool, 2);
                let exit = match (&self.result.clone(), self.loops) {
                    (_, 1..) if self.random.chance(70) => self.random.pick(&["kır", "atla"]).to_string(),
                    (Some(ty), _) => format!("dön {}", self.expr(ty, 2)),
                    (None, _) => "yaz(\"burada\")".into(),
                };
                self.line(&format!("eğer {condition} {{ {exit} }}"));
            }
        }
    }

    /// Yakaladığı değişkeni değiştiren işlev; değişken dışarıda da değişir.
    fn counter(&mut self) {
        let (count, name) = (self.fresh("d"), self.fresh("g"));
        let start = self.random.below(9);
        self.line(&format!("değişken {count} = {start}"));
        self.vars.push(Var { name: count.clone(), ty: Ty::Int, mutable: true });
        self.line(&format!("sabit {name} = (a: tam) -> {{"));
        let list = self.vars.iter().find(|var| matches!(&var.ty, Ty::List(item) if **item == Ty::Int)).map(|var| var.name.clone());
        self.scoped(|this| {
            if let Some(list) = list {
                this.line(&format!("eğer {list}.uzunluk() < 9 {{ {list}.ekle(a) }} değilse {{ {list}.çıkar() }}"));
            }
            this.vars.push(Var { name: "a".into(), ty: Ty::Int, mutable: false });
            this.line(&format!("{count} = ({count} + a % 100) % 1000"));
            let condition = this.expr(&Ty::Bool, 1);
            this.line(&format!("eğer {condition} {{ dön {count} * 2 }}"));
            this.line(&count);
        });
        self.line("}");
        self.functions.push(Function { name, params: vec![Ty::Int], result: Ty::Int });
    }

    fn for_body(&mut self, name: String, ty: Ty, depth: usize) {
        self.loops += 1;
        self.vars.push(Var { name, ty, mutable: false });
        self.stmts(depth);
        self.vars.pop();
        self.loops -= 1;
        self.line("}");
    }

    fn assign(&mut self) {
        let targets: Vec<usize> = (0..self.vars.len()).filter(|i| self.vars[*i].mutable).collect();
        if targets.is_empty() {
            return self.line("yaz(\"-\")");
        }
        let target = targets[self.random.below(targets.len())];
        let (name, ty) = (self.vars[target].name.clone(), self.vars[target].ty.clone());
        let mut value = self.expr(&ty, 3);
        if ty == Ty::Text {
            value = format!("kısa({value})");
        } else if self.loops > 0 && !matches!(ty, Ty::Int | Ty::Float | Ty::Bool) {
            value = self.literal(&ty);
        }
        let op = match ty {
            Ty::Int => self.random.pick(&["=", "+=", "-=", "*=", "/=", "%="]),
            Ty::Float => self.random.pick(&["=", "+=", "-=", "*=", "/="]),
            _ => "=",
        };
        self.line(&format!("{name} {op} {value}"));
    }

    fn mutate(&mut self) {
        if self.vars.is_empty() {
            return self.line("yaz(\"-\")");
        }
        let target = self.random.below(self.vars.len());
        let (name, ty) = (self.vars[target].name.clone(), self.vars[target].ty.clone());
        match ty {
            Ty::List(item) if self.random.chance(50) => {
                let value = self.simple(&item);
                self.line(&format!("{name}.ekle({value})"));
            }
            Ty::List(item) => {
                let value = self.simple(&item);
                let index = self.expr(&Ty::Int, 1);
                let op = if *item == Ty::Int { self.random.pick(&["=", "+=", "*="]) } else { "=" };
                let index = if self.random.chance(85) { format!("mutlak(({index}) % {name}.uzunluk())") } else { index };
                self.line(&format!("eğer {name}.uzunluk() > 0 {{ {name}[{index}] {op} {value} }}"));
            }
            Ty::Map(item) => {
                let key = self.random.below(12);
                let value = self.simple(&item);
                let add = self.random.chance(70);
                self.line(&if add { format!("{name}.koy({key}, {value})") } else { format!("yaz({name}.sil({key}))") });
            }
            Ty::Point => {
                let (field, ty) = [("x", Ty::Int), ("y", Ty::Float), ("ad", Ty::Text)][self.random.below(3)].clone();
                let value = self.simple(&ty);
                self.line(&format!("{name}.{field} {} {value}", if ty == Ty::Text { "=" } else { "+=" }));
            }
            _ => self.line(&format!("yaz({name})")),
        }
    }

    /// Küçük bir ifade; yazıldığı yeri değiştiren bir çağrı içerebilir.
    fn simple(&mut self, ty: &Ty) -> String {
        let value = self.expr(ty, 1);
        if *ty == Ty::Text { format!("kısa({value})") } else { value }
    }

    fn literal(&mut self, ty: &Ty) -> String {
        match ty {
            Ty::Int => match self.random.below(14) {
                0 => "9223372036854775807".into(),
                1 => "(-9223372036854775808)".into(),
                2 => "3_000_000_000".into(),
                n => (n as i64 - 6).to_string(),
            },
            Ty::Float => self.random.pick(&["0.0", "1.5", "-2.25", "1e300", "0.1", "3.0", "-0.0", "1234.5678"]).into(),
            Ty::Bool => self.random.pick(&["doğru", "yanlış"]).into(),
            Ty::Text => self
                .random
                .pick(&["\"\"", "\"a\"", "\"Çiçek\"", "\"ığdır\"", "\"İ I i ı\"", "\"x\\\"y\\n\"", "\"😀 z\"", "\"a,b,,c\""])
                .into(),
            Ty::List(_) => "[]".into(),
            Ty::Option(_) => "Yok".into(),
            Ty::Map(_) => "sözlük()".into(),
            Ty::Point => "Konum(ad: \"o\", x: 0, y: 0)".into(),
            Ty::Shape => "Boş".into(),
        }
    }

    fn lambda(&mut self, params: &[Ty], result: &Ty, depth: usize) -> String {
        let names: Vec<String> = params.iter().map(|_| self.fresh("a")).collect();
        let count = self.vars.len();
        for (name, ty) in names.iter().zip(params) {
            self.vars.push(Var { name: name.clone(), ty: ty.clone(), mutable: false });
        }
        let body = self.expr(result, depth);
        self.vars.truncate(count);
        if let [name] = &names[..] { format!("{name} -> {body}") } else { format!("({}) -> {body}", names.join(", ")) }
    }

    fn expr(&mut self, ty: &Ty, depth: usize) -> String {
        if self.random.chance(if depth == 0 { 80 } else { 30 }) {
            let known: Vec<&Var> = self.vars.iter().filter(|var| var.ty == *ty).collect();
            if !known.is_empty() {
                let at = self.random.below(known.len());
                return self.vars.iter().filter(|var| var.ty == *ty).nth(at).unwrap().name.clone();
            }
        }
        if depth == 0 {
            return self.literal(ty);
        }
        let depth = depth - 1;
        if self.random.chance(12) {
            let fitting: Vec<usize> = (0..self.functions.len()).filter(|i| self.functions[*i].result == *ty).collect();
            if !fitting.is_empty() {
                let function = fitting[self.random.below(fitting.len())];
                let (name, params) = (self.functions[function].name.clone(), self.functions[function].params.clone());
                let args: Vec<String> = params.iter().map(|param| self.expr(param, depth)).collect();
                return format!("{name}({})", args.join(", "));
            }
        }
        match self.random.below(9) {
            0 => {
                let (condition, a, b) = (self.expr(&Ty::Bool, depth), self.expr(ty, depth), self.expr(ty, depth));
                return format!("(eğer {condition} {{ {a} }} değilse {{ {b} }})");
            }
            1 => {
                let inner = self.ty(1);
                let value = self.annotated(&Ty::Option(Box::new(inner.clone())), depth);
                let name = self.fresh("v");
                self.vars.push(Var { name: name.clone(), ty: inner.clone(), mutable: false });
                let some = self.expr(ty, depth);
                self.vars.pop();
                let none = self.expr(ty, depth);
                return format!("(seç {value} {{ Var({name}) -> {some}, Yok -> {none} }})");
            }
            2 => {
                let from = self.ty(1);
                let (value, body) = (self.annotated(&from, depth), self.lambda(std::slice::from_ref(&from), ty, depth));
                return format!("uygula({value}, {body})");
            }
            _ => {}
        }
        match ty {
            Ty::Int => match self.random.below(9) {
                0..=4 => {
                    let op = self.random.pick(&["+", "-", "*", "/", "%", "+", "-"]);
                    format!("({} {op} {})", self.expr(ty, depth), self.expr(ty, depth))
                }
                5 => format!("({}).uzunluk()", self.expr(&Ty::Text, depth)),
                6 => format!("mutlak({})", self.expr(ty, depth)),
                7 => format!("(-({}))", self.expr(ty, depth)),
                _ => {
                    let list = self.annotated(&Ty::List(Box::new(Ty::Int)), depth);
                    format!("indirge({list}, 0, (t, x) -> (t + x) % 1000)")
                }
            },
            Ty::Float => match self.random.below(6) {
                0..=3 => {
                    let op = self.random.pick(&["+", "-", "*", "/"]);
                    format!("({} {op} {})", self.expr(ty, depth), self.expr(ty, depth))
                }
                4 => format!("kesir({})", self.expr(&Ty::Int, depth)),
                _ => format!("{}({})", self.random.pick(&["taban", "tavan", "karekök", "yuvarla"]), self.expr(ty, depth)),
            },
            Ty::Bool => match self.random.below(7) {
                0 | 1 => {
                    let of = [Ty::Int, Ty::Float, Ty::Text][self.random.below(3)].clone();
                    let op = self.random.pick(&["<", "<=", ">", ">=", "==", "!="]);
                    format!("({} {op} {})", self.expr(&of, depth), self.expr(&of, depth))
                }
                2 => {
                    let of = self.ty(2);
                    let op = self.random.pick(&["==", "!="]);
                    format!("({} {op} {})", self.annotated(&of, depth), self.expr(&of, depth))
                }
                3 => format!("(değil {})", self.expr(ty, depth)),
                4 => format!("({}).içerir({})", self.expr(&Ty::Text, depth), self.expr(&Ty::Text, 0)),
                _ => format!("({} {} {})", self.expr(ty, depth), self.random.pick(&["ve", "veya"]), self.expr(ty, depth)),
            },
            Ty::Text => match self.random.below(6) {
                0 | 1 => format!("({} + {})", self.expr(ty, depth), self.expr(ty, depth)),
                2 | 3 => {
                    let of = self.ty(2);
                    format!("\"<{{{}}}>\"", self.annotated(&of, depth))
                }
                4 => format!("({}).{}()", self.expr(ty, depth), self.random.pick(&["büyük_harf", "küçük_harf", "kırp"])),
                _ => format!("({}).böl(\",\").birleştir(\"-\")", self.expr(ty, depth)),
            },
            Ty::List(item) => match self.random.below(6) {
                0..=2 => {
                    let items: Vec<String> = (0..self.random.below(4)).map(|_| self.expr(item, depth)).collect();
                    format!("[{}]", items.join(", "))
                }
                3 => {
                    let from = self.ty(1);
                    let list = self.annotated(&Ty::List(Box::new(from.clone())), depth);
                    format!("({list}).eşle({})", self.lambda(&[from], item, depth))
                }
                4 => {
                    let list = self.annotated(ty, depth);
                    format!("({list}).süz({})", self.lambda(&[(**item).clone()], &Ty::Bool, depth))
                }
                _ if matches!(**item, Ty::Int | Ty::Float | Ty::Text) => {
                    format!("({}).sırala((a, b) -> a {} b)", self.annotated(ty, depth), self.random.pick(&["<", ">"]))
                }
                _ => format!("değiştir_ilk({}, {}).ters()", self.annotated(ty, depth), self.expr(item, depth)),
            },
            Ty::Option(item) => match self.random.below(3) {
                0 => "Yok".into(),
                1 => format!("({}).ilk()", self.annotated(&Ty::List(item.clone()), depth)),
                _ => format!("Var({})", self.expr(item, depth)),
            },
            Ty::Map(_) => "sözlük()".into(),
            Ty::Point => {
                let (x, y, name) = (self.expr(&Ty::Int, depth), self.expr(&Ty::Float, depth), self.expr(&Ty::Text, depth));
                if self.random.chance(50) {
                    format!("Konum(x: {x}, y: {y}, ad: {name})")
                } else {
                    format!("Konum(ad: {name}, x: {x}, y: {y})")
                }
            }
            Ty::Shape => match self.random.below(4) {
                0 => format!("Daire({})", self.expr(&Ty::Float, depth)),
                1 => format!("Kutu({}, {})", self.expr(&Ty::Int, depth), self.expr(&Ty::Text, depth)),
                2 => format!("İkili({}, {})", self.expr(&Ty::Point, depth), self.expr(&Ty::List(Box::new(Ty::Int)), depth)),
                _ => format!("Kap({})", self.expr(&Ty::Option(Box::new(Ty::Int)), depth)),
            },
        }
    }

    /// `[]` ya da `Yok` tek başına türünü belli etmez; türü yazılı adsız işlevden geçirilir.
    fn annotated(&mut self, ty: &Ty, depth: usize) -> String {
        let value = self.expr(ty, depth);
        if matches!(ty, Ty::Int | Ty::Float | Ty::Bool | Ty::Text | Ty::Point | Ty::Shape) {
            return value;
        }
        let name = self.fresh("k");
        format!("(({name}: {}) -> {name})({value})", ty.name())
    }
}
