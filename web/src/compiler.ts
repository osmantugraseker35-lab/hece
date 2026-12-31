/** Derleyicinin kendisi de WebAssembly'dir; bu sınıf onunla metin alıp verir. */
export interface Problem {
  from: number;
  to: number;
  message: string;
  hint?: string;
}

interface Exports {
  memory: WebAssembly.Memory;
  girdi(length: number): number;
  cikti(): number;
  cikti_boyu(): number;
  derle(): number;
  wat(): void;
  konum(offset: number): number;
  hata_metni(code: number, a: bigint, b: bigint): void;
  kesir_metni(x: number): void;
  metin_kesri(): number;
  dil(en: number): void;
  durus_metni(): void;
  sin(x: number): number;
  cos(x: number): number;
  ln(x: number): number;
  us(x: number, y: number): number;
}

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export class Compiler {
  readonly raw: Exports;

  constructor(instance: WebAssembly.Instance) {
    this.raw = instance.exports as unknown as Exports;
  }

  /** Hata iletilerinin dili. */
  language(lang: 'en' | 'tr'): void {
    this.raw.dil(lang === 'en' ? 1 : 0);
  }

  /** `dur` iletisi: hazır işlevlerinki sayfanın diline çevrilir, programınki olduğu gibi kalır. */
  stopped(message: string): string {
    this.give(encoder.encode(message));
    this.raw.durus_metni();
    return this.text();
  }

  private give(bytes: Uint8Array): void {
    const at = this.raw.girdi(bytes.length);
    new Uint8Array(this.raw.memory.buffer, at, bytes.length).set(bytes);
  }

  private take(): Uint8Array<ArrayBuffer> {
    return new Uint8Array(this.raw.memory.buffer, this.raw.cikti(), this.raw.cikti_boyu()).slice();
  }

  private text(): string {
    return decoder.decode(this.take());
  }

  compile(source: string): { wasm: Uint8Array<ArrayBuffer> } | { problems: Problem[] } {
    this.give(encoder.encode(source));
    return this.raw.derle() ? { wasm: this.take() } : { problems: JSON.parse(this.text()) as Problem[] };
  }

  wat(wasm: Uint8Array): string {
    this.give(wasm);
    this.raw.wat();
    return this.text().replace(/\\u\{([0-9a-f]+)\}/g, (_, code: string) => String.fromCodePoint(parseInt(code, 16)));
  }

  /** Programın verdiği bayt konumunun düzenleyicideki yeri. */
  position(source: string, offset: number): number {
    this.give(encoder.encode(source));
    return this.raw.konum(offset);
  }

  fault(code: number, a: bigint, b: bigint): string {
    this.raw.hata_metni(code, a, b);
    return this.text();
  }

  showFloat(x: number): string {
    this.raw.kesir_metni(x);
    return this.text();
  }

  readFloat(text: string): number {
    this.give(encoder.encode(text));
    return this.raw.metin_kesri();
  }
}
