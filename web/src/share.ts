export interface Program {
  source: string;
  input: string;
}

async function through(bytes: Uint8Array<ArrayBuffer>, stream: CompressionStream | DecompressionStream): Promise<Uint8Array<ArrayBuffer>> {
  return new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer());
}

/** Program adresin `#` kısmında durur, sunucuya gitmez. */
export async function toHash(program: Program): Promise<string> {
  const bytes = new TextEncoder().encode(JSON.stringify([program.source, program.input]));
  const packed = await through(bytes, new CompressionStream('deflate-raw'));
  let binary = '';
  for (const byte of packed) binary += String.fromCharCode(byte);
  return `#p=${btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '')}`;
}

/** Bozuk bağlantıda `null`. */
export async function fromHash(hash: string): Promise<Program | null> {
  if (!hash.startsWith('#p=')) return null;
  try {
    const binary = atob(hash.slice(3).replaceAll('-', '+').replaceAll('_', '/'));
    const packed = Uint8Array.from(binary, (letter) => letter.charCodeAt(0));
    const parts: unknown = JSON.parse(new TextDecoder().decode(await through(packed, new DecompressionStream('deflate-raw'))));
    if (!Array.isArray(parts)) return null;
    const [source, input] = parts as unknown[];
    return typeof source === 'string' && typeof input === 'string' ? { source, input } : null;
  } catch {
    return null;
  }
}
