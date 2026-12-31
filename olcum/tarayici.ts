/** Bir hece dosyasını tarayıcıdaki yoldan (V8) çalıştırır. */
import { readFileSync } from 'node:fs';

import { Compiler } from '../web/src/compiler.ts';
import { run } from '../web/src/run.ts';

const compiler = new Compiler(new WebAssembly.Instance(new WebAssembly.Module(readFileSync(new URL('../web/src/hece.wasm', import.meta.url))), {}));
const compiled = compiler.compile(readFileSync(process.argv[2]!, 'utf8'));
if (!('wasm' in compiled)) throw new Error(JSON.stringify(compiled.problems));
const failure = run(new WebAssembly.Module(compiled.wasm), compiler, '', console.log);
if (failure) throw new Error(failure.message);
