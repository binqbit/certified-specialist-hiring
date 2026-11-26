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
import { go } from '../app/navigation';
import { useQuery, useWrite } from '../shared/api';
import type { Actor } from '../accounts/model';
import type { Brief, Offer, Proposal } from './model';
import { ChoiceField } from '../shared/ChoiceField';
import { ProjectSources } from '../evidence/EvidenceList';
import { Back, Empty, ErrorBox, GoLink, Loading } from '../shared/ui';
import { ccd, dateLabel, today } from '../shared/format';

export default function Share({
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
  const eligible = o.qualifications.map((claim, index) => ({ claim, value: String(index + 1) }))
    .filter(({ claim }) => !accepted.length || (claim.policyId && accepted.includes(claim.policyId)));
  const missingPolicy = accepted.length > 0 && eligible.length === 0;
  const policyAllowed = !accepted.length || eligible.some((option) => option.value === qualification);
  const expired = !!b && b.deadline < today();
  const params = new URLSearchParams(location.search);
  if (selected) params.set('brief', selected);
  else params.delete('brief');
  const back = '/offers/' + encodeURIComponent(id) + (params.size ? '?' + params.toString() : '');
  async function share() {
    if (!b || expired || !policyAllowed) return;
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
      <Back to={back}>Offer details</Back>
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
            onChange={(value) => {
              select(value);
              setQualification('');
            }}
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
                <ProjectSources sources={b.requirements?.sharedEvidence} />
                {eligible.length > 0 && (
                  <ChoiceField
                    label="Required qualification"
                    help={accepted.length
                      ? 'Choose an accepted programme for this invitation. The specialist proves it when confirming the booking.'
                      : 'You can request a listed qualification. The issuer and holder still need verification.'}
                    value={qualification}
                    onChange={setQualification}
                    options={[
                      {
                        value: '',
                        label: accepted.length ? 'Choose an accepted programme' : 'No specified qualification',
                        icon: accepted.length ? Fingerprint : CircleMinus,
                      },
                      ...eligible.map(({ claim, value }) => ({
                        value,
                        label: claim.title + ' · ' + claim.issuer,
                        icon: claim.policyId ? Fingerprint : Award,
                      })),
                    ]}
                  />
                )}
              </div>
              {expired && (
                <p className="invitation-guidance">
                  This brief’s deadline has passed.{' '}
                  <a className="text-link" href={'/briefs/' + encodeURIComponent(b.id) + '/edit?offer=' + encodeURIComponent(id)}>
                    Update the deadline
                  </a>
                </p>
              )}
              {missingPolicy ? (
                <p className="invitation-guidance">
                  This offer lists none of the Web3 ID programmes accepted by your brief.{' '}
                  <a className="text-link" href={'/?brief=' + encodeURIComponent(b.id)}>
                    Find another specialist
                  </a>
                </p>
              ) : !selectedPolicy && !accepted.length && (
                <p className="muted">
                  You can request a quote now. Funding a wallet booking requires a published Web3 ID policy.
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
                  disabled={change.busy || expired || !policyAllowed}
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
