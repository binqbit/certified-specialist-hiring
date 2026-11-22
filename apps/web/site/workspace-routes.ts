import routes from './routes.json';

const patterns = routes.workspace.map(route => route.split('/'));
const id = /^[A-Za-z0-9_-]+$/;

export function isWorkspacePath(pathname: string): boolean {
  const parts = pathname.split('/');
  return patterns.some(pattern => pattern.length === parts.length
    && pattern.every((segment, index) => segment === ':id'
      ? id.test(parts[index])
      : segment === parts[index]));
}
