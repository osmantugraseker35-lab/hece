//! Yanlış programların iletileri. Her satır: kaynak, sonra beklenen `satır:sütun ileti`ler.

use hece::diagnostic::position;
use hece::message::{Code, Lang};

fn errors(source: &str) -> Vec<String> {
    match hece::analyze(source) {
        Ok(_) => Vec::new(),
        Err(errors) => errors
            .iter()
            .map(|error| {
                assert!(!error.span.in_prelude(), "hata hazır işlevlerde çıktı: {error:?}");
                let (line, column) = position(source, error.span.start);
                let hint = error.hint.as_ref().map(|hint| format!(" | {}", hint.text(Lang::Tr))).unwrap_or_default();
                format!("{line}:{column} {}{hint}", error.message.text(Lang::Tr))
            })
            .collect(),
    }
}

#[track_caller]
fn check(source: &str, expected: &[&str]) {
    assert_eq!(errors(source), expected, "\n{source}");
}

#[test]
fn hazir_islevler_hatasiz() {
    check("", &[]);
}

#[test]
fn anahtar_sozcukler() {
    check("if x > 3 {\n  yaz(1)\n}", &["1:1 `if` burada anlaşılmadı. | `eğer` mi demek istedin?"]);
    check("degisken x = 3", &["1:1 `degisken` burada anlaşılmadı. | `değişken` mi demek istedin?"]);
    check("yaz 3", &["1:5 Satır sonu bekleniyordu. | İşlev parantezle çağrılır: yaz(...)"]);
    check("sabit x = 1;", &["1:12 `;` burada kullanılamaz. | Deyimler satır sonuyla biter, `;` gerekmez."]);
}

#[test]
fn kapanmayanlar() {
    check("yaz(\"a\"\nyaz(1)", &["1:4 Bu ayraç kapanmamış, `)` eksik."]);
    check("yaz(\"a)\nyaz(1)", &["1:5 Metin kapanmamış, sonuna \" koy."]);
    check("yaz(\"{1\")", &["1:6 Metnin içindeki `{` kapanmamış. | Ayracın kendisini yazmak için \\{ kullan."]);
    check("eğer doğru {\n  yaz(1)", &["1:12 Bu `{` kapanmamış."]);
}

#[test]
fn bir_calistirmada_birden_cok_hata() {
    check("sabit 5 = 3\nyaz(1)\nsabit = 4", &["1:7 Değişken adı bekleniyordu, sayı geldi.", "3:7 Değişken adı bekleniyordu, `=` geldi."]);
    check("yaz(a)\nyaz(b)", &["1:5 `a` tanımlı değil.", "2:5 `b` tanımlı değil."]);
}

#[test]
fn adlar() {
    check("yaz(uzunlk(\"a\"))", &["1:5 `uzunlk` tanımlı değil. | `uzunluk` mi demek istedin?"]);
    check("sabit sayac = 1\nyaz(sayaç)", &["2:5 `sayaç` tanımlı değil. | `sayac` mi demek istedin?"]);
    check(
        "sabit k = 1\nişlev f() -> tam { k }",
        &["2:20 `k` tanımlı değil. | Dosyanın üstündeki değişkenler işlevlerin içinden görünmez, parametre olarak ver."],
    );
    check("sabit x = 1\nx = 2", &["2:1 `x` değiştirilemez. | Değişecekse `değişken x` diye tanımla."]);
    check("işlev f(a: int) { yaz(a) }", &["1:12 `int` diye bir tür yok. | `tam` mi demek istedin?"]);
}

#[test]
fn turler() {
    check("sabit x: kesir = 1 + 2\nyaz(x)", &[]);
    check("sabit n = 3\nsabit x: kesir = n", &["2:18 `kesir` bekleniyordu, `tam` geldi. | Kesire çevirmek için `kesir(...)` kullan."]);
    check("yaz(\"a\" + 3)", &["1:5 `metin` ile `tam` arasında `+` kullanılamaz. | Metnin içine değer koymak için \"{...}\" yaz."]);
    check(
        "sabit x = [1].ilk() + 1",
        &["1:11 `Seçenek<tam>` ile `tam` arasında `+` kullanılamaz. | Değer olmayabilir. `seç` ile bak ya da `.yoksa(...)` ile yedek ver."],
    );
    check("sabit l = []", &["1:11 Türü belirlenemedi. | Boş listenin türünü yaz: değişken liste: [tam] = []"]);
    check("sabit l = [1, \"a\"]", &["1:15 `tam` bekleniyordu, `metin` geldi."]);
    check("işlev f<T>(a: T) -> T { a + a }", &["1:25 `T` türünde `+` kullanılamaz."]);
    check("yaz(2.5 % 1.0)", &["1:5 Kesirli sayılarda `%` yok. | Kalan: x - taban(x / y) * y"]);
    check("yaz(yaz(1))", &["1:1 Bu ifadenin değeri yok, burada kullanılamaz."]);
}

