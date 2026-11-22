import { StrictMode, useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import {
  ArrowRight,
  BookOpen,
  BriefcaseBusiness,
  ChevronRight,
  Compass,
  FileText,
  Handshake,
  LayoutGrid,
  LockKeyhole,
  PanelLeftClose,
  PanelLeftOpen,
  Store,
  UserCircle2,
} from 'lucide-react';
import '@fontsource-variable/dm-sans';
import './style.css';
import { Directory, OfferDetail, Programmes } from './directory';
import { BriefForm, BriefView } from './briefs';
import { EditOffer, OfferForm } from './offers';
import { Share } from './share';
import { Workspace } from './workspace';
import { ProposalView } from './proposals';
import { AccountDialog, useSession } from './account';
import { Empty, ErrorBox, go, GoLink, link, Loading } from './ui';
import type { Session } from './api';

const nav = [
  { to: '/directory', label: 'Specialist directory', icon: Compass },
  { to: '/guide', label: 'Qualification guide', icon: BookOpen },
];
const personal = [
  { to: '/workspace/briefs', label: 'Private briefs', icon: FileText },
  { to: '/workspace/proposals', label: 'Shared proposals', icon: Handshake },
  { to: '/workspace/offers', label: 'My service offers', icon: Store },
];
function readRoute() {
  return location.hash.slice(1) || '/directory';
}
function App() {
  const [route, setRoute] = useState(readRoute);
  const [modal, setModal] = useState(false);
  const [target, setTarget] = useState('');
  const [menu, setMenu] = useState(false);
  const contentRef = useRef<HTMLElement>(null);
  const toggleRef = useRef<HTMLButtonElement>(null);
  const navigated = useRef(false);
  useEffect(() => {
    if (navigated.current) {
      contentRef.current?.focus({ preventScroll: true });
      navigated.current = false;
    }
  }, [route]);
  useEffect(() => {
    if (!menu) return;
    document
      .querySelector<HTMLElement>('#navigation a[aria-current], #navigation a')
      ?.focus();
    const escape = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setMenu(false);
        toggleRef.current?.focus();
      }
    };
    const desktop = window.matchMedia('(min-width:751px)');
    const resized = () => {
      if (desktop.matches) setMenu(false);
    };
    window.addEventListener('keydown', escape);
    desktop.addEventListener('change', resized);
    return () => {
      window.removeEventListener('keydown', escape);
      desktop.removeEventListener('change', resized);
    };
  }, [menu]);
  const auth = useSession();
  const actor = auth.session?.actor || null;
  useEffect(() => {
    const changed = () => {
      navigated.current = true;
      setRoute(readRoute());
      setMenu(false);
      window.scrollTo({ top: 0 });
    };
    window.addEventListener('hashchange', changed);
    return () => window.removeEventListener('hashchange', changed);
  }, []);
  const [path, query = ''] = route.split('?');
  const args = new URLSearchParams(query);
  const [group, id, mode, extra] = path.split('/').slice(1);
  const directory =
    group === 'directory' || (group === 'offers' && id !== 'new' && !mode);
  const section = directory
    ? nav[0]
    : group === 'guide'
      ? nav[1]
      : group === 'workspace'
        ? personal.find((v) => v.to === path)
        : group === 'briefs'
          ? personal[0]
          : group === 'proposals'
            ? personal[1]
            : group === 'offers'
              ? personal[2]
              : undefined;
  const title =
    section?.label || (group === 'share' ? 'Share a brief' : 'Workspace');
  useEffect(() => {
    document.title = title + ' · Certified';
  }, [title]);
  function requireSignIn(next: string) {
    if (actor) go(next);
    else {
      setTarget(next);
      setModal(true);
    }
  }
  function changedSession(data: Session) {
    const switched = !!actor && data.actor?.id !== actor.id;
    auth.accept(data);
    setModal(false);
    setMenu(false);
    if (data.actor && target) go(target);
    else if (switched && !directory && group !== 'guide')
      go('/workspace/briefs');
    setTarget('');
  }
  function navigation(items: typeof nav) {
    return items.map((item) => (
      <a
        href={link(item.to)}
        onClick={() => setMenu(false)}
        key={item.to}
        aria-current={section?.to === item.to ? 'page' : undefined}
      >
        <item.icon size={18} strokeWidth={1.7} />
        {item.label}
      </a>
    ));
  }
  const partsValid = !extra && (!id || /^[A-Za-z0-9_-]+$/.test(id));
  let page;
  if (partsValid && group === 'directory' && !id)
    page = <Directory requireSignIn={requireSignIn} actor={actor} />;
  else if (partsValid && group === 'guide' && !id)
    page = (
      <>
        <div className="page-title">
          <h1>Qualification guide</h1>
          <p>
            Review recommended programmes, issuer resources and independent ways
            to check a qualification.
          </p>
        </div>
        <Programmes expanded />
      </>
    );
  else if (partsValid && group === 'offers' && id && id !== 'new' && !mode)
    page = <OfferDetail id={id} actor={actor} requireSignIn={requireSignIn} />;
  else if (
    !partsValid ||
    !['workspace', 'offers', 'briefs', 'proposals', 'share'].includes(group)
  )
    page = (
      <Empty
        title="Page unavailable"
        action={<GoLink to="/directory">Browse directory</GoLink>}
      />
    );
  else if (auth.error)
    page = <ErrorBox retry={auth.refresh}>{auth.error}</ErrorBox>;
  else if (!auth.session) page = <Loading />;
  else if (!actor)
    page = (
      <div className="locked">
        <span className="locked-icon">
          <LockKeyhole size={26} />
        </span>
        <h1>{title}</h1>
        <p>Sign in to open your private workspace.</p>
        <button className="button primary" onClick={() => requireSignIn(route)}>
          Open workspace
          <ArrowRight size={16} />
        </button>
      </div>
    );
  else if (
    group === 'workspace' &&
    !mode &&
    (!id || id === 'briefs' || id === 'proposals' || id === 'offers')
  )
    page = (
      <Workspace
        actor={actor}
        tab={id === 'proposals' || id === 'offers' ? id : 'briefs'}
      />
    );
  else if (group === 'briefs' && id === 'new' && !mode)
    page = <BriefForm actor={actor} offer={args.get('offer') || undefined} />;
  else if (group === 'briefs' && id && (!mode || mode === 'edit'))
    page = <BriefView actor={actor} id={id} edit={mode === 'edit'} />;
  else if (group === 'offers' && id === 'new' && !mode)
    page = <OfferForm actor={actor} />;
  else if (group === 'offers' && id && mode === 'edit')
    page = <EditOffer actor={actor} id={id} />;
  else if (group === 'share' && id && !mode)
    page = (
      <Share actor={actor} id={id} briefId={args.get('brief') || undefined} />
    );
  else if (group === 'proposals' && id && (!mode || mode === 'quote'))
    page = <ProposalView actor={actor} id={id} quote={mode === 'quote'} />;
  else
    page = (
      <Empty
        title="Page unavailable"
        action={<GoLink to="/directory">Browse directory</GoLink>}
      />
    );
  return (
    <>
      <a
        className="skip"
        href="#content"
        onClick={(e) => {
          e.preventDefault();
          document.querySelector<HTMLElement>('#content')?.focus();
        }}
      >
        Skip to content
      </a>
      <div className="app">
        <aside className={'rail' + (menu ? ' open' : '')}>
          <a className="brand" href={link('/directory')}>
            <span className="brand-icon">
              <LayersMark />
            </span>
            <span>
              Certified<small>Specialist hiring</small>
            </span>
          </a>
          <nav aria-label="Main navigation" id="navigation">
            <div className="nav-group">
              <span className="nav-label">Marketplace</span>
              {navigation(nav)}
            </div>
            <div className="nav-group">
              <span className="nav-label">My workspace</span>
              {navigation(personal)}
            </div>
          </nav>
          <div className="environment">
            <span className="env-dot" />
            <span>
              {auth.session?.localPersonas.length
                ? 'Local workspace'
                : auth.session?.walletNetwork
                  ? 'Concordium Testnet'
                  : 'Hiring workspace'}
            </span>
          </div>
        </aside>
        <div className="app-main">
          <header className="app-header">
            <button
              ref={toggleRef}
              className="icon-button menu-toggle"
              aria-label={menu ? 'Close navigation' : 'Open navigation'}
              aria-controls="navigation"
              aria-expanded={menu}
              onClick={() => setMenu(!menu)}
            >
              {menu ? (
                <PanelLeftClose size={20} />
              ) : (
                <PanelLeftOpen size={20} />
              )}
            </button>
            <div className="breadcrumb">
              <LayoutGrid size={15} />
              <span>
                {directory || group === 'guide' ? 'Marketplace' : 'Workspace'}
              </span>
              <ChevronRight size={13} />
              <strong>{title}</strong>
            </div>
            <button
              className="account-button"
              onClick={() => {
                setTarget('');
                setModal(true);
              }}
            >
              <UserCircle2 size={17} />
              <span>{actor?.name || 'Sign in'}</span>
            </button>
          </header>
          {menu && (
            <button
              className="menu-overlay"
              aria-label="Close navigation"
              onClick={() => setMenu(false)}
            />
          )}
          <main
            ref={contentRef}
            inert={menu}
            id="content"
            tabIndex={-1}
            key={path + '|' + (actor?.id || 'guest')}
          >
            {page}
          </main>
        </div>
      </div>
      {modal && (
        <AccountDialog
          session={auth.session}
          sessionError={auth.error}
          retry={auth.refresh}
          done={changedSession}
          onClose={() => {
            setModal(false);
            setTarget('');
          }}
        />
      )}
    </>
  );
}
function LayersMark() {
  return <BriefcaseBusiness size={24} strokeWidth={1.85} />;
}
createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
