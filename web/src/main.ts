import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, indentOnInput, indentUnit } from '@codemirror/language';
import { lintKeymap, setDiagnostics } from '@codemirror/lint';
import { EditorState, Prec } from '@codemirror/state';
import { drawSelection, EditorView, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers } from '@codemirror/view';

import { Compiler, type Problem } from './compiler.ts';
import { complete } from './complete.ts';
import { examples } from './examples.ts';
import wasmUrl from './hece.wasm?url';
import { keeper } from './kayitlar.ts';
import { colors, hece, indentation } from './language.ts';
import { fromHash, toHash, type Program } from './share.ts';
import './tema.ts';
import type { Job, News } from './worker.ts';

const find = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;
const runButton = find<HTMLButtonElement>('calistir');
const shareButton = find<HTMLButtonElement>('paylas');
const picker = find<HTMLSelectElement>('ornek');
const status = find('durum');
const output = find('cikti');
const compiled = find('derlenmis');
const input = find<HTMLTextAreaElement>('girdi');
const tabs = [find<HTMLButtonElement>('sekme-cikti'), find<HTMLButtonElement>('sekme-derlenmis')];

const SAVED = 'hece.program';
const compilerModule = WebAssembly.compileStreaming(fetch(wasmUrl));
let compiler: Compiler;
let worker: Worker | null = null;
let checking: ReturnType<typeof setTimeout> | undefined;
/** Açılışta yüklenen program kullanıcının değişikliği sayılmaz, kayıtlı olanı ezmez. */
let opening = true;

const editor = new EditorView({
  parent: find('duzenleyici'),
  state: EditorState.create({
    extensions: [
      Prec.highest(keymap.of([{ key: 'Mod-Enter', run: () => (start(), true) }])),
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      drawSelection(),
      indentUnit.of('  '),
      indentOnInput(),
      bracketMatching(),
      closeBrackets(),
      autocompletion({ override: [complete], icons: false }),
      hece,
      indentation,
      colors,
      EditorView.contentAttributes.of({ 'aria-label': 'Program metni', autocapitalize: 'off' }),
      EditorView.updateListener.of((update) => {
        if (update.docChanged && !opening) changed();
      }),
      keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...historyKeymap, ...completionKeymap, ...lintKeymap, indentWithTab]),
    ],
  }),
});

const source = (): string => editor.state.doc.toString();

function save(): void {
  try {
    localStorage.setItem(SAVED, JSON.stringify({ source: source(), input: input.value } satisfies Program));
  } catch {
    // Depolama kapalıysa program yalnızca bu sekmede yaşar.
  }
}

function saved(): Program | null {
  try {
    const program = JSON.parse(localStorage.getItem(SAVED) ?? 'null') as Program | null;
    return typeof program?.source === 'string' && typeof program.input === 'string' ? program : null;
  } catch {
    return null;
  }
}

function load(program: Program): void {
  // Tek değişiklik olarak uygulanır, geri alınca önceki program döner.
  editor.dispatch({ changes: { from: 0, to: editor.state.doc.length, insert: program.source }, selection: { anchor: 0 }, scrollIntoView: true });
  input.value = program.input;
}

function changed(): void {
  clearTimeout(checking);
  checking = setTimeout(() => {
    // Adres artık bu programı göstermiyor.
    if (location.hash) window.history.replaceState(null, '', location.pathname);
    save();
    check();
  }, 300);
}

// Sekme yazdıktan hemen sonra kapanırsa bekleyen değişiklik kaybolmasın.
addEventListener('pagehide', () => {
  if (checking === undefined) return;
  clearTimeout(checking);
  save();
});

function mark(problems: Problem[]): void {
  const length = editor.state.doc.length;
  const diagnostics = problems.map(({ from, to, message, hint }) => ({
    from: Math.min(from, length),
    to: Math.min(to, length),
    severity: 'error' as const,
    message: hint ? `${message}\n${hint}` : message,
  }));
  editor.dispatch(setDiagnostics(editor.state, diagnostics));
}

