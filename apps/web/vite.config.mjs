import { defineConfig } from 'vite';
import { sitePages } from './site/pages.mjs';
import routes from './site/routes.json' with { type: 'json' };
import { isWorkspacePath } from './site/workspace-routes.ts';

function siteRoutes(server) {
  server.middlewares.use((request, response, next) => {
    if (request.method !== 'GET' && request.method !== 'HEAD') return next();
    const path = request.url.split('?', 1)[0];
    if (path === '/') return next();
    const trimmed = path.replace(/\/$/, '');
    const article = routes.articles.find(page => path === page.slice(0, -1) || path === page + 'index.html');
    const home = trimmed === '/directory' || path === '/index.html';
    const canonical = article ?? (home ? '/' : trimmed);
    if (!article && !isWorkspacePath(canonical)) return next();
    if (path !== canonical) {
      response.writeHead(308, { Location: canonical + request.url.slice(path.length) });
      return response.end();
    }
    request.url = '/index.html';
    next();
  });
}

export default defineConfig({
  appType: 'mpa',
  plugins: [
    sitePages(),
    { name: 'site-routes', configureServer: siteRoutes, configurePreviewServer: siteRoutes },
  ],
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
