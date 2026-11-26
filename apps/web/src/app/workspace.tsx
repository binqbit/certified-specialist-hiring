import { lazy, Suspense } from 'react';
import './workspace.css';
import type { ReactNode } from 'react';
import {
  ChevronRight,
  FileText,
  Handshake,
  Store,
  BookOpen,
  Scale,
} from 'lucide-react';
import { useQuery } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { Brief, Offer, Proposal } from '../marketplace/model';
import { ProfilePhoto } from '../accounts/ProfilePhoto';
import { ccd, dateLabel } from '../shared/format';
import { Empty, ErrorBox, GoLink, Loading } from '../shared/ui';
import { statusLabel } from '../marketplace/labels';
import { AuditAssignments } from '../work/AuditAssignments';

const RegistryWorkspace = lazy(() => import('../registry/RegistryWorkspace'));
const SpecialistSetup = lazy(() =>
  import('../booking/SpecialistSetup').then((module) => ({
    default: module.SpecialistSetup,
  })),
);

export function Workspace({
  actor,
  tab,
  refreshProfile,
}: {
  actor: Actor;
  tab: 'briefs' | 'proposals' | 'offers' | 'audits' | 'registry';
  refreshProfile: () => Promise<void>;
}) {
  const wallet = actor.id.startsWith('wallet:testnet:');
  const tabs = [
    { id: 'briefs', label: 'Briefs', icon: FileText },
    { id: 'proposals', label: 'Proposals', icon: Handshake },
    { id: 'offers', label: 'My offers', icon: Store },
    ...(wallet
      ? [
          { id: 'audits', label: 'Audit cases', icon: Scale },
          { id: 'registry', label: 'Public registries', icon: BookOpen },
        ]
      : []),
  ];
  return (
    <div className="workspace-home">
      <div className="page-title">
        <h1>My workspace</h1>
      </div>
      <nav className="tabs" aria-label="Workspace">
        {tabs.map((t) => (
          <a
            key={t.id}
            href={'/workspace/' + t.id}
            aria-current={tab === t.id ? 'page' : undefined}
          >
            <t.icon size={16} />
            {t.label}
          </a>
        ))}
      </nav>
      {tab === 'briefs' ? (
        <BriefList actor={actor} />
      ) : tab === 'audits' ? (
        wallet ? <AuditAssignments actor={actor} /> :
          <Empty title="Sign in with a Testnet wallet to view your assigned audit cases." />
      ) : tab === 'registry' ? (
        wallet ? (
          <Suspense fallback={<Loading />}>
            <RegistryWorkspace key={actor.id} actor={actor} />
          </Suspense>
        ) : (
          <Empty title="Sign in with a Testnet wallet to manage public registries." />
        )
      ) : tab === 'proposals' ? (
        <ProposalList actor={actor} />
      ) : (
        <div className="stack">
          <OfferList actor={actor} />
          <ProfilePhoto actor={actor} onSaved={refreshProfile} />
          <Suspense fallback={<Loading />}>
            <SpecialistSetup actor={actor} />
          </Suspense>
        </div>
      )}
    </div>
  );
}
function Row({
  to,
  title,
  meta,
  trailing,
}: {
  to: string;
  title: string;
  meta: string;
  trailing?: ReactNode;
}) {
  return (
    <li>
      <a href={to}>
        <div>
          <strong>{title}</strong>
          <small>{meta}</small>
        </div>
        {trailing}
        <ChevronRight className="row-arrow" size={17} />
      </a>
    </li>
  );
}
function BriefList({ actor }: { actor: Actor }) {
  const q = useQuery<Brief[]>('/briefs', actor.id);
  return (
    <section className="listing">
      <div className="section-head">
        <h2>Private briefs</h2>
        <GoLink to="/briefs/new">Create brief</GoLink>
      </div>
      {q.error ? (
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      ) : !q.data ? (
        <Loading />
      ) : !q.data.length ? (
        <Empty title="No private briefs yet">
          Create a brief with your scope, acceptance criteria and budget. Choose
          a specialist when you are ready to share.
        </Empty>
      ) : (
        <ul className="rows">
          {q.data.map((b) => (
            <Row
              key={b.id}
              to={'/briefs/' + b.id}
              title={b.title}
              meta={
                'Due ' + dateLabel(b.deadline) + ' · Revision ' + b.revision
              }
              trailing={
                <span className="list-price">
                  {ccd(b.budgetMicroCcd)} CCD limit
                </span>
              }
            />
          ))}
        </ul>
      )}
    </section>
  );
}
function OfferList({ actor }: { actor: Actor }) {
  const q = useQuery<Offer[]>('/offers/mine', actor.id);
  return (
    <section className="listing">
      <div className="section-head">
        <h2>Your service offers</h2>
        <GoLink to="/offers/new">Create offer</GoLink>
      </div>
      {q.error ? (
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      ) : !q.data ? (
        <Loading />
      ) : !q.data.length ? (
        <Empty title="No offers yet">
          Describe your service and qualifications. You can save a draft before
          publishing.
        </Empty>
      ) : (
        <ul className="rows">
          {q.data.map((o) => (
            <Row
              key={o.id}
              to={'/offers/' + o.id + '/edit'}
              title={o.title}
              meta={
                o.specialty + ' · ' + ccd(o.hourlyRateMicroCcd) + ' CCD / hr'
              }
              trailing={
                <span
                  className={'status ' + (o.published ? 'agreed' : 'invited')}
                >
                  {o.published ? 'Published' : 'Draft'}
                </span>
              }
            />
          ))}
        </ul>
      )}
    </section>
  );
}
function ProposalList({ actor }: { actor: Actor }) {
  const q = useQuery<Proposal[]>('/proposals', actor.id);
  return (
    <section className="listing">
      <div className="section-head">
        <h2>Shared proposals</h2>
        <button className="button secondary" onClick={q.reload}>
          Refresh
        </button>
      </div>
      {q.error ? (
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      ) : !q.data ? (
        <Loading />
      ) : !q.data.length ? (
        <Empty
          title="No shared proposals yet"
          action={
            <GoLink kind="secondary" to="/">
              Browse directory
            </GoLink>
          }
        >
          Share a brief with a specialist or respond to a brief sent to one of
          your offers.
        </Empty>
      ) : (
        <ul className="rows">
          {q.data.map((p) => (
            <Row
              key={p.id}
              to={'/proposals/' + p.id}
              title={p.title}
              meta={
                (p.clientId === actor.id ? 'Client' : 'Specialist') +
                ' · ' +
                p.offerTitle
              }
              trailing={
                <span className={'status ' + p.status}>{proposalStatus(p, actor)}</span>
              }
            />
          ))}
        </ul>
      )}
    </section>
  );
}

function proposalStatus(proposal: Proposal, actor: Actor) {
  const client = actor.id === proposal.clientId;
  if (proposal.status === 'invited') return client ? 'Awaiting quote' : 'Brief to review';
  const terms = proposal.versions.at(-1);
  if (proposal.status === 'quoted' && terms) {
    const approved = client ? terms.clientApproved : terms.specialistApproved;
    if (!approved) return 'Quote to review';
    return client ? 'Awaiting specialist approval' : 'Awaiting client approval';
  }
  return statusLabel[proposal.status];
}