/** Derler, hataları işaretler. Hata yoksa modülü verir. */
function check(): Uint8Array<ArrayBuffer> | null {
  if (!compiler) return null;
  const result = compiler.compile(source());
  if ('problems' in result) {
    mark(result.problems);
    return null;
  }
  mark([]);
  if (!compiled.hidden) showCompiled(result.wasm);
  return result.wasm;
}

function line(text: string, name?: string): HTMLSpanElement {
  const element = document.createElement('span');
  element.textContent = `${text}\n`;
  if (name) element.className = name;
  return element;
}

function describe(problem: { message: string; hint?: string | undefined; at?: number | undefined }): void {
  const element = line('', 'hata');
  if (problem.at === undefined) {
    element.textContent = `${problem.message}\n`;
  } else {
    const at = Math.min(problem.at, editor.state.doc.length);
    const jump = document.createElement('button');
    jump.type = 'button';
    jump.textContent = `${editor.state.doc.lineAt(at).number}. satır`;
    jump.addEventListener('click', () => {
      editor.dispatch({ selection: { anchor: Math.min(at, editor.state.doc.length) }, scrollIntoView: true });
      editor.focus();
    });
    element.replaceChildren(jump, `: ${problem.message}\n`);
  }
  output.append(element);
  if (problem.hint) output.append(line(problem.hint, 'ipucu'));
}

function finish(text: string): void {
  worker?.terminate();
  worker = null;
  runButton.textContent = (document.documentElement.lang === "en" ? "Run" : 'Çalıştır');
  status.textContent = text;
}

const milliseconds = (time: number): string => `${time.toLocaleString('tr', { maximumFractionDigits: time < 10 ? 1 : 0 })} ms`;

async function start(): Promise<void> {
  if (worker) return finish('Durduruldu');
  if (!compiler) return;
  select(0);
  output.replaceChildren();
  const text = source();
  const before = performance.now();
  const result = compiler.compile(text);
  const compileTime = performance.now() - before;
  if ('problems' in result) {
    mark(result.problems);
    for (const problem of result.problems) describe({ ...problem, at: problem.from });
    status.textContent = `${result.problems.length} hata`;
    return;
  }
  mark([]);
  if (!WebAssembly.validate(result.wasm)) {
    describe({ message: "Bu tarayıcı WebAssembly'nin çöp toplayıcısını desteklemiyor. Chrome 119, Firefox 120, Safari 18.2 ve sonrası gerekir." });
    return;
  }
  status.textContent = (document.documentElement.lang === "en" ? "Running" : 'Çalışıyor');
  runButton.textContent = 'Durdur';
  const current = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' });
  worker = current;
  current.onerror = (event) => {
    describe({ message: event.message });
    finish('Hata');
  };
  current.onmessage = ({ data }: MessageEvent<News>) => {
    if (worker !== current) return;
    if (data.kind === 'output') {
      output.append(data.text);
      return;
    }
    if (data.failure) {
      const { message, offset } = data.failure;
      describe({ message, at: offset === undefined ? undefined : compiler.position(text, offset) });
    }
    finish(data.failure ? 'Program durdu' : `derleme ${milliseconds(compileTime)}, çalışma ${milliseconds(data.time)}`);
  };
  const job: Job = { compiler: await compilerModule, wasm: result.wasm, input: input.value };
  current.postMessage(job);
}

