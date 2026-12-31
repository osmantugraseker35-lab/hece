use std::collections::HashMap;
use std::hint::black_box;
use std::time::Instant;

fn fib(n: i64) -> i64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}

fn elek(n: i64) -> i64 {
    let n = n as usize;
    let mut asal = vec![true; n + 1];
    let mut adet = 0;
    for i in 2..=n {
        if asal[i] {
            adet += 1;
            for j in (i * i..=n).step_by(i) {
                asal[j] = false;
            }
        }
    }
    adet
}

fn sozluk(adet: i64) -> i64 {
    let mut s: HashMap<i64, i64> = HashMap::new();
    let mut x = 1;
    for _ in 0..adet {
        x = x * 48271 % 2147483647;
        *s.entry(x % 200000).or_insert(0) += 1;
    }
    s.len() as i64 * 1000 + s.values().max().unwrap()
}

fn main() {
    let ad = std::env::args().nth(1).unwrap();
    let (is, n): (fn(i64) -> i64, i64) = match ad.as_str() {
        "fib" => (fib, 38),
        "elek" => (elek, 20000000),
        _ => (sozluk, 5000000),
    };
    let bas = Instant::now();
    let sonuc = is(black_box(n));
    println!("{sonuc} {}", bas.elapsed().as_millis());
}
