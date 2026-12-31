const sources = import.meta.glob<string>('../../ornekler/*.hece', { query: '?raw', import: 'default', eager: true });
const inputs = import.meta.glob<string>('../../ornekler/*.girdi', { query: '?raw', import: 'default', eager: true });

const TITLES: [file: string, title: string][] = [
  ['hecele', 'Hecelere ayırma'],
  ['tanit', 'Dilin kısa turu'],
  ['sekiller', 'Şekiller: çeşit ve seç'],
  ['kelimeler', 'Kelime sayma'],
  ['hesap', 'Hesap makinesi'],
  ['vezirler', 'N vezir'],
  ['yasam', 'Yaşam Oyunu'],
  ['mandelbrot', 'Mandelbrot'],
];

export const examples = TITLES.map(([file, title]) => ({
  title,
  source: sources[`../../ornekler/${file}.hece`]!.replaceAll('\r\n', '\n'),
  input: (inputs[`../../ornekler/${file}.girdi`] ?? '').replaceAll('\r\n', '\n'),
}));
