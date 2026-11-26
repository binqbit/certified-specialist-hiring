import { isWorkspacePath } from '../../site/workspace-routes.ts';

export const workspaceTabs = [
  { id: 'briefs', label: 'Briefs', title: 'Private briefs', walletOnly: false },
  { id: 'proposals', label: 'Proposals', title: 'Shared proposals', walletOnly: false },
  { id: 'offers', label: 'My offers', title: 'My service offers', walletOnly: false },
  { id: 'audits', label: 'Audit cases', title: 'Assigned audit cases', walletOnly: true },
  { id: 'registry', label: 'Public registries', title: 'Public registries', walletOnly: true },
] as const;

export type WorkspaceTab = (typeof workspaceTabs)[number]['id'];

export function workspaceTab(id: string | undefined) {
  return workspaceTabs.find((tab) => tab.id === id);
}

export const currentRoute = () => location.pathname + location.search;

export function go(path: string, { replace = false } = {}) {
  if (path === currentRoute() && !location.hash) return;
  if (replace) history.replaceState(history.state, '', path);
  else history.pushState(null, '', path);
  window.dispatchEvent(new PopStateEvent('popstate', { state: history.state }));
}

// Old bookmarks stored the page and its filters together in the fragment.
export function migrateLegacyLink() {
  if (location.pathname !== '/' || !location.hash.startsWith('#/')) return;
  const previous = new URL(location.origin + location.hash.slice(1));
  const path = previous.pathname.replace(/\/$/, '') || '/';
  const destination = path === '/directory' ? '/' : path;
  if (previous.origin !== location.origin || !isWorkspacePath(destination)) return;

  previous.pathname = destination;
  const routeKeys = new Set(previous.searchParams.keys());
  for (const [key, value] of new URLSearchParams(location.search)) {
    if (!routeKeys.has(key)) previous.searchParams.append(key, value);
  }
  history.replaceState(history.state, '', previous);
}

export function followWorkspaceLink(event: MouseEvent) {
  const modified = event.ctrlKey || event.metaKey || event.altKey || event.shiftKey;
  if (event.defaultPrevented || event.button !== 0 || modified) return;
  const link = event.target instanceof Element ? event.target.closest('a[href]') : null;
  if (!(link instanceof HTMLAnchorElement)) return;
  if (link.hasAttribute('download') || (link.target && link.target !== '_self')) return;
  if (link.origin !== location.origin || link.hash || !isWorkspacePath(link.pathname)) return;

  event.preventDefault();
  if (link.href === location.href) {
    document.getElementById('content')?.focus({ preventScroll: true });
    window.scrollTo({ top: 0 });
  } else {
    go(link.pathname + link.search);
  }
}
