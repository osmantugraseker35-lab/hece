//! Rastgele programlar: üretilen WebAssembly ile yorumlayıcı aynı çıktıyı ve aynı hatayı vermeli.

mod ortak;

use std::time::Instant;

use calistirici::Runner;
use ortak::{run, uretec, with_stack, yorumlayici};

/// Uymuyorsa programı ve farkı verir.
fn compare(runner: &Runner, seed: u64) -> Result<bool, String> {
    let source = uretec::program(seed);
    let (program, main) = hece::analyze(&source).map_err(|errors| {
        let errors: Vec<String> = errors.iter().take(3).map(|error| error.render("üretilen", &source, hece::message::Lang::Tr)).collect();
        format!("tohum {seed} derlenmedi:\n{}\n{source}", errors.join("\n"))
    })?;
    let expected = yorumlayici::interpret(&program, main);
    let found = run(runner, &hece::emit::emit(&program, main), "");
    if expected == found {
        return Ok(expected.1.is_some());
    }
    Err(format!("tohum {seed}\n{source}\n--- yorumlayıcı\n{}{:?}\n--- wasm\n{}{:?}", expected.0, expected.1, found.0, found.1))
}

#[test]
fn wasm_yorumlayiciyla_ayni_sonucu_verir() {
    let number = |name: &str, default: u64| std::env::var(name).ok().and_then(|value| value.parse().ok()).unwrap_or(default);
    let (first, total) = (number("TOHUM_BASI", 0), number("TOHUM", 400));
    let threads = std::thread::available_parallelism().map_or(4, |count| count.get() as u64);
    let workers: Vec<_> = (0..threads)
        .map(|worker| {
            std::thread::spawn(move || {
                with_stack(move || {
                    let runner = Runner::default();
                    let mut failed = 0;
                    for seed in (first + worker..first + total).step_by(threads as usize) {
                        let started = Instant::now();
                        failed += u64::from(compare(&runner, seed).unwrap_or_else(|difference| panic!("{difference}")));
                        if started.elapsed().as_secs() >= 2 {
                            println!("tohum {seed} uzun sürdü: {:?}", started.elapsed());
                        }
                    }
                    failed
                })
            })
        })
        .collect();
    let failed: u64 = workers.into_iter().map(|worker| worker.join().expect("fark bulundu")).sum();
    // Çoğu program sonuna kadar gitmeli, yoksa test az şeye bakıyordur.
    println!("{total} program, {failed} tanesi çalışma hatasıyla bitti");
    assert!(failed * 10 < total * 8, "{total} programın {failed} tanesi hatayla bitti");
}
