use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hece")).args(args).output().unwrap()
}

fn text(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).unwrap()
}

#[test]
fn english_by_default_turkish_on_request() {
    let folder = std::env::temp_dir().join(format!("hece-dil-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.hece").to_str().unwrap().to_owned();
    std::fs::write(&file, "yaz(1)\n").unwrap();

    assert!(text(&run(&[]).stderr).starts_with("Usage:\n  hece <file.hece>"));
    assert!(text(&run(&["--lang", "tr"]).stderr).starts_with("Kullanım:\n  hece <dosya.hece>"));
    assert_eq!(text(&run(&["--lang", "de"]).stderr), "--lang needs `tr` or `en`\n");
    assert!(text(&run(&["--nope"]).stderr).starts_with("There is no option `--nope`."));
    assert!(text(&run(&["--nope", "--lang", "tr"]).stderr).starts_with("`--nope` diye bir seçenek yok."));
    for check in ["check", "denetle"] {
        assert_eq!(run(&[check, &file]).status.code(), Some(0));
    }
    let wasm = folder.join("a.wasm").to_str().unwrap().to_owned();
    assert_eq!(run(&["compile", &file, "-o", &wasm]).status.code(), Some(0));
    assert_eq!(text(&run(&[&file, "--seed", "1"]).stdout), "1\n");
    assert_eq!(text(&run(&[&file, "--tohum", "1"]).stdout), "1\n");
    std::fs::remove_dir_all(folder).unwrap();
}

/// `cargo install --git` depoda bu adla ilk bulduğunu kurar, masaüstü paketi sayfa derlenmeden kurulamaz.
#[test]
fn package_name_differs_from_the_desktop_one() {
    let desktop = include_str!("../../masaustu/Cargo.toml");
    let name = desktop.lines().find(|line| line.starts_with("name =")).unwrap();
    assert_ne!(name, format!("name = \"{}\"", env!("CARGO_PKG_NAME")));
}
