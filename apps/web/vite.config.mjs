import { defineConfig } from 'vite';
import { sitePages } from './site/pages.mjs';

export default defineConfig({
  appType: 'mpa',
  plugins: [sitePages()],
  server: {
    host: '127.0.0.1',
    proxy: {
      '/api': {
        target: process.env.CSH_DEV_API_ORIGIN || 'http://127.0.0.1:8080',
        changeOrigin: false,
      },
    },
  },
});
