import { NumberInput } from '../shared/NumberInput';
import { useId, useState } from 'react';
import { focusFirstInvalid } from '../shared/validation';
import { Clock, FileWarning } from 'lucide-react';
import { AccountAddress } from '@concordium/web-sdk/types';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { ChoiceField } from '../shared/ChoiceField';
import { Field } from '../shared/ui';
import { bytes, key, optional, sameAccount } from './model';
import { amt, namedAmount, WorkForm, type FormProps } from './forms';
import { file, FileField, upload } from './materials';
import { commitment } from './transaction';

export function Opening({ w, actor, preview, id }: FormProps) {
  const [ground, setGround] = useState('Performance');
  if (
    !['buyer', 'specialist'].includes(w.role) ||
    ['Disputed', 'Closed', 'AwaitingConfirmation'].includes(w.phase)
  )
    return null;
  const silence =
    w.role === 'specialist' &&
    w.phase === 'Review' &&
    w.latestDelivery?.reviewEnds &&
    Date.parse(w.latestDelivery.reviewEnds) <= Date.now();
  return (
    <details className="record-reading revision">
      <summary>Open a dispute</summary>
      <WorkForm
        title="Review claim"
        preview={preview}
        prepare={async (data) => {
          const clause = await upload(
            id,
            w.agreement,
            'clause',
            file(data, 'clause'),
            actor,
          );
          const evidence = await upload(
            id,
            w.agreement,
            'evidence',
            file(data, 'evidence'),
            actor,
          );
          const compensation = namedAmount(data, 'compensation');
          return {
            method: 'openWorkDispute',
            title: 'Open a dispute',
            args: {
              id: bytes(w.requestId),
              agreement: bytes(w.agreement),
              delivery: optional(w.latestDelivery?.content),
              ground: { [ground]: [] },
              clause: bytes(clause),
              evidence: bytes(evidence),
              compensation,
            },
            details: [
              ['Ground', ground],
              ['Disputed clause', clause],
              ['Evidence', evidence],
              ['Compensation requested', formatCCD(compensation)],
            ],
          };
        }}
      >
        <ChoiceField
          label="Ground for the claim"
          value={ground}
          onChange={setGround}
          options={[
            {
              value: 'Performance',
              label: 'Disputed performance',
              icon: FileWarning,
            },
            ...(silence
              ? [
                  {
                    value: 'Silence',
                    label: 'Review window ended without a response',
                    icon: Clock,
                  },
                ]
              : []),
          ]}
        />
        <FileField name="clause" label="Disputed agreement clause" />
        <FileField name="evidence" label="Claim and supporting evidence" />
        {amt('compensation', 'Compensation requested (CCD)')}
      </WorkForm>
    </details>
  );
}
function tally(value: { yes: number; no: number; insufficient: number }) {
  return value.yes + value.no + value.insufficient
    ? value.yes +
        ' yes · ' +
        value.no +
        ' no · ' +
        value.insufficient +
        ' insufficient'
    : null;
}
function CaseAnswer({ panel }: { panel: boolean }) {
  const errorId = useId();
  const [missing, setMissing] = useState(false);
  const answers = [
    ['Yes', 'Yes · uphold the claim'],
    ['No', 'No · dismiss the claim'],
    ...(panel ? [['Insufficient', 'Insufficient evidence']] : []),
  ];
  return (
    <fieldset className="work-answers" aria-describedby={missing ? errorId : undefined}
      onChange={() => setMissing(false)}
      onInvalid={(event) => {
        const input = event.target;
        if (!(input instanceof HTMLInputElement)) return;
        event.preventDefault();
        setMissing(true);
        focusFirstInvalid(input);
      }}>
      <legend>Answer to the case question</legend>
      {answers.map(([value, label]) => (
        <label key={value}>
          <input type="radio" name="answer" value={value} required aria-invalid={missing || undefined} />
          {label}
        </label>
      ))}
      {missing && <p className="field-error" id={errorId}>Choose an answer to the case question.</p>}
    </fieldset>
  );
}

