#![allow(dead_code)]

pub mod uretec;
pub mod yorumlayici;

use std::io::{Cursor, Write};
use std::sync::{Arc, Mutex};

use calistirici::{Failure, Runner, THREAD_STACK};

#[derive(Clone, Default)]
pub struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Programın yazdıkları ve bittiği hata.
pub fn run(runner: &Runner, wasm: &[u8], input: &str) -> (String, Option<Failure>) {
    let output = Captured::default();
    let result = runner.run(wasm, Box::new(Cursor::new(input.to_string())), Box::new(output.clone()), Some(1));
    let text = String::from_utf8(output.0.lock().unwrap().clone()).unwrap();
    (text, result.err())
}

/// Test iş parçacıklarının yığını özyineleme sınırından küçüktür.
pub fn with_stack<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    match std::thread::Builder::new().stack_size(THREAD_STACK).spawn(work).unwrap().join() {
        Ok(value) => value,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}
