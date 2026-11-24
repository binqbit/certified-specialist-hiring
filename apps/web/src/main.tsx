import { Fragment, lazy, StrictMode, Suspense, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { createRoot } from 'react-dom/client';
import { ArrowRight, LockKeyhole } from 'lucide-react';
import '@fontsource-variable/dm-sans';
import './style.css';
import { Header } from './header';
import { Directory, OfferDetail, ProgrammeLinks } from './directory';
import { BriefForm, BriefView } from './briefs';
import { EditOffer, OfferForm } from './offers';
import { Share } from './share';
import { Workspace } from './workspace';
import { ProposalView } from './proposals';
import { AccountDialog, useSession } from './account';
import { PublicAccount } from './PublicAccount';
import { Empty, ErrorBox, GoLink, Loading } from './ui';
import { currentRoute, followWorkspaceLink, go, migrateLegacyLink } from './navigation';
import type { Session } from './api';

const WorkWorkspace = lazy(() =>
  import('./work/WorkWorkspace').then((module) => ({ default: module.WorkWorkspace })),
);
const environmentSlot = document.getElementById('workspace-environment');
const pageTitles = new Map([
  ['accounts', 'Concordium account'],
  ['briefs', 'Private briefs'],
  ['proposals', 'Shared proposals'],
  ['offers', 'My service offers'],
]);
migrateLegacyLink();

function App() {
  const [route, setRoute] = useState(currentRoute);
  const [modal, setModal] = useState(false);
  const [target, setTarget] = useState('');
  const contentRef = useRef<HTMLElement>(null);
  const auth = useSession();
  const actor = auth.session?.actor || null;
  useEffect(() => {
    let lastPath = location.pathname;
    const changed = () => {
      migrateLegacyLink();
      setRoute(currentRoute());
      if (lastPath === location.pathname) return;
      lastPath = location.pathname;
      contentRef.current?.focus({ preventScroll: true });
      window.scrollTo({ top: 0 });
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
  const title = directory
    ? 'Specialist directory'
    : group === 'guide'
      ? 'Qualification guide'
      : group === 'share'
        ? 'Share a brief'
        : pageTitles.get(group === 'workspace' ? id : group) || 'My workspace';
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
        requireSignIn={requireSignIn}
        actor={actor}
        params={args}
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
    page = <OfferDetail id={id} actor={actor} requireSignIn={requireSignIn} params={args} />;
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
        refreshProfile={auth.refreshProfile}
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
  else if (group === 'proposals' && id && mode === 'work')
    page = (
      <Suspense fallback={<Loading />}>
        <WorkWorkspace id={id} actor={actor} />
      </Suspense>
    );
  else if (group === 'proposals' && id && (!mode || mode === 'quote'))
    page = <ProposalView actor={actor} id={id} quote={mode === 'quote'} />;
  else
    page = (
      <Empty
        title="Page unavailable"
        action={<GoLink to="/">Browse directory</GoLink>}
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
          openAccount={() => {
            setTarget('');
            setModal(true);
          }}
        />
        <main ref={contentRef} id="content" tabIndex={-1}>
          <Fragment key={path + '|' + (actor?.id || 'guest')}>{page}</Fragment>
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
