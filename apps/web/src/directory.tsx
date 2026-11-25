import { BriefMatches } from './Matching';
import { accountPath, walletAddress } from './account-links';
import { useState } from 'react';
import './service-detail.css';
import {
  ArrowDownAZ,
  ArrowDownNarrowWide,
  ArrowRight,
  ArrowUpRight,
  BookOpen,
  Check,
  ChevronDown,
  FilePlus2,
  Search,
  LayoutGrid,
  X,
} from 'lucide-react';
import type { AccountProfile, Actor, Brief, Offer } from './api';
import { useQuery } from './api';
import { ChoiceField } from './ChoiceField';
import { go } from './navigation';
import { EvidenceList } from './ResearchEvidence';
import { PortfolioPanel } from './portfolio';
import {
  Avatar,
  Back,
  ccd,
  Empty,
  ErrorBox,
  GoLink,
  Loading,
  Qualifications,
  Specialty,
  specialtyIcon,
} from './ui';

interface Programme {
  programmeId: string;
  title: string;
  issuer: string;
  sourceUrl: string;
  verificationUrl: string;
  rationale: string;
}
interface Catalogue {
  specialties: { id: string; title: string; recommendations: Programme[] }[];
}

export function ProgrammeLinks() {
  const catalogue = useQuery<Catalogue>('/qualifications/recommendations');
  if (catalogue.error)
    return <ErrorBox retry={catalogue.reload}>{catalogue.error}</ErrorBox>;
  if (!catalogue.data) return <Loading />;
  return (
    <div className="catalogue-groups">
      {catalogue.data.specialties.map((s) => (
        <section key={s.id}>
          <h3>{s.title}</h3>
          <ul className="programme-list">
            {s.recommendations.map((p) => (
              <li key={p.programmeId}>
                <h4>{p.title}</h4>
                <p className="programme-issuer">
                  {p.issuer} <code>{p.programmeId}</code>
                </p>
                <p>{p.rationale}</p>
                <div className="inline-links">
                  <a href={p.sourceUrl} target="_blank" rel="noreferrer">
                    Programme <ArrowUpRight size={14} />
                  </a>
                  <a
                    href={p.verificationUrl}
                    target="_blank"
                    rel="noreferrer"
                  >
                    Issuer verification <ArrowUpRight size={14} />
                  </a>
                </div>
              </li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}
function Programmes() {
  const [open, setOpen] = useState(false);
  return (
    <section className="programme-panel">
      <button
        className="disclosure"
        type="button"
        aria-expanded={open}
        aria-controls="programmes"
        onClick={() => setOpen(!open)}
      >
        <BookOpen size={21} />
        <span>
          <strong>Qualification guide</strong>
          <small>
            Explore recommended programmes and issuer verification resources.
          </small>
        </span>
        <ChevronDown size={18} className={open ? 'rotate' : ''} />
      </button>
      {open && (
        <div className="disclosed" id="programmes">
          <p className="muted">
            These recommendations describe programmes. A specialist’s listing is
            a separate claim.
          </p>
          <ProgrammeLinks />
        </div>
      )}
    </section>
  );
}
function OfferCard({
  offer,
  avatarUrl,
  queryString,
}: {
  offer: Offer;
  avatarUrl: string | null;
  queryString: string;
}) {
  const offerPath = '/offers/' + offer.id + queryString;
  const account = walletAddress(offer.ownerId);
  return (
    <article className="offer-card">
      <Specialty value={offer.specialty} />
      <h3>
        <a href={offerPath}>{offer.title}</a>
      </h3>
      <p className="card-description">{offer.description}</p>
      <div className="card-owner">
        <Avatar name={offer.ownerName} src={avatarUrl} small />
        <div>
          <span className="owner">
            {account ? (
              <a className="participant-link" href={accountPath(account)}>{offer.ownerName}</a>
            ) : offer.ownerName}
          </span>
          <span className="credential-count">
            {offer.qualifications.length === 0
              ? 'No qualifications listed'
              : offer.qualifications.length +
                ' listed qualification' +
                (offer.qualifications.length === 1 ? '' : 's')}
          </span>
        </div>
      </div>
      <footer>
        <span className="rate">
          <strong>{ccd(offer.hourlyRateMicroCcd)} CCD</strong>
          <small> / hr</small>
        </span>
        <GoLink kind="text" to={offerPath}>
          View offer
        </GoLink>
      </footer>
    </article>
  );
}
export function Directory({
  requireSignIn,
  actor,
  params,
  accountLookup,
}: {
  requireSignIn: (path: string) => void;
  actor: Actor | null;
  params: URLSearchParams;
  accountLookup: boolean;
}) {
  const search = params.get('q') || '';
  const term = search.trim();
  // The API checks the checksum and resolves account aliases for both public views.
  const byAddress = accountLookup && /^[1-9A-HJ-NP-Za-km-z]{50}$/.test(term);
  const all = useQuery<Offer[] | AccountProfile>(byAddress ? accountPath(term) : '/offers');
  const profile = Array.isArray(all.data) ? undefined : all.data;
  const profilePath = profile && accountPath(profile.address);
  const specialty = params.get('specialty') || '';
  const sort = params.get('sort') === 'rate' ? 'rate' : 'name';
  const brief = actor ? params.get('brief') || undefined : undefined;
  function filter(search: string, specialty: string, sort: string) {
    const next = new URLSearchParams(params);
    const filters = { q: search, specialty, sort: sort === 'name' ? '' : sort };
    for (const [key, value] of Object.entries(filters)) {
      if (value) next.set(key, value);
      else next.delete(key);
    }
    go('/' + (next.size ? '?' + next.toString() : ''), { replace: true });
  }
  const records = Array.isArray(all.data) ? all.data : profile?.offers || [];
  const specialties = new Set(records.map((r) => r.specialty));
  if (specialty) specialties.add(specialty);
  const query = term.toLocaleLowerCase();
  const filtered = records
    .filter(
      (o) =>
        (!specialty || o.specialty === specialty) &&
        (byAddress ||
          [
            o.title,
            o.ownerName,
            o.specialty,
            o.description,
            ...o.qualifications.map((q) => q.title + ' ' + q.issuer),
          ].some((s) => s.toLocaleLowerCase().includes(query))),
    )
    .sort((a, b) =>
      sort === 'rate'
        ? a.hourlyRateMicroCcd - b.hourlyRateMicroCcd ||
          a.title.localeCompare(b.title)
        : a.title.localeCompare(b.title),
    );
  return (
    <>
      <section className="hero">
        <div className="hero-copy">
          <h1>Specialist directory</h1>
          <p>
            Find a service and check who issued the specialist’s qualifications.
          </p>
          {actor ? (
            <GoLink to="/briefs/new">Create a brief</GoLink>
          ) : (
            <button
              className="button primary"
              onClick={() => requireSignIn('/briefs/new')}
            >
              Create a brief
              <ArrowRight size={16} />
            </button>
          )}
        </div>
        <div className="hero-image">
          <img
            src="/credential-calendar.webp"
            width="816"
            height="620"
            alt=""
            fetchPriority="high"
          />
        </div>
        <div role="search" aria-label="Filter services" className="toolbar">
          <label className="search">
            <Search size={18} />
            <span className="sr-only">
              Search by service, specialist, issuer or qualification
              {accountLookup && ', or enter a Concordium account address'}
            </span>
            <input
              type="search"
              placeholder={accountLookup ? 'Search services or wallet address' : 'Search the directory'}
              value={search}
              onChange={(e) => filter(e.target.value, specialty, sort)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && byAddress && !all.error)
                  go(profilePath ?? accountPath(term));
              }}
            />
          </label>
          <ChoiceField
            compact
            className="specialty-filter"
            label="Specialty"
            value={specialty}
            onChange={(selected) => filter(search, selected, sort)}
            options={[
              { value: '', label: 'All specialties', icon: LayoutGrid },
              ...[...specialties].sort().map((label) => ({
                value: label,
                label,
                icon: specialtyIcon(label),
              })),
            ]}
          />
          <ChoiceField
            compact
            className="sort-filter"
            label="Sort services"
            value={sort}
            onChange={(selected) => filter(search, specialty, selected)}
            options={[
              { value: 'name', label: 'Title A–Z', icon: ArrowDownAZ },
              { value: 'rate', label: 'Lowest rate', icon: ArrowDownNarrowWide },
            ]}
          />
        </div>
      </section>
      {brief && actor && (
        <>
          <SelectedBrief id={brief} actor={actor} />
          <BriefMatches key={brief} id={brief} actor={actor} />
        </>
      )}
      <section className="directory listing">
        <div className="section-head">
          <h2>
            Available services{' '}
            {all.data && <span className="count">{filtered.length}</span>}
          </h2>
          {actor ? (
            <GoLink kind="text" to="/offers/new">
              Offer a service
            </GoLink>
          ) : (
            <button
              className="button text"
              onClick={() => requireSignIn('/offers/new')}
            >
              Offer a service
              <ArrowRight size={16} />
            </button>
          )}
        </div>
        {(search || specialty) && (
          <div className="filter-summary" role="status">
            {profilePath && (
              <GoLink kind="text" to={profilePath}>View account</GoLink>
            )}
            {all.data && (
              <span>
                {filtered.length} matching {filtered.length === 1 ? 'service' : 'services'}
                {specialty && ' in ' + specialty}
              </span>
            )}
            <button onClick={() => filter('', '', sort)}>
              Clear filters <X size={13} />
            </button>
          </div>
        )}
        {byAddress && all.errorStatus === 400 ? (
          <Empty title="Check the account address">
            Copy the full Concordium address from your wallet and try again.
          </Empty>
        ) : all.error ? (
          <ErrorBox retry={all.reload}>{all.error}</ErrorBox>
        ) : !all.data ? (
          <Loading />
        ) : profile && !records.length ? (
          <p className="muted">This account has no published services.</p>
        ) : filtered.length ? (
          <div className="cards">
            {filtered.map((o) => (
              <OfferCard
                key={o.id}
                offer={o}
                avatarUrl={
                  actor?.id === o.ownerId ? actor.avatarUrl : o.ownerAvatarUrl
                }
                queryString={params.size ? '?' + params.toString() : ''}
              />
            ))}
          </div>
        ) : (
          <Empty
            title={
              records.length
                ? 'No matching services'
                : 'No services published yet'
            }
          >
            {records.length
              ? 'Try another search or clear the specialty filter.'
              : 'Published specialist offers will appear here.'}
          </Empty>
        )}
        {records.some((o) => o.ownerId.startsWith('local:')) && (
          <p className="directory-note">
            This local directory includes services from synthetic workspace
            accounts.
          </p>
        )}
      </section>
      <Programmes />
    </>
  );
}
function SelectedBrief({ id, actor }: { id: string; actor: Actor }) {
  const q = useQuery<Brief>('/briefs/' + encodeURIComponent(id), actor.id);
  if (!q.data) return null;
  return (
    <div className="brief-context">
      <FilePlus2 size={17} />
      <span>
        Choosing a specialist for <strong>{q.data.title}</strong>
      </span>
      <a href={'/briefs/' + q.data.id} className="text-link">
        View brief
      </a>
    </div>
  );
}
export function OfferDetail({
  id,
  actor,
  requireSignIn,
  params,
}: {
  id: string;
  actor: Actor | null;
  requireSignIn: (path: string) => void;
  params: URLSearchParams;
}) {
  const directoryParams = new URLSearchParams(params);
  if (!actor) directoryParams.delete('brief');
  const directoryPath =
    '/' + (directoryParams.size ? '?' + directoryParams.toString() : '');
  const brief = directoryParams.get('brief');
  const query = brief ? '?brief=' + encodeURIComponent(brief) : '';
  const q = useQuery<Offer>('/offers/' + id, actor?.id);
  if (q.error)
    return (
      <>
        <Back to={directoryPath}>Directory</Back>
        <ErrorBox retry={q.reload}>{q.error}</ErrorBox>
      </>
    );
  if (!q.data) return <Loading />;
  const o = q.data;
  const own = o.ownerId === actor?.id;
  const account = walletAddress(o.ownerId);
  return (
    <>
      <Back to={directoryPath}>Directory</Back>
      <article className="service-sheet" aria-labelledby="service-title">
        <header className="service-masthead">
          <div className="service-identity">
            <div className="service-context">
              <Specialty value={o.specialty} />
              <span>Offer revision {o.revision}</span>
            </div>
            <h1 id="service-title">{o.title}</h1>
            <div className="service-specialist">
              <Avatar
                name={o.ownerName}
                src={own ? actor.avatarUrl : o.ownerAvatarUrl}
              />
              <div>
                <strong>
                  {account ? (
                    <a className="participant-link" href={accountPath(account)}>{o.ownerName}</a>
                  ) : o.ownerName}
                </strong>
                {o.ownerId.startsWith('local:') && <small>Local account</small>}
              </div>
            </div>
          </div>
          <section className="service-terms" aria-labelledby="service-terms-title">
            <h2 id="service-terms-title">Service terms</h2>
            <p className="service-rate">
              <strong>{ccd(o.hourlyRateMicroCcd)} CCD</strong> per hour
            </p>
            <p className="service-quote-note">
              The specialist quotes a fixed price after reviewing your brief.
            </p>
            {!!o.deadlineRates?.length && (
              <details>
                <summary>Rates by deadline</summary>
                <ul>{o.deadlineRates.map(r => (
                  <li key={r.withinDays}>Due within {r.withinDays} days · {r.multiplierBps / 100}% of the hourly rate</li>
                ))}</ul>
              </details>
            )}
            <div className="service-action">
              {own ? (
                <GoLink to={'/offers/' + id + '/edit'}>Edit offer</GoLink>
              ) : o.published ? (
                <button
                  className="button primary"
                  onClick={() => requireSignIn('/share/' + id + query)}
                >
                  <FilePlus2 size={16} />
                  Share a brief
                </button>
              ) : (
                <p>Unpublished</p>
              )}
              {own && o.published && (
                <span className="quiet">
                  <Check size={14} />
                  Published in directory
                </span>
              )}
            </div>
          </section>
        </header>
        <div className="service-information">
          <section className="service-overview">
            <h2>Service overview</h2>
            <p className="prose">{o.description}</p>
            {!!o.evidence?.length && <section>
              <h3>Portfolio and experience</h3>
              <EvidenceList label="Specialist’s sources" sources={o.evidence.map(item => ({
                ...item, label: item.title, provenance: 'specialistSource',
              }))} />
            </section>}
          </section>
          <Qualifications offer={o} />
        </div>
        {account && <PortfolioPanel account={account} />}
      </article>
    </>
  );
}
