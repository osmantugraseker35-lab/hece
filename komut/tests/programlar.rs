//! Çalışan programların beklenen çıktısı.

mod ortak;

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use calistirici::Runner;
use hece::diagnostic::position;
use ortak::{run, with_stack};

static RUNNER: LazyLock<Runner> = LazyLock::new(Runner::default);

fn output(source: &str, input: &str) -> (String, Option<String>) {
    let wasm = hece::compile(source).unwrap_or_else(|errors| {
        let errors: Vec<String> = errors.iter().map(|error| error.render("deneme", source, hece::message::Lang::Tr)).collect();
        panic!("{}", errors.join("\n"))
    });
    let input = input.to_string();
    let (text, failure) = with_stack(move || run(&RUNNER, &wasm, &input));
    let failure = failure.map(|failure| match failure.position {
        Some(at) => {
            let (line, column) = position(source, at);
            format!("{line}:{column} {}", failure.message)
        }
        None => failure.message,
    });
    (text, failure)
}

#[track_caller]
fn prints(source: &str, expected: &str) {
    assert_eq!(output(source, ""), (format!("{}\n", expected.trim()), None), "\n{source}");
}

#[track_caller]
fn stops(source: &str, expected: &str) {
    assert_eq!(output(source, "").1.as_deref(), Some(expected), "\n{source}");
}

#[test]
fn sayilar() {
    prints("yaz(7 / 2)\nyaz(-7 / 2)\nyaz(-7 % 3)\nyaz(2 + 3 * 4 - 1)\nyaz(-2 * -3)", "3\n-3\n-1\n13\n6");
    prints("yaz(1.0)\nyaz(0.1 + 0.2)\nyaz(1e300 * 1e10)\nyaz(-1.0 / 0)\nyaz(1e21)", "1.0\n0.30000000000000004\nsonsuz\n-sonsuz\n1e21");
    prints(
        "yaz(tam(-2.9))\nyaz(yuvarla(2.5))\nyaz(yuvarla(-2.5))\nyaz(üs(2, 10))\nyaz(karekök(2))",
        "-2\n3.0\n-3.0\n1024.0\n1.4142135623730951",
    );
    prints("yaz(tam(\" -42 \"))\nyaz(tam(\"4a\"))\nyaz(tam(\"\"))\nyaz(tam(\"-\"))", "Var(-42)\nYok\nYok\nYok");
    prints(
        "yaz(tam(\"9223372036854775807\"))\nyaz(tam(\"9223372036854775808\"))\nyaz(tam(\"-9223372036854775808\"))\nyaz(tam(\"-9223372036854775809\"))",
        "Var(9223372036854775807)\nYok\nVar(-9223372036854775808)\nYok",
    );
    prints("yaz(kesir(\"3.25\"))\nyaz(kesir(\"nan\"))\nyaz(kesir(\"1e3\"))\nyaz(kesir(\"üç\"))", "Var(3.25)\nYok\nVar(1000.0)\nYok");
}

#[test]
fn calisma_hatalari_satiri_gosterir() {
    stops("sabit a = 0\nyaz(1)\nyaz(5 / a)", "3:5 Sıfıra bölme.");
    stops("sabit l = [1, 2]\nyaz(l[2])", "2:7 2. öğe istendi, geçerli yerler 0 ile 1 arası.");
    stops("sabit l = [1, 2]\nl[-1] = 5", "2:3 -1. öğe istendi, geçerli yerler 0 ile 1 arası.");
    stops("değişken n = 9223372036854775807\nn += 1", "2:1 Sonuç `tam` türüne sığmadı.");
    stops("yaz(3037000500 * 3037000500)", "1:5 Sonuç `tam` türüne sığmadı.");
    stops("sabit l: [tam] = []\nl.çıkar()", "2:1 Boş listeden öğe çıkarılamaz.");
    stops("yaz(1)\ndur(\"yeter\")", "2:1 yeter");
    stops("yaz(tam(1e30))", "1:5 Bu kesir `tam` türüne çevrilemez.");
    stops("işlev f(n: tam) -> tam { 1 + f(n + 1) }\nyaz(f(0))", "Özyineleme çok derin, işlev kendini durmadan çağırıyor olabilir.");
}

/// Hazır işlevin içinde çıkan hata, onu çağıran satırda gösterilir.
#[test]
fn hazir_islevdeki_hata_cagiran_satirda() {
    stops("sabit l = [3, 1]\nyaz(l.dilim(0, 5))", "2:5 5. yere kadar istendi, uzunluk 2.");
    stops("yaz(\"abc\".dilim(2, 1))", "1:5 2 ile 1 arası kesilemez, baş sıfırdan küçük ya da sondan büyük olamaz.");
    stops("yaz([1].dilim(-1, 1))", "1:5 -1 ile 1 arası kesilemez, baş sıfırdan küçük ya da sondan büyük olamaz.");
}

