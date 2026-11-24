import contact from './contact.json' with { type: 'json' };
import { documents } from './content.mjs';
import routes from './routes.json' with { type: 'json' };

function escape(value) {
  return value.replaceAll('&', '&amp;').replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;').replaceAll('"', '&quot;');
}

export function footerHtml(slug) {
  const email = escape(contact.email);
  const footerLink = (target, label) =>
    `<a href="/${target}/"${target === slug ? ' aria-current="page"' : ''}>${label}</a>`;
  return `<footer class="site-footer">
    <div class="shell footer-inner">
      <div class="footer-identity">
        <a class="footer-brand" href="/" aria-label="Certified directory">
          <img src="/certified-mark.svg" alt="" width="34" height="34">Certified
        </a>
        <span class="footer-meta">© ${new Date().getUTCFullYear()} Certified</span>
        ${slug === undefined ? '<div id="workspace-environment"></div>' : ''}
      </div>
      <nav class="footer-links" aria-labelledby="footer-market">
        <h2 id="footer-market">Marketplace</h2>
        <a href="/">Specialist directory</a>
        <a href="/guide">Qualification guide</a>
        <a href="/workspace">My workspace</a>
      </nav>
      <nav class="footer-links" aria-labelledby="footer-help">
        <h2 id="footer-help">Help</h2>
        ${footerLink('how-it-works', 'How it works')}
        <a class="footer-email" dir="ltr" title="Contact" href="mailto:${email}">${email}</a>
      </nav>
      <nav class="footer-links" aria-labelledby="footer-legal">
        <h2 id="footer-legal">Legal</h2>
        ${footerLink('privacy', 'Privacy policy')}${footerLink('terms', 'Terms of use')}
      </nav>
    </div>
  </footer>`;
}

function documentHtml(slug, doc) {
  const link = ([href, name]) => `<a href="${escape(href)}">${escape(name)}</a>`;
  const email = escape(contact.email);
  const sections = doc.sections.map((section) => `
      <section aria-labelledby="${section.id}">
        <h2 id="${section.id}">${escape(section.title)}</h2>
        ${section.text.map((paragraph) => `<p>${escape(paragraph)}</p>`).join('\n        ')}
        ${section.links ? `<div class="article-links">${section.links.map(link).join('')}</div>` : ''}
        ${section.email ? `<div class="article-links"><a dir="ltr" href="mailto:${email}">${email}</a></div>` : ''}
      </section>`).join('');
  const contents = doc.sections.map((s) => `<a href="#${s.id}">${escape(s.title)}</a>`).join('');
  const updated = doc.updated && new Date(doc.updated).toLocaleDateString('en-GB', {
    day: 'numeric', month: 'long', year: 'numeric', timeZone: 'UTC',
  });
  return `<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="theme-color" content="#091b28">
  <title>${escape(doc.title)} · Certified</title>
  <meta name="description" content="${escape(doc.intro)}">
  <link rel="icon" type="image/svg+xml" href="/certified-mark.svg">
  <link rel="stylesheet" href="/site-info.css">
  <link rel="stylesheet" href="/site-footer.css">
</head>
<body>
  <a class="skip" href="#content">Skip to content</a>
  <header>
    <div class="shell topbar">
      <a class="brand" href="/">
        <img src="/certified-mark.svg" width="40" height="40" alt="">
        <span>Certified<small>Specialist hiring</small></span>
      </a>
    </div>
  </header>
  <main id="content" class="shell" tabindex="-1">
    <a class="back" href="/"><span aria-hidden="true">←</span> Specialist directory</a>
    <div class="intro">
      <h1>${escape(doc.title)}</h1>
      <p>${escape(doc.intro)}</p>
      ${updated ? `<time datetime="${escape(doc.updated)}">Updated ${updated}</time>` : ''}
    </div>
    <div class="reading">
      <nav class="contents" aria-label="On this page"><strong>On this page</strong>${contents}</nav>
      <article aria-label="${escape(doc.title)}">${sections}</article>
    </div>
  </main>
  ${footerHtml(slug)}
</body>
</html>
`;
}

// The same HTML is served by Vite locally and by ServeDir in a release, including with JavaScript disabled.
export function sitePages() {
  const pages = new Map();
  for (const path of routes.articles) {
    const slug = path.slice(1, -1);
    pages.set(path, documentHtml(slug, documents[slug]));
  }
  return {
    name: 'certified-public-pages',
    transformIndexHtml(html) {
      return html.replace('<!-- certified-footer -->', () => footerHtml());
    },
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        if (request.method !== 'GET' && request.method !== 'HEAD') return next();
        const body = pages.get(request.url.split('?', 1)[0]);
        if (!body) return next();
        response.setHeader('Content-Type', 'text/html; charset=utf-8');
        response.end(request.method === 'HEAD' ? undefined : body);
      });
    },
    generateBundle() {
      for (const [path, source] of pages) {
        this.emitFile({ type: 'asset', fileName: path.slice(1) + 'index.html', source });
      }
    },
  };
}
