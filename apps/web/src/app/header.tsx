import { useEffect, useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import {
  BadgeCheck,
  LayoutGrid,
  Menu,
  UserCircle2,
  X,
} from 'lucide-react';
import type { Actor } from '../accounts/model';
import { Avatar } from '../accounts/Avatar';

export function Header({
  actor,
  section,
  path,
  openAccount,
}: {
  actor: Actor | null;
  section?: 'directory' | 'guide' | 'workspace';
  path: string;
  openAccount?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  const nav = useRef<HTMLElement>(null);

  useEffect(() => {
    if (!expanded) return;
    const desktop = window.matchMedia('(min-width: 751px)');
    function close() {
      setExpanded(false);
    }
    function outside(event: Event) {
      const target = event.target;
      if (
        target instanceof Node &&
        !nav.current?.contains(target) &&
        !toggle.current?.contains(target)
      )
        close();
    }
    function escape(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        close();
        toggle.current?.focus();
      }
    }
    document.addEventListener('pointerdown', outside);
    document.addEventListener('focusin', outside);
    document.addEventListener('keydown', escape);
    window.addEventListener('popstate', close);
    desktop.addEventListener('change', close);
    return () => {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('focusin', outside);
      document.removeEventListener('keydown', escape);
      window.removeEventListener('popstate', close);
      desktop.removeEventListener('change', close);
    };
  }, [expanded]);

  function follow(event: MouseEvent<HTMLAnchorElement>) {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
      return;
    setExpanded(false);
  }

  return (
    <header className="site-header">
      <div className="header-inner">
        <a className="brand" href="/" onClick={follow}>
          <span className="brand-icon">
            <BadgeCheck size={24} strokeWidth={1.85} />
          </span>
          <span>
            Certified<small>Specialist hiring</small>
          </span>
        </a>
        <button
          ref={toggle}
          type="button"
          className="icon-button menu-toggle"
          aria-label={expanded ? 'Close navigation' : 'Open navigation'}
          aria-controls="navigation"
          aria-expanded={expanded}
          onClick={() => setExpanded(!expanded)}
        >
          {expanded ? <X size={21} /> : <Menu size={21} />}
        </button>
        <nav
          ref={nav}
          className={'main-nav' + (expanded ? ' is-open' : '')}
          id="navigation"
          aria-label="Main navigation"
        >
          <a
            href="/"
            onClick={follow}
            aria-current={
              section === 'directory'
                ? path === '/'
                  ? 'page'
                  : 'location'
                : undefined
            }
          >
            Find a specialist
          </a>
          <a
            href="/guide"
            onClick={follow}
            aria-current={section === 'guide' ? 'page' : undefined}
          >
            Qualifications
          </a>
        </nav>
        <div className="header-actions">
          {actor && (
            <a
              className="workspace-link"
              href="/workspace"
              onClick={follow}
              aria-current={
                section === 'workspace'
                  ? path === '/workspace'
                    ? 'page'
                    : 'location'
                  : undefined
              }
            >
              <LayoutGrid size={16} />
              My workspace
            </a>
          )}
          {openAccount && <button
            type="button"
            className={'account-button' + (actor ? ' signed-in' : '')}
            aria-haspopup="dialog"
            aria-label={actor?.name}
            onClick={() => {
              setExpanded(false);
              openAccount();
            }}
          >
            {actor ? (
              <Avatar name={actor.name} src={actor.avatarUrl} />
            ) : (
              <UserCircle2 size={18} />
            )}
            <span className="account-label">{actor?.name || 'Sign in'}</span>
          </button>}
        </div>
      </div>
    </header>
  );
}
