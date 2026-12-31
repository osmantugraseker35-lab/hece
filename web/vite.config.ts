import { defineConfig } from 'vite';

export default defineConfig({
  base: './',
  // Örnekler bir üst klasördeki asıl dosyalardan okunur.
  server: { fs: { allow: ['..'] } },
  worker: { format: 'es' },
});
