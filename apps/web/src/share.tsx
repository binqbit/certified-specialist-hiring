import { useState } from 'react';
import {
  ArrowRight,
  Award,
  CircleMinus,
  Eye,
  FileText,
  Fingerprint,
  FolderOpen,
  LockKeyhole,
} from 'lucide-react';
import { go } from './navigation';
import { useQuery, useWrite } from './api';
import type { Actor, Brief, Offer, Proposal } from './api';
import { ChoiceField } from './ChoiceField';
import { Back, ccd, dateLabel, Empty, ErrorBox, GoLink, Loading } from './ui';

export function Share({
  actor,
  id,
  briefId,
}: {
  actor: Actor;
  id: string;
  briefId?: string;
}) {
  const offers = useQuery<Offer>('/offers/' + id, actor.id);
  const briefs = useQuery<Brief[]>('/briefs', actor.id);
  const [selected, select] = useState(briefId || '');
  const [qualification, setQualification] = useState('');
  const change = useWrite(actor);
  if (offers.error || briefs.error)
    return (
      <ErrorBox
        retry={() => {
          offers.reload();
          briefs.reload();
        }}
      >
        {offers.error || briefs.error}
      </ErrorBox>
    );
  if (!offers.data || !briefs.data) return <Loading />;
  const o = offers.data;
  const b = briefs.data.find((item) => item.id === selected);
  const create = '/briefs/new?offer=' + encodeURIComponent(id);
  const selectedPolicy = o.qualifications[Number(qualification) - 1]?.policyId;
  const accepted = b?.requirements?.acceptedPolicyIds ?? [];
  const policyAllowed =
    !accepted.length || (selectedPolicy && accepted.includes(selectedPolicy));
  async function share() {
    if (!b) return;
    const proposal = await change.write<Proposal>('/proposals', {
      briefId: b.id,
      briefRevision: b.revision,
      offerId: o.id,
      offerRevision: o.revision,
      requiredQualification: qualification
        ? o.qualifications[Number(qualification) - 1]
        : null,
    });
    if (proposal) go('/proposals/' + proposal.id);
  }
  return (
    <>
      <Back to={'/offers/' + id}>Offer details</Back>
      <div className="page-title">
        <h1>Share a brief</h1>
        <p>
          Send a snapshot to {o.ownerName} for “{o.title}”.
        </p>
      </div>
      {!o.published || o.ownerId === actor.id ? (
        <ErrorBox>
          Choose another specialist’s published offer to share a brief.
        </ErrorBox>
      ) : !briefs.data.length ? (
        <Empty
          title="Create your first brief"
          action={<GoLink to={create}>Create brief</GoLink>}
        >
          Save the scope, deadline and acceptance criteria first. You will
          review them here before sharing.
        </Empty>
      ) : (
        <section className="form-panel workspace-form">
          <ChoiceField
            label="Private brief"
            value={b?.id ?? ''}
            onChange={select}
            options={[
              { value: '', label: 'Select a brief', icon: FolderOpen },
              ...briefs.data.map((item) => ({
                value: item.id,
                label: item.title,
                icon: FileText,
              })),
            ]}
          />
          <a className="text-link spaced" href={create}>
            Create another brief <ArrowRight size={14} />
          </a>
          {b && (
            <>
              <div className="snapshot">
                <h2>
                  <Eye size={18} />
                  What {o.ownerName} will see
                </h2>
                <h3>{b.title}</h3>
                <p className="prose">{b.description}</p>
                <h4>Acceptance criteria</h4>
                <p className="prose">{b.criteria}</p>
                <p>Due {dateLabel(b.deadline)} (UTC)</p>
                {b.requirements?.sharedEvidence.map((e) => (
                  <p key={e.url}>
                    <a href={e.url} target="_blank" rel="noreferrer">
                      {e.title}
                    </a>{' '}
                    · Checked {dateLabel(e.observedOn)}
                  </p>
                ))}
                <ChoiceField
                  label="Required qualification"
                  help="A selected claim still needs independent verification."
                  value={qualification}
                  onChange={setQualification}
                  options={[
                    {
                      value: '',
                      label: 'No specified qualification',
                      icon: CircleMinus,
                    },
                    ...o.qualifications.map((q, i) => ({
                      value: String(i + 1),
                      label: q.title + ' · ' + q.issuer,
                      icon: q.policyId ? Fingerprint : Award,
                    })),
                  ]}
                />
              </div>
              {!policyAllowed && (
                <p>
                  Select an acceptable Web3 ID policy from your brief, or choose
                  a different specialist.
                </p>
              )}
              {!selectedPolicy && (
                <p className="muted">
                  Funding a wallet booking requires a published Web3 ID policy.
                  An external award can be reviewed independently.
                </p>
              )}
              <div className="info-note">
                <LockKeyhole size={16} />
                <span>
                  Your budget limit of {ccd(b.budgetMicroCcd)} CCD stays
                  private. Sharing requests a quote and reserves no funds.
                </span>
              </div>
              {change.error && (
                <ErrorBox
                  retry={
                    change.conflict
                      ? () => {
                          offers.reload();
                          briefs.reload();
                          setQualification('');
                        }
                      : undefined
                  }
                  label="Reload records"
                >
                  {change.error}
                </ErrorBox>
              )}
              <div className="form-actions">
                <button
                  className="button primary"
                  disabled={change.busy || !policyAllowed}
                  onClick={share}
                >
                  {change.busy ? 'Sharing…' : 'Share brief'}
                  <ArrowRight size={16} />
                </button>
              </div>
            </>
          )}
        </section>
      )}
    </>
  );
}