#[test]
fn metinler_turkce() {
    prints("yaz(\"ılık İNCİR\".büyük_harf())\nyaz(\"ILIK İNCİR ŞÖĞÜÇ\".küçük_harf())", "ILIK İNCİR\nılık incir şöğüç");
    prints(
        "yaz([\"zar\", \"ıhlamur\", \"çay\", \"cam\", \"incir\", \"Çam\", \"hava\", \"şal\", \"saz\"].sırala((a, b) -> a < b))",
        "[\"cam\", \"Çam\", \"çay\", \"hava\", \"ıhlamur\", \"incir\", \"saz\", \"şal\", \"zar\"]",
    );
    prints("sabit m = \"a😀ğ\"\nyaz(m.uzunluk())\nyaz(m[1])\nher h içinde m { yaz(h.kod()) }", "3\n😀\n97\n128512\n287");
    prints(
        "yaz(\"a, b,,c\".böl(\",\"))\nyaz(\"  iç  \".kırp() + \"|\")\nyaz(\"aXbX\".değiştir(\"X\", \"--\"))",
        "[\"a\", \" b\", \"\", \"c\"]\niç|\na--b--",
    );
    prints(
        "yaz(\"ab\".tekrarla(3))\nyaz(\"elma\".bul(\"ma\"))\nyaz(\"elma\".başlar(\"el\") ve \"elma\".biter(\"ma\"))",
        "ababab\nVar(2)\ndoğru",
    );
    prints("yaz(\"\\{x\\} {1 + 1} {\"iç {\"içe\"}\"}\")", "{x} 2 iç içe");
}

#[test]
fn yazma_sirasi_ve_hesaplama_sirasi() {
    let log = "işlev g(n: tam) -> tam {\n  yaz(n)\n  n\n}\nyapı İki { a: tam, b: tam }\n";
    prints(&format!("{log}yaz(İki(b: g(1), a: g(2)))"), "1\n2\nİki(a: 2, b: 1)");
    prints(&format!("{log}yaz(g(1) - g(2) * g(3))"), "1\n2\n3\n-5");
    prints(&format!("{log}yaz(g(1) == 2 ve g(5) == 5)\nyaz(g(1) == 1 veya g(5) == 5)"), "1\nyanlış\n1\ndoğru");
}

/// Atamanın sağı önce hesaplanır; hesaplanırken yer değişirse yeni hâli kullanılır.
#[test]
fn atamanin_sagi_yeri_degistirebilir() {
    prints(
        "sabit l = [1]\nsabit büyüt = () -> {\n  her i içinde 0..50 { l.ekle(i) }\n  7\n}\nl[0] = büyüt()\nl[1] += büyüt()\nyaz(l[0])\nyaz(l[1])",
        "7\n7",
    );
    prints("değişken n = 1\nsabit artır = () -> {\n  n += 10\n  100\n}\nn += artır()\nyaz(n)", "111");
    stops("sabit l = [1]\nsabit boşalt = () -> {\n  l.çıkar()\n  5\n}\nl[0] = boşalt()", "6:3 0. öğe istendi ama içi boş.");
}

#[test]
fn donguler() {
    prints("her i içinde 0..6 {\n  eğer i == 1 { atla }\n  eğer i == 4 { kır }\n  yaz(i)\n}", "0\n2\n3");
    prints(
        "her i içinde 3..=4 { yaz(i) }\nher i içinde 5..5 { yaz(i) }\nher i içinde 9223372036854775806..=9223372036854775807 { yaz(i) }",
        "3\n4\n9223372036854775806\n9223372036854775807",
    );
    prints("sabit l = [1]\nher x içinde l {\n  eğer x < 4 { l.ekle(x + 1) }\n}\nyaz(l)", "[1, 2, 3, 4]");
}

#[test]
fn yakalanan_degiskenler() {
    prints(
        "işlev sayaç() -> () -> tam {\n  değişken n = 0\n  () -> {\n    n += 1\n    n\n  }\n}\nsabit a = sayaç()\nsabit b = sayaç()\na()\na()\nyaz(a() * 10 + b())",
        "31",
    );
    prints("değişken n = 0\nsabit f = (_: tam, _: metin) -> { n += 1 }\nher _ içinde 0..3 { f(1, \"\") }\nyaz(n)", "3");
    // Her dönüşün değişkeni ayrıdır.
    prints("sabit l: [() -> tam] = []\nher i içinde 0..3 { l.ekle(() -> i * i) }\nyaz(l.eşle(f -> f()))", "[0, 1, 4]");
}

