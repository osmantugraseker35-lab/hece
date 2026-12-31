use std::io::{BufReader, BufWriter, IsTerminal, stderr, stdin, stdout};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use calistirici::{Runner, THREAD_STACK};
use hece::diagnostic::{Diagnostic, Span};
use hece::message::{Arg, Code, Lang, Message};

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
    lang: Lang,
}

/// `--lang` öbür seçeneklerden önce okunur ki onların hatası da o dilde çıksın.
fn language(args: &mut Vec<String>) -> Result<Lang, String> {
    let Some(at) = args.iter().position(|arg| arg == "--lang") else {
        return Ok(Lang::Tr);
    };
    let lang = match args.get(at + 1).map(String::as_str) {
        Some("tr") => Lang::Tr,
        Some("en") => Lang::En,
        _ => return Err(Code::BadLanguage.with(&[], Lang::Tr)),
    };
    args.drain(at..at + 2);
    Ok(lang)
}

fn options(mut args: Vec<String>) -> Result<Options, String> {
    let lang = language(&mut args)?;
    let say = |code: Code, args: &[&str]| code.with(args, lang);
    let usage = say(Code::Usage, &[]);
    let mut args = args.into_iter().peekable();
    let action = match args.peek().map(String::as_str) {
        Some("denetle") => Action::Check,
        Some("derle") => Action::Compile,
        Some("wat") => Action::Wat,
        Some(_) => Action::Run,
        None => return Err(usage),
    };
    if matches!(args.peek().map(String::as_str), Some("denetle" | "derle" | "wat")) {
        args.next();
    }
    let (mut file, mut output, mut seed) = (None, None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" => output = Some(args.next().ok_or_else(|| say(Code::NeedsFileName, &[]))?.into()),
            "--tohum" => seed = Some(args.next().and_then(|seed| seed.parse().ok()).ok_or_else(|| say(Code::NeedsNumber, &[]))?),
            "-h" | "--help" | "--yardım" => return Err(usage),
            option if option.starts_with('-') => return Err(say(Code::UnknownOption, &[option, &usage])),
            _ if file.is_some() => return Err(say(Code::OneFile, &[&usage])),
            _ => file = Some(arg.into()),
        }
    }
    let file = file.ok_or_else(|| say(Code::NoFile, &[&usage]))?;
    Ok(Options { action, file, output, seed, lang })
}

fn main() -> ExitCode {
    let options = match options(std::env::args().skip(1).collect()) {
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
    let source =
        std::fs::read_to_string(&options.file).map_err(|error| Code::CannotRead.with(&[&name, &error.to_string()], options.lang))?;
    let report =
        |errors: Vec<Diagnostic>| errors.iter().map(|error| error.render(&name, &source, options.lang)).collect::<Vec<_>>().join("\n");
    if let Action::Check = options.action {
        return hece::analyze(&source).map(|_| ()).map_err(report);
    }
    let wasm = hece::compile(&source).map_err(report)?;
    match options.action {
        Action::Compile => {
            let output = options.output.clone().unwrap_or_else(|| Path::new(&options.file).with_extension("wasm"));
            std::fs::write(&output, wasm)
                .map_err(|error| Code::CannotWrite.with(&[&output.display().to_string(), &error.to_string()], options.lang))
        }
        Action::Wat => {
            println!("{}", wasmprinter::print_bytes(&wasm).map_err(|error| error.to_string())?);
            Ok(())
        }
        _ => {
            // Uçbirimde her satır hemen görünsün, dosyaya yazarken biriksin.
            let output: Box<dyn std::io::Write + Send> =
                if stdout().is_terminal() { Box::new(stdout()) } else { Box::new(BufWriter::new(stdout())) };
            let mut runner = Runner::default();
            runner.lang = options.lang;
            runner.run(&wasm, Box::new(BufReader::new(stdin())), output, options.seed).map_err(|failure| {
                let _ = std::io::Write::flush(&mut stderr());
                match failure.position {
                    Some(start) if (start as usize) < source.len() => {
                        let length = source[start as usize..].chars().next().map_or(1, char::len_utf8) as u32;
                        // Hazır iletiyi olduğu gibi taşır.
                        let message = Message { code: Code::Form, args: vec![Arg::Plain(failure.message)] };
                        Diagnostic::new(Span { start, end: start + length }, message).render(&name, &source, options.lang)
                    }
                    _ => format!("{}: {}", Code::ErrorWord.with(&[], options.lang), failure.message),
                }
            })
        }
    }
}
