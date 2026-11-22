import { useId, useState } from 'react';
import { ChevronDown, Fingerprint } from 'lucide-react';
import { useQuery } from './api';
import { ErrorBox, Loading } from './ui';

interface RegistryEvidence {
  state: 'matched' | 'mismatch' | 'unknown';
  issuerMetadataUrl?: string;
  schemaUrl?: string;
}
interface PolicyClaim {
  kind: 'web3Id';
  policyId: string;
  credentialType: string;
  qualificationCode: string;
  recommendedFor: string[];
  registry: { index: string; subindex: string };
  registryEvidence: RegistryEvidence;
}
interface ExternalClaim {
  kind: 'external';
  declaredTitle: string;
  declaredIssuer: string;
  verificationUrl: string;
}
interface Portfolio {
  account: string;
  finalizedBlock: string;
  profileRevision: string | null;
  claims: (PolicyClaim | ExternalClaim)[];
}

function safeSource(url: string | undefined) {
  if (!url) return;
  try {
    const source = new URL(url);
    if (source.protocol === 'https:' && !source.username && !source.password)
      return source.href;
  } catch {}
}
function ExternalLink({ url, label }: { url?: string; label: string }) {
  const href = safeSource(url);
  return href ? (
    <a className="text-link" href={href} target="_blank" rel="noreferrer">
      {label} ↗
    </a>
  ) : null;
}
function PortfolioView({ account }: { account: string }) {
  const q = useQuery<Portfolio>(
    '/chain/specialists/' + encodeURIComponent(account) + '/qualifications',
  );
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const p = q.data;
  return (
    <div className="stack compact">
      <p className="muted">
        {p.profileRevision === null
          ? 'No published portfolio at this block.'
          : 'Published portfolio, revision ' + p.profileRevision + '.'}{' '}
        {p.claims.length === 0
          ? 'No qualifications listed.'
          : 'Holder verification is required separately.'}
      </p>
      {p.claims.map((claim, i) =>
        claim.kind === 'external' ? (
          <div className="evidence" key={i}>
            <h3>{claim.declaredTitle}</h3>
            <p>{claim.declaredIssuer} · Self-declared external source</p>
            <ExternalLink url={claim.verificationUrl} label="Check issuer" />
          </div>
        ) : (
          <div className="evidence" key={i}>
            <h3>{claim.qualificationCode}</h3>
            <p>
              {claim.credentialType} ·{' '}
              {claim.registryEvidence.state === 'matched'
                ? 'Registry matches the published policy'
                : claim.registryEvidence.state === 'mismatch'
                  ? 'Registry differs from the published policy'
                  : 'Registry match unavailable'}
            </p>
            <dl className="provenance">
              <dt>Policy ID</dt>
              <dd>{claim.policyId}</dd>
              <dt>CIS-4 registry</dt>
              <dd>
                {claim.registry.index}, {claim.registry.subindex}
              </dd>
            </dl>
            {claim.recommendedFor.length > 0 && (
              <p>Recommended for {claim.recommendedFor.join(', ')}.</p>
            )}
            {claim.registryEvidence.state === 'matched' && (
              <div className="inline-links">
                <ExternalLink
                  url={claim.registryEvidence.issuerMetadataUrl}
                  label="Issuer metadata"
                />
                <ExternalLink
                  url={claim.registryEvidence.schemaUrl}
                  label="Credential schema"
                />
              </div>
            )}
          </div>
        ),
      )}
      <dl className="provenance">
        <dt>Testnet account</dt>
        <dd>{p.account}</dd>
        <dt>Finalized block</dt>
        <dd>{p.finalizedBlock}</dd>
      </dl>
    </div>
  );
}
export function PortfolioPanel({ account }: { account: string }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  return (
    <section className="programme-panel portfolio">
      <button
        type="button"
        className="disclosure"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        <Fingerprint size={20} />
        <span>
          <strong>On-chain portfolio</strong>
          <small>
            Inspect published policies and finalized Testnet evidence.
          </small>
        </span>
        <ChevronDown size={18} className={open ? 'rotate' : ''} />
      </button>
      {open && (
        <div className="disclosed" id={id}>
          <PortfolioView account={account} />
        </div>
      )}
    </section>
  );
}

export function PortfolioPicker({
  account,
  used,
  onAdd,
}: {
  account: string;
  used: Set<string>;
  onAdd: (q: {
    title: string;
    issuer: string;
    url: string;
    policyId: string;
  }) => void;
}) {
  const q = useQuery<Portfolio>(
    '/chain/specialists/' + encodeURIComponent(account) + '/qualifications',
  );
  const [selected, select] = useState('');
  if (q.error) return <ErrorBox retry={q.reload}>{q.error}</ErrorBox>;
  if (!q.data) return <Loading />;
  const policies = q.data.claims.filter(
    (c): c is PolicyClaim =>
      c.kind === 'web3Id' &&
      c.registryEvidence.state === 'matched' &&
      !used.has(c.policyId),
  );
  if (!policies.length)
    return (
      <p className="muted">
        No additional policies with matching registries in your finalized
        portfolio.
      </p>
    );
  const item = policies.find((c) => c.policyId === selected);
  function add() {
    if (!item) return;
    onAdd({
      title: item.qualificationCode,
      issuer: '',
      url: safeSource(item.registryEvidence.issuerMetadataUrl) || '',
      policyId: item.policyId,
    });
    select('');
  }
  return (
    <div className="snapshot">
      <label className="field">
        <span>Import a published portfolio policy</span>
        <select value={selected} onChange={(e) => select(e.target.value)}>
          <option value="">Choose a policy</option>
          {policies.map((c) => (
            <option key={c.policyId} value={c.policyId}>
              {c.qualificationCode} · registry {c.registry.index},
              {c.registry.subindex} · {c.policyId.slice(0, 10)}…
            </option>
          ))}
        </select>
        <small>
          Complete the issuer name and source after import. Holder proof is
          collected during booking.
        </small>
      </label>
      <button
        type="button"
        className="button secondary"
        disabled={!item}
        onClick={add}
      >
        Add policy to offer
      </button>
    </div>
  );
}
