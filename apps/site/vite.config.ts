import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const root = import.meta.dirname;
const repo = resolve(root, '../..');

interface Brand {
  name: string;
  tagline: string;
}

const escapeHtml = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

/**
 * Site helpers:
 * - fills __BRAND_NAME__ and __BRAND_TAGLINE__ in index.html from brand.json, so a rename stays one commit;
 * - watches sibling package folders whose files can appear while the dev server runs (the font build output,
 *   new pixel icon components, new scenes), so the site's glob imports pick them up without a restart.
 */
function flowshipSite(): Plugin {
  const readBrand = (): Brand => JSON.parse(readFileSync(resolve(repo, 'brand.json'), 'utf8')) as Brand;
  return {
    name: 'flowship-site',
    transformIndexHtml: {
      order: 'pre',
      handler(html) {
        const brand = readBrand();
        return html.replaceAll('__BRAND_NAME__', escapeHtml(brand.name)).replaceAll('__BRAND_TAGLINE__', escapeHtml(brand.tagline));
      },
    },
    configureServer(server) {
      server.watcher.add([
        resolve(repo, 'packages/font'),
        resolve(repo, 'packages/ui/src/icons'),
        resolve(repo, 'packages/ui/src/components'),
        resolve(repo, 'packages/art/src'),
      ]);
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), flowshipSite()],
  resolve: {
    alias: {
      '@site': resolve(root, 'src'),
      '@ui': resolve(root, '../../packages/ui/src'),
      '@art': resolve(root, '../../packages/art/src'),
    },
  },
  server: { port: 4321, strictPort: true, fs: { allow: [repo] } },
  build: {
    target: 'es2022',
    // Three pages: the site, and the privacy policy and the terms at their own addresses (/privacy, /terms).
    rollupOptions: {
      input: {
        main: resolve(root, 'index.html'),
        privacy: resolve(root, 'privacy/index.html'),
        terms: resolve(root, 'terms/index.html'),
      },
    },
  },
});
