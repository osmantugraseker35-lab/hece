# Turkish Lang

A small programming language with Turkish syntax that compiles to WebAssembly.

**[Open in the browser](https://osmantugraseker35-lab.github.io/turkish-lang/?lang=en)** · **[Download for Windows](https://github.com/osmantugraseker35-lab/turkish-lang/releases/latest/download/turkish-lang.exe)** · [More projects by Osman Tuğra Şeker](https://github.com/osmantugraseker35-lab)

English · [Türkçe](#türkçe-hece)

![Turkish Lang](docs/screenshot-en.webp)

It is a small programming language with Turkish syntax whose types are checked at compile time. The compiler is written in Rust and emits WebAssembly with garbage collection (WasmGC). The same compiler runs on the command line and in the browser. In Turkish the language is called hece ("syllable"), and that is the name of the command.

The keywords are Turkish: `işlev` function, `seç` match, `çeşit` sum type, `yapı` struct, `yaz` print.

```
çeşit Şekil {
  Daire(kesir)
  Dikdörtgen(kesir, kesir)
}

işlev alan(ş: Şekil) -> kesir {
  seç ş {
    Daire(r) -> 3.14159 * r * r
    Dikdörtgen(en, boy) -> en * boy
  }
}

sabit şekiller = [Daire(1), Dikdörtgen(2, 3.5)]
yaz(şekiller.eşle(alan))
```

If you forget a variant in `seç`, the program does not compile and tells you which one is missing (the message below is the Turkish one; it reads "there is an uncovered case"):

```
hata: Karşılanmayan durum var: `Kutu(_, Var(yanlış))`
 --> deneme.hece:4:7
  |
4 |   seç ş {
  |       ^
  = `Kutu(_, Var(yanlış)) -> ...` ya da `_ -> ...` ekle.
```

## Download

For Windows: [turkish-lang.exe](https://github.com/osmantugraseker35-lab/turkish-lang/releases/latest/download/turkish-lang.exe). Download and double-click; no installation. It is the same page as the browser demo.

It is unsigned, so Windows warns on first launch: "More info", then "Run anyway". It needs WebView2, which Windows 11 includes, and checks GitHub for a new version once at each launch.

If you use the old `hece.exe`, it cannot update itself: download `turkish-lang.exe` once by hand. Your saved data stays.

## Installation

Needs Rust 1.98 or newer.

```
cargo install --git https://github.com/osmantugraseker35-lab/turkish-lang hece-komut
```

```
hece dosya.hece                     run it
hece check dosya.hece               only show errors
hece compile dosya.hece -o x.wasm   write the module
hece wat dosya.hece                 readable form of the module
```

Error messages are in English; `--lang tr` prints them in Turkish. The playground follows the language you choose.

## The language

`sabit` does not change, `değişken` does. Types are inferred in most places and written for function parameters and results.

| Type | Example | |
|---|---|---|
| `tam` | `42`, `1_000_000` | 64-bit integer, the program stops on overflow |
| `kesir` | `3.14`, `1e9` | 64-bit floating point |
| `metin` | `"toplam {a + b}"` | text; any expression can go inside `{}` |
| `mantık` | `doğru`, `yanlış` | true, false; `ve` and, `veya` or, `değil` not |
| `[T]` | `[1, 2, 3]` | growable list |
| `Sözlük<K, V>` | `sözlük()` | map that keeps insertion order |
| `Seçenek<T>` | `Var(3)`, `Yok` | optional value; there is no null |
| `(A) -> B` | `x -> x * 2` | functions are values too |

```
yapı Kitap { ad: metin, sayfa: tam }

işlev en_uzun(raf: [Kitap]) -> Seçenek<Kitap> {
  raf.sırala((a, b) -> a.sayfa > b.sayfa).ilk()
}

sabit raf = [Kitap(ad: "Çalıkuşu", sayfa: 544), Kitap(ad: "İnce Memed", sayfa: 436)]

seç raf.en_uzun() {
  Var(k) -> yaz(k.ad)
  Yok -> yaz("raf boş")
}

her k içinde raf {
  eğer k.sayfa < 500 { atla }
  yaz("{k.ad} kalın")
}

işlev ikinci<T>(liste: [T]) -> Seçenek<T> {
  eğer liste.uzunluk() > 1 { Var(liste[1]) } değilse { Yok }
}
```

- `x.f(y)` and `f(x, y)` are the same call, for your own functions too.
- `eğer` (if), `seç` and `{ ... }` give a value. The last line of a function is its result; `dön` returns early.
- `her i içinde 0..10` and `0..=10` (for), `sürece condition { }` (while), `kır` (break), `atla` (continue).
- `==` compares contents for lists, structs, variants and maps.
- `<` on text follows the Turkish alphabet: ç comes after c; ı before i. `büyük_harf` (upper) and `küçük_harf` (lower) know the difference between ı/I and i/İ.
- Statements at the top of the file are the main program. Functions do not see the variables there.

Most built-in functions are written in the language itself: [hazir.hece](derleyici/src/hazir.hece). Longer programs are in [ornekler](ornekler): syllabification, an expression parser, N queens, Game of Life, Mandelbrot.

## How it works

```
source → lexer → parser → check + coverage → emit → .wasm
```

- **Types** are found by unification and the expected type is carried inward; that is why `sabit x: kesir = 1` and `liste.eşle(x -> ...)` need no extra annotation.
- **Generic functions** are compiled separately for each type they are used with. `[tam]` is a plain `i64` array, not boxed.
- **The `seç` check** uses Maranget's method: it gives an example of the missing case and the arms that can never be reached.
- **Memory** is the host's. Structs, lists and capturing functions are WasmGC objects and there is no garbage collector inside the module; the syllabification example is 4 KB.
- **Run-time errors** (out of bounds, division by zero, overflow) are reported with the source line. An error inside a built-in appears on the line that called it.
- **In the browser** the compiler itself is WebAssembly (240 KB, gzip). The program runs in a separate worker, so an endless loop does not freeze the page.

## Tests

The compiler is tested mostly with random programs. A generator writes well-typed programs; each is both compiled to WebAssembly and run, and executed by a plain interpreter written for the tests. Their output and stopping error must be the same. 400 programs are tried locally and 2,000 new ones on each CI run.

The interpreter reads the same checked tree, so it cannot see mistakes in the parser or type checker. For those there are programs with hand-written expected output, error message tests and broken source cases. The examples also run in Node with the code the page uses and must give the same output as the command line.

```
cargo test
TOHUM=5000 TOHUM_BASI=100000 cargo test -p hece-komut --test fark
```

## Speed

Shortest of five runs, in milliseconds, without startup and compile time. i5-11400F, Windows 11, Node 26.15, Python 3.14. Sources are in [olcum](olcum).

| | hece (wasmtime) | hece (V8) | Rust | JavaScript | Python |
|---|--:|--:|--:|--:|--:|
| `fib(38)` | 226 | 136 | 85 | 334 | 4689 |
| primes up to 20 million | 178 | 232 | 118 | 332 | 1919 |
| 5 million inserts into a map | 511 | 416 | 81 | 315 | 1518 |

hece checks overflow on every integer operation; Rust in this build does not. The map is written in the language itself, so it is slower than JavaScript's built-in `Map`.

## Limits

- One file; no modules or packages.
- No file, network or date functions. A program talks only through `oku()` (read) and `yaz()`.
- Structures that form a cycle (such as a list containing itself) go on forever in `==` and `yaz`, and the program stops with a recursion error.
- Recursion depth depends on the host; it is shallower in the browser than on the command line.
- A "letter" in text is a Unicode code point; letters with combining marks and some emoji count as several.
- Needs WasmGC: Chrome 119, Firefox 120, Safari 18.2 or newer.

## Development

```
cargo run -p hece-komut -- ornekler/hecele.hece

cd web
npm install
npm run wasm     # the wasm32-unknown-unknown target must be installed
npm run dev
```

`derleyici/` is the language, `komut/` the command line, `tarayici/` the browser side of the compiler, `web/` the page.

## License

[MIT](LICENSE)

---

# Türkçe: hece

Sözdizimi Türkçe olan, WebAssembly'ye derlenen küçük bir programlama dili.

**[Tarayıcıda aç](https://osmantugraseker35-lab.github.io/turkish-lang/?lang=tr)** · **[Windows için indir](https://github.com/osmantugraseker35-lab/turkish-lang/releases/latest/download/turkish-lang.exe)** · [Osman Tuğra Şeker’in diğer projeleri](https://github.com/osmantugraseker35-lab)

[English](#turkish-lang) · Türkçe

![Turkish Lang, Türkçe arayüz](docs/screenshot-tr.webp)

Sözdizimi Türkçe olan, türleri derlenirken denetlenen küçük bir programlama dili. Derleyicisi Rust ile yazıldı, çıktısı çöp toplayıcılı WebAssembly (WasmGC). Aynı derleyici hem komut satırında hem tarayıcıda çalışır.

```
çeşit Şekil {
  Daire(kesir)
  Dikdörtgen(kesir, kesir)
}

işlev alan(ş: Şekil) -> kesir {
  seç ş {
    Daire(r) -> 3.14159 * r * r
    Dikdörtgen(en, boy) -> en * boy
  }
}

sabit şekiller = [Daire(1), Dikdörtgen(2, 3.5)]
yaz(şekiller.eşle(alan))
```

Bir çeşidi `seç` içinde unutursan program derlenmez, eksik olan söylenir:

```
hata: Karşılanmayan durum var: `Kutu(_, Var(yanlış))`
 --> deneme.hece:4:7
  |
4 |   seç ş {
  |       ^
  = `Kutu(_, Var(yanlış)) -> ...` ya da `_ -> ...` ekle.
```

## İndir

Eski `hece.exe` dosyasını kullanıyorsan kendini güncelleyemez: `turkish-lang.exe` dosyasını bir kez elle indir. Kayıtların durur.

Windows için [turkish-lang.exe](https://github.com/osmantugraseker35-lab/turkish-lang/releases/latest/download/turkish-lang.exe): indirip çift tıkla, kurulum istemez. Deneme sayfasının aynısıdır.

Exe imzasız olduğu için Windows ilk açılışta uyarır: "Ek bilgi", sonra "Yine de çalıştır". WebView2 ister, Windows 11'de hazır gelir. Her açılışta bir kez yeni sürüm için GitHub'a bakar.

## Kurulum

Rust 1.98 ya da yenisi gerekir.

```
cargo install --git https://github.com/osmantugraseker35-lab/turkish-lang hece-komut
```

```
hece dosya.hece                 çalıştırır
hece denetle dosya.hece         yalnızca hataları gösterir
hece derle dosya.hece -o x.wasm modülü yazar
hece wat dosya.hece             modülün okunur hâli
```

Hata iletileri İngilizcedir, `--lang tr` Türkçe yazar.

## Dil

`sabit` değişmez, `değişken` değişir. Türler çoğu yerde yazılmadan bulunur, işlevlerin parametrelerinde ve sonucunda yazılır.

| Tür | Örnek | |
|---|---|---|
| `tam` | `42`, `1_000_000` | 64 bit, taşarsa program durur |
| `kesir` | `3.14`, `1e9` | 64 bit kayan nokta |
| `metin` | `"toplam {a + b}"` | `{}` içine her ifade yazılabilir |
| `mantık` | `doğru`, `yanlış` | `ve`, `veya`, `değil` |
| `[T]` | `[1, 2, 3]` | büyüyen liste |
| `Sözlük<K, V>` | `sözlük()` | eklenme sırasını korur |
| `Seçenek<T>` | `Var(3)`, `Yok` | olmayabilen değer, boş değer (null) yoktur |
| `(A) -> B` | `x -> x * 2` | işlevler de değerdir |

```
yapı Kitap { ad: metin, sayfa: tam }

işlev en_uzun(raf: [Kitap]) -> Seçenek<Kitap> {
  raf.sırala((a, b) -> a.sayfa > b.sayfa).ilk()
}

sabit raf = [Kitap(ad: "Çalıkuşu", sayfa: 544), Kitap(ad: "İnce Memed", sayfa: 436)]

seç raf.en_uzun() {
  Var(k) -> yaz(k.ad)
  Yok -> yaz("raf boş")
}

her k içinde raf {
  eğer k.sayfa < 500 { atla }
  yaz("{k.ad} kalın")
}

işlev ikinci<T>(liste: [T]) -> Seçenek<T> {
  eğer liste.uzunluk() > 1 { Var(liste[1]) } değilse { Yok }
}
```

- `x.f(y)` ile `f(x, y)` aynı çağrıdır, kendi yazdığın işlevler de böyle çağrılır.
- `eğer`, `seç` ve `{ ... }` değer verir. İşlevin son satırı sonucudur, erken çıkmak için `dön` vardır.
- `her i içinde 0..10` ve `0..=10`, `sürece koşul { }`, `kır`, `atla`.
- `==` liste, yapı, çeşit ve sözlüklerde içeriği karşılaştırır.
- Metinlerde `<` Türk alfabesine göredir: ç, c'den sonra; ı, i'den önce gelir. `büyük_harf` ve `küçük_harf` ı/I ile i/İ ayrımını bilir.
- Dosyanın en üstündeki deyimler ana programdır. İşlevler oradaki değişkenleri görmez.

Hazır işlevlerin çoğu dilin kendisiyle yazıldı: [hazir.hece](derleyici/src/hazir.hece). Daha uzun programlar [ornekler](ornekler) klasöründe: heceleme, işlem çözümleyici, N vezir, Yaşam Oyunu, Mandelbrot.

## Nasıl çalışır

```
kaynak → lexer → parser → check + coverage → emit → .wasm
```

- **Türler** birleştirmeyle (unification) bulunur, beklenen tür içeri taşınır; `sabit x: kesir = 1` ve `liste.eşle(x -> ...)` bu yüzden ek yazı istemez.
- **Genel işlevler** kullanıldıkları her tür için ayrı derlenir. `[tam]` düz bir `i64` dizisidir, kutulanmaz.
- **`seç` denetimi** Maranget'nin yöntemiyle yapılır: eksik durumun örneğini ve hiç gelinmeyecek kolları verir.
- **Bellek** çalıştıranındır. Yapılar, listeler ve yakalayan işlevler WasmGC nesnesidir, modülün içinde çöp toplayıcı yoktur; heceleme örneği 4 KB tutar.
- **Çalışma hataları** (sınır dışı, sıfıra bölme, taşma) kaynak satırıyla bildirilir. Hazır bir işlevin içinde çıkan hata, onu çağıran satırda görünür.
- **Tarayıcıda** derleyicinin kendisi WebAssembly'dir (240 KB, gzip). Program ayrı bir iş parçacığında koşar, sonsuz döngü sayfayı dondurmaz.

## Testler

Derleyicinin doğruluğu en çok rastgele programlarla denenir. Bir üreteç türleri tutan programlar yazar; her biri hem WebAssembly'ye derlenip çalıştırılır hem de testler için yazılmış düz bir yorumlayıcıyla yürütülür. İkisinin çıktısı ve durma hatası aynı olmalıdır. Yerelde 400, CI'da her seferinde başka 2.000 program denenir.

Yorumlayıcı aynı denetlenmiş ağacı okuduğundan çözümleyici ve tür denetimindeki yanlışı göremez. Onlar için beklenen çıktısı elle yazılmış programlar, hata iletisi testleri ve bozuk kaynak denemeleri var. Örnekler ayrıca Node'da, sayfanın kullandığı kodla koşar ve komut satırıyla aynı çıktıyı vermek zorundadır.

```
cargo test
TOHUM=5000 TOHUM_BASI=100000 cargo test -p hece-komut --test fark
```

## Hız

Beş koşunun en kısası, milisaniye; başlama ve derleme süresi hariç. i5-11400F, Windows 11, Node 26.15, Python 3.14. Kaynaklar [olcum](olcum) klasöründe.

| | hece (wasmtime) | hece (V8) | Rust | JavaScript | Python |
|---|--:|--:|--:|--:|--:|
| `fib(38)` | 226 | 136 | 85 | 334 | 4689 |
| 20 milyona kadar asallar | 178 | 232 | 118 | 332 | 1919 |
| Sözlüğe 5 milyon ekleme | 511 | 416 | 81 | 315 | 1518 |

hece her tam sayı işleminde taşmayı denetler, bu derlemedeki Rust denetlemez. Sözlük dilin kendisiyle yazıldığı için JavaScript'in yerleşik `Map`'inden yavaştır.

## Sınırlar

- Tek dosya; modül ve paket yok.
- Dosya, ağ ve tarih işlevi yok. Program yalnızca `oku()` ve `yaz()` ile konuşur.
- Döngü kuran yapılar (kendini içeren liste gibi) `==` ve `yaz` ile sonsuza gider, program özyineleme hatasıyla durur.
- Özyineleme derinliği çalıştırana bağlıdır, tarayıcıda komut satırından daha sığdır.
- Metinde "harf" bir Unicode kod noktasıdır; birleşen işaretli harfler ve bazı emojiler birden çok sayılır.
- WasmGC gerekir: Chrome 119, Firefox 120, Safari 18.2 ve sonrası.

## Geliştirme

```
cargo run -p hece-komut -- ornekler/hecele.hece

cd web
npm install
npm run wasm     # wasm32-unknown-unknown hedefi kurulu olmalı
npm run dev
```

`derleyici/` dili, `komut/` komut satırını, `tarayici/` derleyicinin tarayıcı yüzünü, `web/` sayfayı içerir.

## Lisans

[MIT](LICENSE)
