import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { resolve } from 'node:path';

const root = import.meta.dirname;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      '@site': resolve(root, 'src'),
      '@ui': resolve(root, '../../packages/ui/src'),
      '@art': resolve(root, '../../packages/art/src'),
    },
  },
  server: { port: 4321, strictPort: true, fs: { allow: [resolve(root, '../..')] } },
  build: { target: 'es2022' },
});
