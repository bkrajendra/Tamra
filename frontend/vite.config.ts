import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  // The page templates are read from the crate that writes them.
  server: { fs: { allow: ['..'] } },
  // The page's content policy allows no data: addresses.
  // The licence list goes into the packages.
  build: { license: { fileName: 'licences.md' }, assetsInlineLimit: 0, chunkSizeWarningLimit: 800 },
});
