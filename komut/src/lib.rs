//! Derlenmiş programı wasmtime ile çalıştırır.

use std::io::{BufRead, Write};
use std::time::{Instant, SystemTime};

use hece::emit::Fault;
use hece::message::{Code, Lang};
use hece::number;
use wasmtime::{Caller, Collector, Config, Engine, Extern, Linker, Module, Store, Trap};

/// Derin özyineleme için. Çalıştıran iş parçacığının yığını bundan büyük olmalı.
const WASM_STACK: usize = 64 << 20;
pub const THREAD_STACK: usize = 96 << 20;

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    /// Kaynaktaki bayt konumu.
    pub position: Option<u32>,
}

struct Host {
    input: Box<dyn BufRead + Send>,
    output: Box<dyn Write + Send>,
    failure: Option<Failure>,
    random: u64,
    started: Instant,
    lang: Lang,
}

type Call<'a> = Caller<'a, Host>;

fn memory(caller: &mut Call) -> wasmtime::Memory {
    caller.get_export("bellek").and_then(Extern::into_memory).expect("üretilen modülde bellek var")
}

fn read_text(caller: &mut Call, length: i32) -> String {
    let memory = memory(caller);
    let bytes = &memory.data(&caller)[..length as usize * 4];
    let code = |word: &[u8]| u32::from_le_bytes(word.try_into().unwrap());
    bytes.as_chunks::<4>().0.iter().map(|word| char::from_u32(code(word)).unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

fn write_text(caller: &mut Call, text: &str) -> wasmtime::Result<i32> {
    let bytes: Vec<u8> = text.chars().flat_map(|c| (c as u32).to_le_bytes()).collect();
    let memory = memory(caller);
    let missing = bytes.len().saturating_sub(memory.data_size(&caller));
    if missing > 0 {
        memory.grow(&mut *caller, missing.div_ceil(1 << 16) as u64)?;
    }
    memory.write(&mut *caller, 0, &bytes)?;
    Ok(bytes.len() as i32 / 4)
}

fn link(engine: &Engine) -> wasmtime::Result<Linker<Host>> {
    let mut linker = Linker::new(engine);
    linker.func_wrap("hece", "yaz", |mut caller: Call, length: i32| -> wasmtime::Result<()> {
        let mut text = read_text(&mut caller, length);
        text.push('\n');
        Ok(caller.data_mut().output.write_all(text.as_bytes())?)
    })?;
    linker.func_wrap("hece", "oku", |mut caller: Call| -> wasmtime::Result<i32> {
        let host = caller.data_mut();
        host.output.flush()?;
        let mut line = Vec::new();
        if host.input.read_until(b'\n', &mut line)? == 0 {
            return Ok(-1);
        }
        let line = String::from_utf8_lossy(&line);
        write_text(&mut caller, line.trim_end_matches(['\n', '\r']))
    })?;
    linker.func_wrap("hece", "hata", |mut caller: Call, code: i32, position: i32, a: i64, b: i64| -> wasmtime::Result<()> {
        let fault = Fault::from_code(code).expect("derleyici yalnızca bilinen hataları üretir");
        let message = if fault == Fault::Stop { read_text(&mut caller, a as i32) } else { String::new() };
        caller.data_mut().failure =
            Some(Failure { message: fault.text(a, b, &message, caller.data().lang), position: Some(position as u32) });
        Err(wasmtime::Error::msg("hata"))
    })?;
    linker.func_wrap("hece", "kesir_metni", |mut caller: Call, x: f64| write_text(&mut caller, &number::show(x)))?;
    linker.func_wrap("hece", "metin_kesri", |mut caller: Call, length: i32| number::read(&read_text(&mut caller, length)))?;
    linker.func_wrap("hece", "rastgele", |mut caller: Call| {
        // splitmix64
        let host = caller.data_mut();
        host.random = host.random.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = host.random;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    })?;
    linker.func_wrap("hece", "zaman", |caller: Call| caller.data().started.elapsed().as_secs_f64() * 1000.0)?;
    linker.func_wrap("hece", "sin", |x: f64| libm::sin(x))?;
    linker.func_wrap("hece", "cos", |x: f64| libm::cos(x))?;
    linker.func_wrap("hece", "ln", |x: f64| libm::log(x))?;
    linker.func_wrap("hece", "us", |x: f64, y: f64| libm::pow(x, y))?;
    Ok(linker)
}

pub struct Runner {
    engine: Engine,
    linker: Linker<Host>,
    /// Çalışma hatalarının dili.
    pub lang: Lang,
}

impl Default for Runner {
    fn default() -> Self {
        let mut config = Config::new();
        config
            .wasm_function_references(true)
            .wasm_gc(true)
            .collector(Collector::Copying)
            .async_stack_size(THREAD_STACK)
            .max_wasm_stack(WASM_STACK);
        let engine = Engine::new(&config).expect("sabit ayarlar geçerli");
        let linker = link(&engine).expect("adlar farklı");
        Runner { engine, linker, lang: Lang::Tr }
    }
}

impl Runner {
    /// `seed` verilmezse `rastgele()` her çalıştırmada başka sayı üretir.
    pub fn run(
        &self,
        wasm: &[u8],
        input: Box<dyn BufRead + Send>,
        output: Box<dyn Write + Send>,
        seed: Option<u64>,
    ) -> Result<(), Failure> {
        let random = seed.unwrap_or_else(|| SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_nanos() as u64));
        let mut store = Store::new(&self.engine, Host { input, output, failure: None, random, started: Instant::now(), lang: self.lang });
        let result = Module::new(&self.engine, wasm)
            .and_then(|module| self.linker.instantiate(&mut store, &module))
            .and_then(|instance| instance.get_typed_func::<(), ()>(&mut store, "basla"))
            .and_then(|start| start.call(&mut store, ()));
        let host = store.data_mut();
        let flushed = host.output.flush();
        let Err(error) = result else {
            return flushed.map_err(|error| Failure { message: Code::OutputFailed.with(&[&error.to_string()], self.lang), position: None });
        };
        if let Some(failure) = host.failure.take() {
            return Err(failure);
        }
        let message = match error.downcast_ref::<Trap>() {
            Some(Trap::StackOverflow) => Code::TooDeep.with(&[], self.lang),
            Some(Trap::AllocationTooLarge) => Code::OutOfMemory.with(&[], self.lang),
            _ if error.is::<wasmtime::GcHeapOutOfMemory<()>>() => Code::OutOfMemory.with(&[], self.lang),
            _ if error.is::<std::io::Error>() => Code::IoFailed.with(&[&error.to_string()], self.lang),
            _ => Code::CompilerBug.with(&[&format!("{error:#}")], self.lang),
        };
        Err(Failure { message, position: None })
    }
}