/** Modülün tamamından yalnızca kaynaktaki işlevler gösterilir, hazır işlevler çok yer tutar. */
function showCompiled(wasm: Uint8Array): void {
  const names = new Set(['ana', ...Array.from(source().matchAll(/işlev\s+([\p{L}_][\p{L}\p{N}_]*)/gu), (match) => match[1]!)]);
  const functions = compiler.wat(wasm).split(/^(?= {2}\(func )/m).slice(1);
  const own = functions.filter((text) => names.has(/\(@name "([^"]+)"\)|\$"?([\p{L}_][\p{L}\p{N}_]*)/u.exec(text)?.slice(1).find(Boolean) ?? ''));
  const size = (wasm.length / 1024).toLocaleString('tr', { maximumFractionDigits: 1 });
  const code = own.map((text) => text.replace(/^ {2}/gm, '').replace(/\n(@custom|\(data|\(elem)[\s\S]*$/, '').trimEnd()).join('\n\n');
  compiled.replaceChildren(line(`Modülün tamamı ${size} KB. Hazır işlevler gösterilmiyor.\n`, 'ipucu'), code);
}

function select(index: number): void {
  tabs.forEach((tab, i) => {
    tab.setAttribute('aria-selected', String(i === index));
    tab.tabIndex = i === index ? 0 : -1;
  });
  output.hidden = index !== 0;
  compiled.hidden = index !== 1;
}

function openCompiled(): void {
  select(1);
  compiled.textContent = '';
  if (compiler && !check()) compiled.textContent = (document.documentElement.lang === "en" ? "Fix the program errors first." : 'Program hatalı, önce onu düzelt.');
}

tabs[0]!.addEventListener('click', () => select(0));
tabs[1]!.addEventListener('click', openCompiled);
for (const [i, tab] of tabs.entries()) {
  tab.addEventListener('keydown', (event) => {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
    tabs[1 - i]!.focus();
    tabs[1 - i]!.click();
  });
}
runButton.addEventListener('click', () => void start());
input.addEventListener('input', changed);

for (const [i, example] of examples.entries()) picker.add(new Option(example.title, String(i)));
/** Seçim kutusu ekrandaki programı gösterir. Örnek değilse adı en üstte yazar. */
let shown = '';
function name(title: string): void {
  picker.querySelector('option:disabled')?.remove();
  const own = new Option(title, '', true, true);
  own.disabled = true;
  picker.add(own, 0);
  shown = '';
}

const kept = keeper<Program>({
  key: 'hece',
  extension: '.hece',
  accept: '.hece,.txt,text/plain',
  suggest: document.documentElement.lang === 'en' ? 'my-program' : 'programım',
  current: () => ({ source: source(), input: input.value }),
  open: (program, title) => {
    if (worker) finish('');
    load(program);
    name(title);
    output.replaceChildren();
    status.textContent = '';
  },
  toFile: (program) => program.source,
  fromFile: (text) => ({ source: text, input: '' }),
});
shareButton.before(...kept.buttons);

picker.addEventListener('change', () => {
  const wanted = picker.value;
  picker.value = shown;
  kept.leave(() => {
    if (worker) finish('');
    shown = picker.value = wanted;
    load(examples[Number(wanted)]!);
    kept.forget();
    void start();
  });
});

shareButton.addEventListener('click', async () => {
  window.history.replaceState(null, '', await toHash({ source: source(), input: input.value }));
  let copied = true;
  try {
    await navigator.clipboard.writeText(location.href);
  } catch {
    copied = false;
  }
  shareButton.textContent = copied ? (document.documentElement.lang === "en" ? "Copied" : 'Kopyalandı') : 'Adresi elle kopyala';
  setTimeout(() => (shareButton.textContent = (document.documentElement.lang === "en" ? "Copy link" : 'Bağlantıyı kopyala')), 2000);
});

const shared = await fromHash(location.hash);
const first = shared ?? saved() ?? examples[0]!;
const same = examples.findIndex((example) => example.source === first.source);
if (same < 0) {
  name(shared ? (document.documentElement.lang === "en" ? "Shared program" : 'Paylaşılan program') : (document.documentElement.lang === "en" ? "Last edited" : 'Son yazdığın'));
} else {
  shown = picker.value = String(same);
}
load(first);
if (same >= 0) kept.forget();
opening = false;

try {
  compiler = new Compiler(await WebAssembly.instantiate(await compilerModule, {}));
  check();
  // Bağlantıyla gelen programı çalıştırmak, onu açanın kararı.
  if (!shared) void start();
} catch (error) {
  describe({ message: `Derleyici yüklenemedi: ${(error as Error).message}` });
}
