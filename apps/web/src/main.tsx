import { lazy, StrictMode, Suspense, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { ArrowRight, LockKeyhole } from 'lucide-react';
import '@fontsource-variable/dm-sans';
import './app/style.css';
import './shared/form-controls.css';
import './shared/disclosures.css';
import { Header } from './app/header';
import { Directory } from './marketplace/directory';
import { ProgrammeLinks } from './qualifications/Guide';
import { AccountDialog, useSession } from './accounts/account';
import { Empty, ErrorBox, GoLink, Loading } from './shared/ui';
import { currentRoute, followWorkspaceLink, go, migrateLegacyLink, workspaceTab } from './app/navigation';
import type { Session } from './accounts/model';

const PrivateWorkspace = lazy(() => import('./app/PrivateWorkspace'));
const OfferDetail = lazy(() => import('./marketplace/OfferDetail'));
const PublicAccount = lazy(() => import('./accounts/PublicAccount'));
const environmentSlot = document.getElementById('workspace-environment');

function pageTitle(group: string, id?: string, mode?: string) {
  switch (group) {
    case '': return 'Specialist directory';
    case 'guide': return 'Qualification guide';
    case 'accounts': return 'Concordium account';
    case 'workspace': return workspaceTab(id)?.title ?? 'My workspace';
    case 'share': return 'Share a brief';
    case 'offers':
      if (id === 'new') return 'Create an offer';
      return mode === 'edit' ? 'Edit offer' : 'Service details';
    case 'briefs':
      if (id === 'new') return 'Create a brief';
      return mode === 'edit' ? 'Edit brief' : 'Private brief';
    case 'proposals':
      if (mode === 'work') return 'Work and review';
      return mode === 'quote' ? 'Prepare a quote' : 'Proposal details';
    default: return 'Page unavailable';
  }
}
migrateLegacyLink();

function App() {
  const [route, setRoute] = useState(currentRoute);
  const [returnToOffer, setReturnToOffer] = useState<string>();
  const [modal, setModal] = useState(false);
  const [target, setTarget] = useState('');
  const contentRef = useRef<HTMLElement>(null);
  const activePath = useRef(location.pathname);
  const auth = useSession();
  const actor = auth.session?.actor || null;
  const readOnly = !!auth.session && !actor && !auth.session.walletNetwork &&
    auth.session.localPersonas.length === 0;
  useEffect(() => {
    const changed = (event: Event) => {
      migrateLegacyLink();
      const previousOffer = /^\/offers\/([A-Za-z0-9_-]+)$/.exec(activePath.current);
      setReturnToOffer(event.isTrusted && location.pathname === '/' ? previousOffer?.[1] : undefined);
      setRoute(currentRoute());
    };
    document.addEventListener('click', followWorkspaceLink);
    window.addEventListener('popstate', changed);
    window.addEventListener('hashchange', changed);
    return () => {
      document.removeEventListener('click', followWorkspaceLink);
      window.removeEventListener('popstate', changed);
      window.removeEventListener('hashchange', changed);
    };
  }, []);
  const { pathname: path, searchParams: args } = new URL(route, location.origin);
  useLayoutEffect(() => {
    if (activePath.current === path) return;
    activePath.current = path;
    contentRef.current?.focus({ preventScroll: true });
    window.scrollTo({ top: 0 });
  }, [path]);
  const [group, id, mode, extra] = path.split('/').slice(1);
  const directory =
    path === '/' ||
    (group === 'offers' && !!id && id !== 'new' && !mode);
  const workspace =
    ['workspace', 'offers', 'briefs', 'proposals', 'share'].includes(group) &&
    !directory;
  const section = directory || group === 'accounts'
    ? 'directory'
    : group === 'guide'
      ? 'guide'
      : workspace
        ? 'workspace'
        : undefined;
  const environment = auth.session?.localPersonas.length
    ? 'Local workspace'
    : auth.session?.walletNetwork
      ? 'Concordium Testnet'
      : null;
  const title = pageTitle(group, id, mode);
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
    if (data.actor && target && target !== route) go(target);
    else if (switched && workspace)
      go(data.actor ? '/workspace' : '/');
    else if (data.actor && !actor && workspace) {
      requestAnimationFrame(() =>
        contentRef.current?.focus({ preventScroll: true }),
      );
    }
    setTarget('');
  }
  const partsValid = !extra && (!id || /^[A-Za-z0-9_-]+$/.test(id));
  let page;
  if (path === '/')
    page = (
      <Directory
        requireSignIn={readOnly ? undefined : requireSignIn}
        actor={actor}
        params={args}
        returnToOffer={args.has('brief') ? undefined : returnToOffer}
        accountLookup={!!auth.session && auth.session.localPersonas.length === 0}
      />
    );
  else if (partsValid && group === 'accounts' && id && !mode)
    page = <PublicAccount address={id} />;
  else if (partsValid && group === 'guide' && !id)
    page = (
      <>
        <div className="page-title">
          <h1>Qualification guide</h1>
          <p>
            Browse programmes by specialty and use the issuer’s resources to
            check a qualification listed by a specialist.
          </p>
        </div>
        <section className="programme-library">
          <h2>Recommended programmes</h2>
          <ProgrammeLinks />
        </section>
      </>
    );
  else if (partsValid && group === 'offers' && id && id !== 'new' && !mode)
    page = <OfferDetail id={id} actor={actor} requireSignIn={readOnly ? undefined : requireSignIn} params={args} />;
  else if (!partsValid || !workspace)
    page = (
      <Empty
        title="Page unavailable"
        action={<GoLink to="/">Browse directory</GoLink>}
      />
    );
  else if (auth.error)
    page = <ErrorBox retry={auth.refresh}>{auth.error}</ErrorBox>;
  else if (!auth.session) page = <Loading />;
  else if (readOnly)
    page = (
      <div className="locked">
        <h1>This workspace is browse-only</h1>
        <p>Public offers and qualification sources are available here. Private briefs and bookings require a workspace with sign-in enabled.</p>
        <GoLink to="/">Browse directory</GoLink>
      </div>
    );
  else if (!actor)
    page = (
      <div className="locked">
        <span className="locked-icon">
          <LockKeyhole size={26} />
        </span>
        <h1>{title}</h1>
        <p>{mode === 'work'
          ? 'Sign in with the account participating in this booking or assigned to its audit.'
          : group === 'proposals'
            ? 'Sign in with the client or specialist account on this proposal.'
            : group === 'workspace' && id === 'audits'
              ? 'Sign in with your assigned Concordium Testnet account to review your cases.'
              : 'Sign in to open your private workspace.'}</p>
        <button className="button primary" onClick={() => requireSignIn(route)}>
          Open workspace
          <ArrowRight size={16} />
        </button>
      </div>
    );
  else
    page = (
      <PrivateWorkspace
        group={group}
        id={id}
        mode={mode}
        args={args}
        actor={actor}
        refreshProfile={auth.refreshProfile}
      />
    );
  return (
    <>
      <a
        className="skip"
        href="#content"
        onClick={(e) => {
          e.preventDefault();
          contentRef.current?.focus();
        }}
      >
        Skip to content
      </a>
      <div className="app">
        <Header
          actor={actor}
          section={section}
          path={path}
          openAccount={readOnly ? undefined : () => {
            setTarget('');
            setModal(true);
          }}
        />
        <main ref={contentRef} id="content" tabIndex={-1}>
          <Suspense key={path + '|' + (actor?.id || 'guest')} fallback={<Loading />}>
            {page}
          </Suspense>
        </main>
        {environment && environmentSlot && createPortal(
          <span className="environment"><span className="env-dot" />{environment}</span>,
          environmentSlot,
        )}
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
createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
