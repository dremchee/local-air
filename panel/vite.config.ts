import { readFileSync } from 'node:fs';

import vue from '@vitejs/plugin-vue';
import { defineConfig } from 'vite';

const preview = 'http://127.0.0.1:18080';
const devOrigin = 'http://127.0.0.1:5173';

export default defineConfig({
  root: 'web',
  publicDir: false,
  plugins: [
    vue(),
    {
      name: 'runtime-notices',
      apply: 'build',
      enforce: 'post',
      generateBundle(_, bundle) {
        const js = bundle['app.js'];
        if (js?.type !== 'chunk') this.error('Missing app.js');
        const notices = ['vue', 'vue-router', '@lucide/vue'].map((name) =>
          readFileSync(`node_modules/${name}/LICENSE`, 'utf8'),
        );
        js.code = '/*!\n' + notices.join('\n') + '\n*/\n' + js.code;
      },
    },
  ],
  define: {
    __VUE_OPTIONS_API__: false,
    'import.meta.env.VITE_ICON': JSON.stringify(
      readFileSync(new URL('../site/content/public/favicon.svg', import.meta.url)).toString('base64'),
    ),
  },
  server: {
    host: '127.0.0.1',
    port: 5173,
    strictPort: true,
    proxy: {
      '/api/': {
        target: preview,
        changeOrigin: true,
        configure(proxy) {
          // The demo checks Host and Origin. Never forward a foreign origin as trusted.
          proxy.on('proxyReq', (out, req) => {
            if (req.headers.origin === devOrigin) out.setHeader('Origin', preview);
          });
        },
      },
    },
  },
  build: {
    outDir: '../dist',
    emptyOutDir: true,
    modulePreload: false,
    cssCodeSplit: false,
    rolldownOptions: {
      output: {
        entryFileNames: 'app.js',
        assetFileNames: 'style[extname]',
      },
    },
  },
});