#[test]
fn sozluk() {
    prints(
        "sabit s: Sözlük<metin, tam> = sözlük()\nher i içinde 0..500 { s.koy(\"a{i % 100}\", i) }\nyaz(s.uzunluk())\nyaz(s.al(\"a7\"))\nyaz(s.sil(\"a7\"))\nyaz(s.al(\"a7\"))\nyaz(s.uzunluk())\ns.koy(\"a7\", 1)\nyaz(s.anahtarlar().son())",
        "100\nVar(407)\nVar(407)\nYok\n99\nVar(\"a7\")",
    );
    prints(
        "sabit a: Sözlük<[tam], kesir> = sözlük()\na.koy([1, 2], 0.5)\na.koy([], 1.5)\nsabit b: Sözlük<[tam], kesir> = sözlük()\nb.koy([], 1.5)\nb.koy([1, 2], 0.5)\nyaz(a == b)\nyaz(a)",
        "doğru\nSözlük([1, 2]: 0.5, []: 1.5)",
    );
}

#[test]
fn cesitler_ve_ic_ice_seç() {
    let tree = "çeşit Ağaç<T> { Uç, Dal(Ağaç<T>, T, Ağaç<T>) }\n\
        işlev koy<T>(a: Ağaç<T>, x: T, önce: (T, T) -> mantık) -> Ağaç<T> {\n\
          seç a {\n    Uç -> Dal(Uç, x, Uç)\n    Dal(sol, y, sağ) -> eğer önce(x, y) { Dal(sol.koy(x, önce), y, sağ) } değilse { Dal(sol, y, sağ.koy(x, önce)) }\n  }\n}\n\
        işlev gez<T>(a: Ağaç<T>, f: (T) -> hiç) {\n  seç a {\n    Uç -> {}\n    Dal(sol, x, sağ) -> {\n      sol.gez(f)\n      f(x)\n      sağ.gez(f)\n    }\n  }\n}\n";
    prints(
        &format!(
            "{tree}değişken a: Ağaç<tam> = Uç\nher x içinde [5, 2, 8, 1] {{ a = a.koy(x, (p, q) -> p < q) }}\na.gez(x -> yaz(x))\nyaz(a)"
        ),
        "1\n2\n5\n8\nDal(Dal(Dal(Uç, 1, Uç), 2, Uç), 5, Dal(Uç, 8, Uç))",
    );
}

#[test]
fn siralama_esitlerin_sirasini_korur() {
    prints(
        "yapı Ö { ad: metin, not: tam }\nsabit l = [Ö(ad: \"a\", not: 2), Ö(ad: \"b\", not: 1), Ö(ad: \"c\", not: 2), Ö(ad: \"d\", not: 1), Ö(ad: \"e\", not: 2)]\nyaz(l.sırala((x, y) -> x.not < y.not).eşle(ö -> ö.ad).birleştir(\"\"))",
        "bdace",
    );
}

#[test]
fn girdi() {
    let source = "sürece doğru {\n  seç oku() {\n    Var(m) -> yaz(\"<{m}>\")\n    Yok -> kır\n  }\n}";
    assert_eq!(output(source, "bir\r\n\nüç 😀"), ("<bir>\n<>\n<üç 😀>\n".into(), None));
    let long = "ş".repeat(300_000);
    assert_eq!(output("yaz(oku().yoksa(\"\").uzunluk())", &long), ("300000\n".into(), None));
}

/// Çöp toplayıcı çalışmazsa bu program birkaç GB ister.
#[test]
fn birakilan_bellek_geri_gelir() {
    prints("değişken t = 0\nher i içinde 0..400 {\n  sabit l = liste(1000000, i)\n  t += l[5]\n}\nyaz(t)", "79800");
}

/// `ornekler/ad.hece`, varsa girdisi `ad.girdi`, beklenen çıktısı `ad.cikti`.
#[test]
fn ornekler() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ornekler");
    let read = |path: PathBuf| std::fs::read_to_string(&path).map(|text| text.replace("\r\n", "\n"));
    let mut count = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|extension| extension == "hece") {
            let source = read(path.clone()).unwrap();
            let input = read(path.with_extension("girdi")).unwrap_or_default();
            let expected = read(path.with_extension("cikti")).unwrap_or_else(|_| panic!("{} için beklenen çıktı yok", path.display()));
            assert_eq!(output(&source, &input), (expected, None), "{}", path.display());
            count += 1;
        }
    }
    assert!(count >= 8);
}
