import { Compiler } from './compiler.ts';
import type { Failure } from './run.ts';
import { run } from './run.ts';

export interface Job {
  /** Derleyici ilk işte gelir, sonrakiler onu kullanır. */
  compiler: WebAssembly.Module;
  wasm: Uint8Array<ArrayBuffer>;
  input: string;
  lang: 'en' | 'tr';
}

export type News = { kind: 'output'; text: string } | { kind: 'end'; failure: Failure | null; time: number };

const LIMIT = 2_000_000;
const send = (news: News): void => self.postMessage(news);

self.onmessage = async ({ data }: MessageEvent<Job>) => {
  const compiler = new Compiler(await WebAssembly.instantiate(data.compiler, {}));
  compiler.language(data.lang);
  let waiting = '';
  let total = 0;
  let sent = performance.now();
  const flush = (): void => {
    if (waiting !== '') send({ kind: 'output', text: waiting });
    waiting = '';
    sent = performance.now();
  };

  let failure: Failure | null;
  let time = 0;
  try {
    const module = await WebAssembly.compile(data.wasm);
    const started = performance.now();
    failure = run(module, compiler, data.input, (line) => {
      waiting += `${line}\n`;
      total += line.length + 1;
      if (total > LIMIT) throw new Error('Çıktı iki milyon harfi geçti, program durduruldu.');
      if (waiting.length > 20_000 || performance.now() - sent > 50) flush();
    });
    time = performance.now() - started;
  } catch (error) {
    failure = { message: (error as Error).message };
  }
  flush();
  send({ kind: 'end', failure, time });
};
