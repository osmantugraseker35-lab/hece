import type { Compiler } from './compiler.ts';

export interface Failure {
  message: string;
  /** Kaynaktaki bayt konumu. */
  offset?: number;
}

const STOP = 5;
const PAGE = 1 << 16;

class Stopped extends Error {
  readonly failure: Failure;

  constructor(failure: Failure) {
    super(failure.message);
    this.failure = failure;
  }
}

/** Derlenmiş programı çalıştırır. Komut satırındaki çalıştırıcının tarayıcıdaki karşılığı. */
export function run(module: WebAssembly.Module, compiler: Compiler, input: string, write: (line: string) => void): Failure | null {
  const lines = input === '' ? [] : input.replace(/\r?\n$/, '').split(/\r?\n/);
  const started = performance.now();
  let next = 0;
  let memory: WebAssembly.Memory;

  // Metinler bellekte harf başına dört bayttır.
  const read = (length: number): string => {
    const codes = new Uint32Array(memory.buffer, 0, length);
    let text = '';
    for (let at = 0; at < length; at += 4096) text += String.fromCodePoint(...codes.subarray(at, Math.min(at + 4096, length)));
    return text;
  };
  const give = (text: string): number => {
    const codes = Uint32Array.from(text, (letter) => letter.codePointAt(0)!);
    const missing = codes.byteLength - memory.buffer.byteLength;
    if (missing > 0) memory.grow(Math.ceil(missing / PAGE));
    new Uint32Array(memory.buffer, 0, codes.length).set(codes);
    return codes.length;
  };

  const instance = new WebAssembly.Instance(module, {
    hece: {
      yaz: (length: number) => write(read(length)),
      oku: () => (next < lines.length ? give(lines[next++]!) : -1),
      hata: (code: number, offset: number, a: bigint, b: bigint) => {
        throw new Stopped({ message: code === STOP ? compiler.stopped(read(Number(a))) : compiler.fault(code, a, b), offset });
      },
      kesir_metni: (x: number) => give(compiler.showFloat(x)),
      metin_kesri: (length: number) => compiler.readFloat(read(length)),
      rastgele: Math.random,
      zaman: () => performance.now() - started,
      sin: compiler.raw.sin,
      cos: compiler.raw.cos,
      ln: compiler.raw.ln,
      us: compiler.raw.us,
    },
  });
  memory = instance.exports.bellek as WebAssembly.Memory;
  try {
    (instance.exports.basla as () => void)();
    return null;
  } catch (error) {
    if (error instanceof Stopped) return error.failure;
    if (error instanceof RangeError || (error as Error).name === 'InternalError') {
      return { message: 'Özyineleme çok derin, işlev kendini durmadan çağırıyor olabilir.' };
    }
    if (error instanceof WebAssembly.RuntimeError && /too large|memory/.test(error.message)) return { message: 'Bellek yetmedi.' };
    throw error;
  }
}
