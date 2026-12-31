import { HighlightStyle, indentService, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import { tags } from '@lezer/highlight';

const KEYWORDS = new Set(
  'işlev değişken sabit eğer değilse sürece her içinde dön kır atla yapı çeşit seç ve veya değil'.split(' '),
);

interface State {
  /** İçinde bulunulan metinler; sayı, açık `{` adedidir. */
  braces: number[];
  inText: boolean;
}

export const hece = StreamLanguage.define<State>({
  name: 'hece',
  startState: () => ({ braces: [], inText: false }),
  copyState: (state) => ({ ...state, braces: [...state.braces] }),
  token(stream, state) {
    // Metin satır sonunu geçemez.
    if (stream.sol()) {
      state.inText = false;
      state.braces = [];
    }
    if (state.inText) {
      while (!stream.eol()) {
        const c = stream.next();
        if (c === '\\') stream.next();
        else if (c === '"') {
          state.inText = false;
          break;
        } else if (c === '{') {
          stream.backUp(1);
          if (stream.current() === '') {
            stream.next();
            state.braces.push(0);
            state.inText = false;
            return 'escape';
          }
          break;
        }
      }
      return 'string';
    }
    if (stream.eatSpace()) return null;
    if (stream.match('//')) {
      stream.skipToEnd();
      return 'comment';
    }
    if (stream.match(/^\d[\d_]*(\.\d[\d_]*)?(e[+-]?\d+)?/)) return 'number';
    const word = stream.match(/^[\p{L}_][\p{L}\p{N}_]*/u) as RegExpMatchArray | null;
    if (word) {
      if (KEYWORDS.has(word[0])) return 'keyword';
      if (word[0] === 'doğru' || word[0] === 'yanlış') return 'bool';
      if (/^\p{Lu}/u.test(word[0])) return 'typeName';
      return stream.peek() === '(' ? 'variableName.function' : 'variableName';
    }
    const c = stream.next();
    const depth = state.braces.length - 1;
    if (c === '"') state.inText = true;
    else if (c === '{' && depth >= 0) state.braces[depth]! += 1;
    else if (c === '}' && depth >= 0) {
      if (state.braces[depth] === 0) {
        state.braces.pop();
        state.inText = true;
        return 'escape';
      }
      state.braces[depth]! -= 1;
    }
    return c === '"' ? 'string' : 'operator';
  },
  languageData: { commentTokens: { line: '//' }, indentOnInput: /^\s*[})\]]$/, closeBrackets: { brackets: ['(', '[', '{', '"'] } },
  tokenTable: { bool: tags.bool, escape: tags.escape },
});

/** Satır açık ayraçla bitiyorsa içeri, kapananla başlıyorsa dışarı. */
export const indentation = indentService.of((context, pos) => {
  const before = context.lineAt(pos, -1);
  const next = context.lineAt(pos, 1);
  const previous = next.from < pos ? before : context.lineAt(Math.max(0, next.from - 1), -1);
  const opened = /[{([]\s*(\/\/.*)?$/.test(previous.text.slice(0, pos - previous.from)) ? context.unit : 0;
  const closed = /^\s*[})\]]/.test(context.textAfterPos(pos, 1)) ? context.unit : 0;
  return Math.max(0, context.countColumn(previous.text, previous.text.search(/\S|$/)) + opened - closed);
});

export const colors = syntaxHighlighting(
  HighlightStyle.define([
    { tag: tags.keyword, class: 'c-keyword' },
    { tag: [tags.string], class: 'c-text' },
    { tag: [tags.number, tags.bool], class: 'c-number' },
    { tag: tags.comment, class: 'c-comment' },
    { tag: tags.typeName, class: 'c-type' },
    { tag: tags.escape, class: 'c-hole' },
  ]),
);
