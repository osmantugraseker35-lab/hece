/** Örnekler tarayıcının kullandığı derleyici ve çalıştırıcıyla da komut satırındaki çıktıyı vermeli. */
import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

import { Compiler } from '../src/compiler.ts';
import { run } from '../src/run.ts';

const folder = new URL('../../ornekler/', import.meta.url);
const read = (name: string): string => readFileSync(new URL(name, folder), 'utf8').replaceAll('\r\n', '\n');
const module = new WebAssembly.Module(readFileSync(new URL('../src/hece.wasm', import.meta.url)));
const compiler = new Compiler(new WebAssembly.Instance(module, {}));

function result(source: string, input = ''): { output: string; failure: ReturnType<typeof run> } {
  const compiled = compiler.compile(source);
  assert.ok('wasm' in compiled, JSON.stringify(compiled));
  let output = '';
  const failure = run(new WebAssembly.Module(compiled.wasm), compiler, input, (line) => (output += `${line}\n`));
  return { output, failure };
}

for (const file of readdirSync(folder).filter((name) => name.endsWith('.hece'))) {
  test(file, () => {
    const input = file.replace('.hece', '.girdi');
    const found = result(read(file), existsSync(new URL(input, folder)) ? read(input) : '');
    assert.equal(found.failure, null);
    assert.equal(found.output, read(file.replace('.hece', '.cikti')));
  });
}

test('derleme hatası düzenleyicinin saydığı yerde', () => {
  const found = compiler.compile('sabit a = "😀"\nyaz(b)');
  assert.deepEqual(found, { problems: [{ from: 19, to: 20, message: '`b` tanımlı değil.' }] });
});

test('çalışma hataları', () => {
  assert.deepEqual(result('yaz(1)\nyaz(1 / 0)'), { output: '1\n', failure: { message: 'Sıfıra bölme.', offset: 11 } });
  assert.equal(result('sabit l = [1]\nyaz(l[-3])').failure?.message, '-3. öğe istendi, geçerli yerler 0 ile 0 arası.');
  assert.equal(result('dur("olmadı 😀")').failure?.message, 'olmadı 😀');
  assert.match(result('işlev f(n: tam) -> tam { 1 + f(n + 1) }\nyaz(f(0))').failure!.message, /^Özyineleme çok derin/);
});

test('uzun metinler belleği büyütür', () => {
  const long = 'ğ'.repeat(200_000);
  assert.equal(result('yaz(oku().yoksa("").uzunluk())\nyaz(oku())', long).output, '200000\nYok\n');
  assert.equal(result('yaz("ab".tekrarla(100000).uzunluk())').output, '200000\n');
});

test('sayılar komut satırındaki gibi yazılır', () => {
  assert.equal(result('yaz(1e21)\nyaz(0.1 + 0.2)\nyaz(üs(2.0, 0.5))\nyaz(kesir("1.5"))').output, '1e21\n0.30000000000000004\n1.4142135623730951\nVar(1.5)\n');
});