export function CaseActions({ w, actor, preview, id }: FormProps) {
  const c = w.case;
  if (!c) return null;
  const me = actor.id.replace(/^wallet:testnet:/, '');
  const response = w.role === 'buyer' || w.role === 'specialist';
  const panel =
    w.role === 'panel' &&
    (c.phase === 'First' || c.phase === 'Repeat') &&
    !(c.phase === 'First' ? c.ownFirstReport : c.ownRepeatReport);
  async function verifyQuestion() {
    if (
      !c?.clause ||
      (await commitment(
        w,
        'openWorkDispute',
        {
          id: bytes(w.requestId),
          agreement: bytes(w.agreement),
          ground: { [c.ground]: [] },
          delivery: optional(c.delivery),
          clause: bytes(c.clause),
          evidence: bytes(c.evidence),
          compensation: c.compensation,
        },
        c.claimant,
      )) !== c.question
    )
      throw Error(
        'Claim details differ from the committed financial question.',
      );
  }
  const fallback = w.role === 'fallback' && c.phase === 'Fallback';
  const stage = {
    Response: c.response
      ? 'Response submitted'
      : 'Awaiting the respondent’s evidence',
    First: 'First panel review',
    Repeat: 'Repeat panel review',
    Fallback: 'Fallback auditor review',
    Decided:
      c.decision === 'Yes'
        ? 'Final verdict · claim upheld'
        : c.decision === 'No'
          ? 'Final verdict · claim dismissed'
          : 'Final verdict issued',
    Settled: 'Settlement agreed',
    Unresolved:
      'No verdict · the parties can agree on a replacement arbitrator',
  }[c.phase];
  const activeRound = ['Response', 'First', 'Repeat', 'Fallback'].includes(
    c.phase,
  );
  const ownReport =
    (c.phase === 'First' && c.ownFirstReport) ||
    (c.phase === 'Repeat' && c.ownRepeatReport);
  return (
    <section className="record-reading stack">
      <h2>Audit case</h2>
      <div>
        <strong>{stage}</strong>
        {activeRound && (
          <p>
            Round ends{' '}
            <time dateTime={c.deadline}>
              {new Date(c.deadline).toLocaleString('en', {
                dateStyle: 'medium',
                timeStyle: 'short',
                timeZone: 'UTC',
              })}{' '}
              UTC
            </time>
            .
          </p>
        )}
        {ownReport && <p>Your report has been recorded for this round.</p>}
      </div>
      <p>
        Does the evidence support the claimant’s{' '}
        {c.ground === 'Silence' ? 'non-response' : 'performance'} claim and
        requested compensation of <strong>{formatCCD(c.compensation)}</strong>?
      </p>
      <details className="work-details">
        <summary>Parties, evidence and voting record</summary>
        <dl className="funding-amounts">
          {[
            ['Claimant', c.claimant],
            ['Respondent', c.respondent],
            ['Disputed clause', c.clause],
            ['Evidence', c.evidence],
            ['Question commitment', c.question],
            ['Response', c.response],
            ['First round', tally(c.first)],
            ['Repeat round', tally(c.repeat)],
            ['Fallback auditor', c.activeFallback],
            ['Fallback report', c.fallbackReport],
            ['Your first report', c.ownFirstReport],
            ['Your repeat report', c.ownRepeatReport],
          ]
            .filter(([, v]) => !!v)
            .map(([label, v]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd className="policy-id">{v}</dd>
              </div>
            ))}
        </dl>
      </details>
      {response &&
        sameAccount(c.respondent, me) &&
        c.phase === 'Response' &&
        !c.response && (
          <WorkForm
            title="Review case response"
            preview={preview}
            prepare={async (data) => {
              const digest = await upload(
                id,
                w.agreement,
                'response',
                file(data, 'response'),
                actor,
              );
              return {
                method: 'respondCase',
                title: 'Submit your response',
                args: { key: key(w), digest: bytes(digest) },
                details: [
                  ['Case', c.id],
                  ['Response document', digest],
                ],
              };
            }}
          >
            <FileField
              name="response"
              label="Response and supporting evidence"
            />
          </WorkForm>
        )}
      {(panel || fallback) && (
        <WorkForm
          key={c.id + c.phase}
          title="Review auditor decision"
          preview={preview}
          prepare={async (data) => {
            const answer = data.get('answer');
            if (
              answer !== 'Yes' &&
              answer !== 'No' &&
              !(panel && answer === 'Insufficient')
            )
              throw Error('Choose your finding before reviewing the report.');
            await verifyQuestion();
            const digest = await upload(
              id,
              w.agreement,
              'report',
              file(data, 'report'),
              actor,
            );
            return {
              method: panel ? 'submitReview' : 'submitFallback',
              title: panel ? 'Submit panel review' : 'Submit fallback decision',
              args: panel
                ? {
                    key: key(w),
                    round: { [c.phase]: [] },
                    answer: { [answer]: [] },
                    report: bytes(digest),
                  }
                : {
                    key: key(w),
                    decision: { [answer]: [] },
                    report: bytes(digest),
                  },
              details: [
                ['Case', c.id],
                ['Requested compensation', formatCCD(c.compensation)],
                ['Answer', answer],
                ['Report', digest],
              ],
            };
          }}
        >
          <CaseAnswer panel={panel} />
          <FileField label="Private audit report" name="report" />
        </WorkForm>
      )}
      {response && c.phase === 'Decided' && w.phase !== 'Closed' && (
        <WorkForm
          title="Review verdict settlement"
          preview={preview}
          prepare={() => ({
            method: 'applyVerdict',
            title: 'Apply the final verdict',
            args: bytes(w.requestId),
            details: [
              ['Case', c.id],
              ['Question', c.question],
            ],
          })}
        />
      )}
      {response && w.phase === 'Disputed' && c.phase === 'Unresolved' && (
        <Replacement {...{ w, actor, id, preview }} />
      )}
    </section>
  );
}
function Replacement({ w, actor, preview }: FormProps) {
  const c = w.case!,
    proposed = c.replacementProposal,
    me = actor.id.replace(/^wallet:testnet:/, '');
  const terms = proposed?.terms;
  return (
    <details className="revision">
      <summary>Agree a replacement arbitrator</summary>
      {proposed && (
        <p>
          Proposed by {proposed.proposer}. Auditor {terms!.auditor.account} ·{' '}
          {formatCCD(terms!.fee)} · {Number(terms!.window_ms) / 3600000} hours.
        </p>
      )}
      {proposed && terms && !sameAccount(proposed.proposer, me) && (
        <WorkForm
          title="Review the offered replacement"
          preview={preview}
          prepare={() => ({
            method: 'agreeReplacement',
            title: 'Accept the proposed replacement arbitrator',
            args: {
              key: key(w),
              expected_revision: c.replacementRevision,
              terms: {
                auditor: {
                  account: terms.auditor.account,
                  revision: BigInt(terms.auditor.revision),
                },
                fee: terms.fee,
                window_ms: BigInt(terms.window_ms),
              },
            },
            details: [
              ['Auditor', terms.auditor.account],
              ['Terms revision', terms.auditor.revision],
              ['Fee', formatCCD(terms.fee)],
              ['Decision window', Number(terms.window_ms) / 3600000 + ' hours'],
            ],
          })}
        />
      )}
      {proposed && sameAccount(proposed.proposer, me) && (
        <WorkForm
          title="Review replacement withdrawal"
          preview={preview}
          prepare={() => ({
            method: 'withdrawReplacement',
            title: 'Withdraw replacement terms',
            args: { key: key(w), expected_revision: c.replacementRevision },
            details: [['Case', c.id]],
          })}
        />
      )}
      <WorkForm
        title="Review replacement terms"
        preview={preview}
        prepare={(data) => {
          const account = String(data.get('account'));
          AccountAddress.fromBase58(account);
          const rawRevision = String(data.get('revision')),
            rawWindow = String(data.get('hours'));
          if (
            !/^\d+$/.test(rawRevision) ||
            BigInt(rawRevision) > 18446744073709551615n ||
            !/^[1-9]\d*$/.test(rawWindow) ||
            BigInt(rawWindow) * 3600000n > 18446744073709551615n
          )
            throw Error(
              'Enter a valid auditor revision and positive whole hours.',
            );
          const fee = namedAmount(data, 'fee');
          return {
            method: 'agreeReplacement',
            title: 'Approve replacement terms',
            args: {
              key: key(w),
              expected_revision: c.replacementRevision,
              terms: {
                auditor: { account, revision: BigInt(rawRevision) },
                fee,
                window_ms: BigInt(rawWindow) * 3600000n,
              },
            },
            details: [
              ['Auditor', account],
              ['Terms revision', rawRevision],
              ['Fee', formatCCD(fee)],
              ['Window', rawWindow + ' hours'],
            ],
          };
        }}
      >
        <Field label="Registered auditor account">
          <input
            name="account"
            defaultValue={terms?.auditor.account}
            required
          />
        </Field>
        <Field label="Auditor terms revision">
          <input
            name="revision"
            inputMode="numeric"
            pattern="[0-9]+"
            defaultValue={terms?.auditor.revision}
            required
          />
        </Field>
        <Field label="Quoted fallback fee (CCD)">
          <input
            name="fee"
            inputMode="decimal"
            defaultValue={terms ? microInput(terms.fee) : '0'}
            required
          />
        </Field>
        <Field label="Decision window (hours)">
          <NumberInput
            min="1"
            step="1"
            name="hours"
            defaultValue={terms ? Number(terms.window_ms) / 3600000 : 24}
            required
          />
        </Field>
      </WorkForm>
    </details>
  );
}
function microInput(n: string) {
  const x = BigInt(n);
  return x / 1000000n + '.' + String(x % 1000000n).padStart(6, '0');
}
