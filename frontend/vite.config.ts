import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [react()],
  // The page's content policy allows no data: addresses.
  build: { assetsInlineLimit: 0, chunkSizeWarningLimit: 800 },
});
