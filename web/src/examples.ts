const sources = import.meta.glob<string>('../../ornekler/*.hece', { query: '?raw', import: 'default', eager: true });
const inputs = import.meta.glob<string>('../../ornekler/*.girdi', { query: '?raw', import: 'default', eager: true });

/** Sözlükteki ad anahtarı. */
type Title = 'syllables' | 'tour' | 'shapes' | 'wordCount' | 'calculator' | 'queens' | 'life' | 'mandelbrot';

const TITLES: [file: string, title: Title][] = [
  ['hecele', 'syllables'],
  ['tanit', 'tour'],
  ['sekiller', 'shapes'],
  ['kelimeler', 'wordCount'],
  ['hesap', 'calculator'],
  ['vezirler', 'queens'],
  ['yasam', 'life'],
  ['mandelbrot', 'mandelbrot'],
];

export const examples = TITLES.map(([file, title]) => ({
  title,
  source: sources[`../../ornekler/${file}.hece`]!.replaceAll('\r\n', '\n'),
  input: (inputs[`../../ornekler/${file}.girdi`] ?? '').replaceAll('\r\n', '\n'),
}));
