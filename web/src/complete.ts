import type { Completion, CompletionContext, CompletionResult } from '@codemirror/autocomplete';

import prelude from '../../derleyici/src/hazir.hece?raw';

const words: Completion[] = 'işlev değişken sabit eğer değilse sürece her içinde dön kır atla yapı çeşit seç ve veya değil doğru yanlış tam kesir mantık metin hiç'
  .split(' ')
  .map((label) => ({ label, type: 'keyword' }));

const functions: Completion[] = Array.from(prelude.matchAll(/^(?:yerleşik )?işlev ([^\W_][\p{L}\p{N}_]*|[\p{L}][\p{L}\p{N}_]*)(?:<[^>]*>)?(\([^\n{]*)/gmu), (match) => ({
  label: match[1]!,
  detail: match[2]!.trim(),
  type: 'function',
}));

/** Türkçe klavyesi olmayan `eger` yazınca da `eğer` çıksın. */
const plain = (text: string): string =>
  text.replace(/[çğıöşüÇĞİÖŞÜ]/g, (letter) => 'cgiosuCGIOSU'['çğıöşüÇĞİÖŞÜ'.indexOf(letter)]!).toLowerCase();

export function complete(context: CompletionContext): CompletionResult | null {
  const word = context.matchBefore(/[\p{L}_][\p{L}\p{N}_]*/u);
  if (!word || (word.text.length < 2 && !context.explicit)) return null;
  const names = new Set(context.state.doc.toString().match(/[\p{L}_][\p{L}\p{N}_]{2,}/gu));
  names.delete(word.text);
  const known = [...words, ...functions];
  known.forEach(({ label }) => names.delete(label));
  const typed = plain(word.text);
  const options = [...known, ...Array.from(names, (label): Completion => ({ label }))].filter(({ label }) => plain(label).startsWith(typed));
  return { from: word.from, options, filter: false };
}
