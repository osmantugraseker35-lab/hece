use std::io::{BufReader, BufWriter, IsTerminal, stderr, stdin, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use calistirici::{Runner, THREAD_STACK};
use hece::diagnostic::{Diagnostic, Span};

const USAGE: &str = "\
Kullanım:
  hece <dosya.hece>                      çalıştırır
  hece denetle <dosya.hece>              yalnızca hatalara bakar
  hece derle <dosya.hece> [-o çıktı]     .wasm dosyası üretir
  hece wat <dosya.hece>                  üretilen kodu okunur biçimde yazar

Seçenekler:
  --tohum <sayı>    rastgele sayılar her çalıştırmada aynı olsun";

enum Action {
    Run,
    Check,
    Compile,
    Wat,
}

struct Options {
    action: Action,
    file: PathBuf,
    output: Option<PathBuf>,
    seed: Option<u64>,
}

fn options(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut args = args.peekable();
    let action = match args.peek().map(String::as_str) {
        Some("denetle") => Action::Check,
        Some("derle") => Action::Compile,
        Some("wat") => Action::Wat,
        Some("çalıştır" | "calistir") | Some(_) => Action::Run,
        None => return Err(USAGE.into()),
    };
    if matches!(args.peek().map(String::as_str), Some("denetle" | "derle" | "wat" | "çalıştır" | "calistir")) {
        args.next();
    }
    let (mut file, mut output, mut seed) = (None, None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => output = Some(args.next().ok_or("-o bir dosya adı ister")?.into()),
            "--tohum" => seed = Some(args.next().and_then(|seed| seed.parse().ok()).ok_or("--tohum bir sayı ister")?),
            "-h" | "--help" | "--yardım" => return Err(USAGE.into()),
            option if option.starts_with('-') => return Err(format!("`{option}` diye bir seçenek yok.\n\n{USAGE}")),
            _ if file.is_some() => return Err(format!("Tek dosya verilebilir.\n\n{USAGE}")),
            _ => file = Some(arg.into()),
        }
    }
    let file = file.ok_or_else(|| format!("Dosya adı eksik.\n\n{USAGE}"))?;
    Ok(Options { action, file, output, seed })
}

fn main() -> ExitCode {
    let options = match options(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    // Derin özyineleme ana iş parçacığının yığınına sığmaz.
    let worker = std::thread::Builder::new().stack_size(THREAD_STACK).spawn(move || work(&options)).expect("iş parçacığı açılamadı");
    match worker.join() {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(message)) => {
            eprintln!("{}", message.trim_end());
            ExitCode::FAILURE
        }
        Err(_) => ExitCode::from(101),
    }
}

fn work(options: &Options) -> Result<(), String> {
    let name = options.file.display().to_string();
    let source = std::fs::read_to_string(&options.file).map_err(|error| format!("{name} okunamadı: {error}"))?;
    let report = |errors: Vec<Diagnostic>| errors.iter().map(|error| error.render(&name, &source)).collect::<Vec<_>>().join("\n");
    if let Action::Check = options.action {
        return hece::analyze(&source).map(|_| ()).map_err(report);
    }
    let wasm = hece::compile(&source).map_err(report)?;
    match options.action {
        Action::Compile => {
            let output = options.output.clone().unwrap_or_else(|| Path::new(&options.file).with_extension("wasm"));
            std::fs::write(&output, wasm).map_err(|error| format!("{} yazılamadı: {error}", output.display()))
        }
        Action::Wat => {
            println!("{}", wasmprinter::print_bytes(&wasm).map_err(|error| error.to_string())?);
            Ok(())
        }
        _ => {
            // Uçbirimde her satır hemen görünsün, dosyaya yazarken biriksin.
            let output: Box<dyn std::io::Write + Send> =
                if stdout().is_terminal() { Box::new(stdout()) } else { Box::new(BufWriter::new(stdout())) };
            Runner::default().run(&wasm, Box::new(BufReader::new(stdin())), output, options.seed).map_err(|failure| {
                let _ = std::io::Write::flush(&mut stderr());
                match failure.position {
                    Some(start) if (start as usize) < source.len() => {
                        let length = source[start as usize..].chars().next().map_or(1, char::len_utf8) as u32;
                        Diagnostic::new(Span { start, end: start + length }, failure.message).render(&name, &source)
                    }
                    _ => format!("hata: {}", failure.message),
                }
            })
        }
    }
}