#[test]
fn islevler() {
    check(
        "işlev f(a: tam) -> tam { eğer a > 0 { dön 1 } }",
        &[
            "1:26 `tam` bekleniyordu, `hiç` geldi. | Değer vermesi gereken bloğun son satırı bir ifade olmalı, `eğer` ise `değilse` ile bitmeli.",
        ],
    );
    check(
        "işlev f() -> tam {\n  sabit a = 1\n}",
        &["1:7 İşlev `tam` döndürmeli ama sonuna gelince değer yok. | Son satıra değeri yaz ya da `dön` kullan."],
    );
    check("işlev f(a: tam) -> tam { sürece doğru { a = 1 } }", &["1:41 `a` değiştirilemez. | Değişecekse `değişken a` diye tanımla."]);
    check("işlev f(a: tam) { yaz(a) }\nf(1, 2)", &["2:1 `f` 1 değer ister, 2 verilmiş."]);
    check("işlev f() -> tam {\n  dön 1\n  yaz(2)\n}", &["3:3 Buraya hiç gelinmez, önceki satır bloktan çıkıyor."]);
    check("kır", &["1:1 `kır` yalnızca döngü içinde kullanılır."]);
    check("her i içinde 0..3 { sabit f = () -> { kır } }", &["1:39 `kır` yalnızca döngü içinde kullanılır."]);
}

#[test]
fn yapilar() {
    let point = "yapı Nokta { x: tam, y: tam }\n";
    check(&format!("{point}yaz(Nokta(x: 1))"), &["2:5 `Nokta` için eksik alan: `y`"]);
    check(&format!("{point}yaz(Nokta(1, 2))"), &["2:11 Yapının alanları adıyla yazılır. | Nokta(x: ..., y: ...)"]);
    check(&format!("{point}yaz(Nokta(x: 1, y: 2).z)"), &["2:23 `Nokta` içinde `z` yok."]);
}

#[test]
fn secin_kollari() {
    let shape = "çeşit Şekil { Daire(kesir), Kutu(tam, Seçenek<mantık>), Boş }\nişlev f(ş: Şekil) -> tam {\n  seç ş {\n";
    let missing = |arms: &str, expected: &[&str]| check(&format!("{shape}{arms}\n  }}\n}}"), expected);
    missing("Daire(_) -> 1\nKutu(_, _) -> 2\nBoş -> 3", &[]);
    missing("Daire(_) -> 1\nKutu(_, _) -> 2", &["3:7 Karşılanmayan durum var: `Boş` | `Boş -> ...` ya da `_ -> ...` ekle."]);
    missing(
        "Boş -> 0\nDaire(_) -> 1\nKutu(1, _) -> 2\nKutu(_, Var(doğru)) -> 3\nKutu(_, Yok) -> 4",
        &["3:7 Karşılanmayan durum var: `Kutu(_, Var(yanlış))` | `Kutu(_, Var(yanlış)) -> ...` ya da `_ -> ...` ekle."],
    );
    missing("_ -> 0\nBoş -> 1", &["5:1 Bu kola hiç gelinmez, öncekiler hepsini karşılıyor."]);
    missing(
        "Boş -> 0\nDaire(_) -> 1\nKutu(_, Yok) -> 2\nKutu(_, Var(_)) -> 3\nKutu(3, _) -> 4",
        &["8:1 Bu kola hiç gelinmez, öncekiler hepsini karşılıyor."],
    );
    check("seç 3 {\n  1 -> yaz(1)\n}", &["1:5 Karşılanmayan durum var: `_` | Kalanlar için `_ -> ...` ekle."]);
}

#[test]
fn derin_ic_ice_yazim_cokertmez() {
    let deep = format!("yaz({}1{})", "(".repeat(5000), ")".repeat(5000));
    assert_eq!(errors(&deep)[0], "1:204 İfade çok fazla iç içe.");
    assert!(!errors(&"{".repeat(5000)).is_empty());
    assert!(!errors(&"\"{".repeat(300)).is_empty());
}

/// Kesilmiş ve karıştırılmış kaynaklar derleyiciyi çökertmemeli.
#[test]
fn bozuk_kaynak_cokertmez() {
    let sources = [include_str!("../../ornekler/sekiller.hece"), include_str!("../../ornekler/kelimeler.hece"), hece::PRELUDE];
    let mut random = 88172645463325252u64;
    let mut below = |limit: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        random as usize % limit
    };
    for round in 0..3000 {
        let source: Vec<char> = sources[round % sources.len()].chars().collect();
        let start = below(source.len());
        let mut piece: Vec<char> = source[start..(start + 1 + below(400)).min(source.len())].to_vec();
        for _ in 0..below(4) {
            let (a, b) = (below(piece.len()), below(piece.len()));
            piece.swap(a, b);
        }
        let _ = errors(&piece.into_iter().filter(|c| *c != '_').collect::<String>());
    }
}

/// Her iletinin iki dili de dolu, aynı değerleri kullanıyor; İngilizcede Türkçe yalnızca kod parçalarında kalıyor.
#[test]
fn ceviriler_eksiksiz() {
    let slots = |text: &str| (0..4).map(|i| text.contains(&format!("{{{i}}}"))).collect::<Vec<_>>();
    for code in Code::ALL {
        let (tr, en) = (code.template(Lang::Tr), code.template(Lang::En));
        assert!(!tr.is_empty() && !en.is_empty(), "{code:?}");
        assert_eq!(slots(tr), slots(en), "{code:?}");
        // Ters tırnak içi kod parçası, kaçış listesi ve kullanım metnindeki komut adları sayılmaz.
        let prose: String = en.split('`').step_by(2).collect();
        assert!(!prose.contains(|c| "çğışöüÇĞİŞÖÜ".contains(c)), "{code:?}: {prose}");
    }
}

#[test]
fn ingilizce_ileti() {
    let errors = hece::analyze("sabit x = 1\nx = 2").unwrap_err();
    assert_eq!(errors[0].message.text(Lang::En), "`x` cannot be changed.");
}
