import type { Actor } from '../accounts/model';
import type { BriefRequirements, DeadlineRate } from './model';
import type { EvidenceSource } from '../evidence/model';
import { Field } from '../shared/ui';
import { dateLabel, duration, today } from '../shared/format';
import { EvidenceFields } from '../evidence/EvidenceFields';

export const emptyRequirements: BriefRequirements = {
  estimatedMinutes: null,
  latestDeadline: null,
  specialty: null,
  acceptedPolicyIds: [],
  preferredPolicyIds: [],
  sharedEvidence: [],
};

export function BriefMatchingFields({
  actor, deadline, value,
  change,
}: {
  actor: Actor;
  deadline: string;
  value: BriefRequirements;
  change: (v: BriefRequirements) => void;
}) {
  const settings = [
    value.estimatedMinutes ? duration(value.estimatedMinutes) + ' estimated' : null,
    value.latestDeadline ? 'Flexible until ' + dateLabel(value.latestDeadline) : null,
    value.specialty,
    value.acceptedPolicyIds.length ? 'Accepted policies (' + value.acceptedPolicyIds.length + ')' : null,
    value.preferredPolicyIds.length ? 'Preferred policies (' + value.preferredPolicyIds.length + ')' : null,
  ].filter(Boolean);
  return (
    <>
      <details className="matching-preferences">
        <summary>
          Specialist matching preferences
          <small>{settings.length ? settings.join(' · ') : 'Optional effort, dates, specialty and qualifications'}</small>
        </summary>
        <div className="stack compact">
          <div className="field-grid">
            <Field label="Estimated effort (minutes, optional)">
              <input
                type="number"
                min="1"
                max="2147483647"
                value={value.estimatedMinutes ?? ''}
                onChange={(e) =>
                  change({
                    ...value,
                    estimatedMinutes: e.target.value
                      ? Number(e.target.value)
                      : null,
                  })
                }
              />
            </Field>
            <Field label="Latest acceptable date (optional)">
              <input
                type="date"
                min={deadline >= today() ? deadline : today()}
                value={value.latestDeadline ?? ''}
                onChange={(e) =>
                  change({ ...value, latestDeadline: e.target.value || null })
                }
              />
            </Field>
          </div>
          <Field label="Required specialty (optional)">
            <input
              maxLength={80}
              value={value.specialty ?? ''}
              onChange={(e) =>
                change({ ...value, specialty: e.target.value || null })
              }
            />
          </Field>
          {(['acceptedPolicyIds', 'preferredPolicyIds'] as const).map((k) => (
            <Field
              key={k}
              label={
                k === 'acceptedPolicyIds'
                  ? 'Acceptable Web3 ID policies (any one)'
                  : 'Preferred Web3 ID policies (optional)'
              }
              help="Enter one published policy ID per line. Each ID pins its issuer and programme."
            >
              <textarea
                rows={2}
                maxLength={1040}
                defaultValue={value[k].join('\n')}
                onChange={(e) =>
                  change({
                    ...value,
                    [k]: e.target.value.split(/\s+/).filter(Boolean),
                  })
                }
              />
            </Field>
          ))}
        </div>
      </details>
      <EvidenceFields actor={actor} context="brief"
        items={value.sharedEvidence}
        change={(sharedEvidence) => change({ ...value, sharedEvidence })}
      />
    </>
  );
}
export function OfferMatchingFields({
  actor, rates,
  changeRates,
  evidence,
  changeEvidence,
}: {
  actor: Actor;
  rates: DeadlineRate[];
  changeRates: (r: DeadlineRate[]) => void;
  evidence: EvidenceSource[];
  changeEvidence: (v: EvidenceSource[]) => void;
}) {
  return (
    <section className="stack compact">
      <h2>Deadline pricing</h2>
      <p className="muted">
        The base hourly rate applies outside these windows. For overlapping
        windows the shortest matching threshold applies.
      </p>
      {rates.map((r, index) => (
        <fieldset key={index} className="qual-field">
          <legend>Deadline rate {index + 1}</legend>
          <div className="field-grid">
            <Field label="Due within (days, 0 for today)">
              <input
                required
                type="number"
                min="0"
                max="365"
                value={r.withinDays}
                onChange={(e) =>
                  changeRates(
                    rates.map((v, i) =>
                      i === index
                        ? { ...v, withinDays: Number(e.target.value) }
                        : v,
                    ),
                  )
                }
              />
            </Field>
            <Field label="Percentage of base rate">
              <input
                required
                type="number"
                min=".01"
                max="42949672.95"
                step=".01"
                value={r.multiplierBps / 100}
                onChange={(e) =>
                  changeRates(
                    rates.map((v, i) =>
                      i === index
                        ? {
                            ...v,
                            multiplierBps: Math.round(
                              Number(e.target.value) * 100,
                            ),
                          }
                        : v,
                    ),
                  )
                }
              />
            </Field>
          </div>
          <button
            type="button"
            className="text-link"
            onClick={() => changeRates(rates.filter((_, i) => i !== index))}
          >
            Remove deadline rate
          </button>
        </fieldset>
      ))}
      {rates.length < 366 && (
        <button
          type="button"
          className="button secondary fit"
          onClick={() =>
            changeRates([
              ...rates,
              {
                withinDays: Math.min(365, (rates.at(-1)?.withinDays ?? -1) + 1),
                multiplierBps: 10000,
              },
            ])
          }
        >
          Add deadline rate
        </button>
      )}
      <EvidenceFields actor={actor} context="offer" items={evidence} change={changeEvidence} />
    </section>
  );
}
