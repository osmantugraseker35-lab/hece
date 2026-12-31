import { copyFileSync } from 'node:fs';

const built = new URL('../target/wasm32-unknown-unknown/tarayici/hece_tarayici.wasm', import.meta.url);
copyFileSync(built, new URL('src/hece.wasm', import.meta.url));
