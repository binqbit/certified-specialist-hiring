import { useState } from 'react';
import { Check, Clock, FileWarning, HelpCircle, X } from 'lucide-react';
import { AccountAddress } from '@concordium/web-sdk/types';
import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { ChoiceField } from '../ChoiceField';
import { Field } from '../ui';
import { bytes, hex, key, optional } from './model';
import { amt, namedAmount, WorkForm, type FormProps } from './forms';
import { file, FileField, upload, readMaterial } from './materials';
import {
  commitment,
  commitmentMessage,
  settlementArgs,
  settlementFromMaterial,
  type Distribution,
} from './transaction';

function sameAccount(left: string | null, right: string) {
  return (
    !!left &&
    AccountAddress.isAlias(
      AccountAddress.fromBase58(left),
      AccountAddress.fromBase58(right),
    )
  );
}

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
export function CaseActions({ w, actor, preview, id }: FormProps) {
  const c = w.case;
  const [answer, setAnswer] = useState('Yes');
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
  return (
    <section className="record-reading stack">
      <h2>Audit case</h2>
      <p>
        {c.phase} · {new Date(c.deadline).toLocaleString()} · {c.ground} claim
      </p>
      <p>
        Does the evidence support the claimant’s claim and requested
        compensation of {formatCCD(c.compensation)}? A yes upholds the claim. A
        no dismisses it. Question commitment{' '}
        <span className="policy-id">{c.question}</span>
      </p>
      <dl className="funding-amounts">
        {[
          ['Claimant', c.claimant],
          ['Respondent', c.respondent],
          ['Disputed clause', c.clause],
          ['Evidence', c.evidence],
          ['Response', c.response],
          ['First round', tally(c.first)],
          ['Repeat round', tally(c.repeat)],
          ['Fallback auditor', c.activeFallback],
          ['Fallback report', c.fallbackReport],
          ['Verdict', c.decision],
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
          title="Review auditor decision"
          preview={preview}
          prepare={async (data) => {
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
          <ChoiceField
            label="Answer to the case question"
            value={answer}
            onChange={setAnswer}
            options={[
              { value: 'Yes', label: 'Yes', icon: Check },
              { value: 'No', label: 'No', icon: X },
              ...(panel
                ? [
                    {
                      value: 'Insufficient',
                      label: 'Insufficient evidence',
                      icon: HelpCircle,
                    },
                  ]
                : []),
            ]}
          />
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
              ['Window', terms.window_ms + ' milliseconds'],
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
          <input
            type="number"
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

export function Settlements({ w, preview, actor, id }: FormProps) {
  if (
    !['buyer', 'specialist'].includes(w.role) ||
    ['Closed', 'AwaitingConfirmation'].includes(w.phase)
  )
    return null;
  const c = w.case,
    direct = w.directSettlement,
    me = actor.id.replace(/^wallet:testnet:/, '');
  if (c?.phase === 'Decided') return null;
  function detailsFor(values: Distribution): [string, string][] {
    const {
      specialist_work,
      buyer_compensation_paid,
      specialist_compensation_paid,
    } = values;
    if (BigInt(specialist_work) > BigInt(w.price))
      throw Error('The specialist share exceeds the work price.');
    return [
      ['Work price to specialist', formatCCD(specialist_work)],
      [
        'Work price returned to client',
        formatCCD(String(BigInt(w.price) - BigInt(specialist_work))),
      ],
      [
        'Client compensation paid to specialist',
        formatCCD(buyer_compensation_paid),
      ],
      [
        'Specialist compensation paid to client',
        formatCCD(specialist_compensation_paid),
      ],
    ];
  }
  const stored =
    c?.settlementHash &&
    w.materials.some(
      (m) =>
        m.agreement === w.agreement &&
        m.kind === 'settlement' &&
        m.digest === c.settlementHash,
    );
  return (
    <details className="record-reading revision">
      <summary>Settle by mutual agreement</summary>
      {direct && (
        <div className="stack compact">
          <p>
            Proposed by {direct.proposer}. Work share to specialist{' '}
            {formatCCD(direct.terms.specialist_work)}. Client pays{' '}
            {formatCCD(direct.terms.buyer_compensation_paid)} compensation.
            Specialist pays{' '}
            {formatCCD(direct.terms.specialist_compensation_paid)} compensation.
          </p>
          <WorkForm
            title={
              sameAccount(direct.proposer, me)
                ? 'Review settlement withdrawal'
                : 'Review offered settlement'
            }
            preview={preview}
            prepare={async () => {
              if (
                hex(direct.terms.id) !== w.requestId ||
                hex(direct.terms.agreement) !== w.agreement ||
                (await commitment(
                  w,
                  'proposeDirectSettlement',
                  direct.terms,
                  direct.proposer,
                )) !== direct.digest
              )
                throw Error(
                  'Settlement details differ from the committed offer.',
                );
              return {
                method: sameAccount(direct.proposer, me)
                  ? 'withdrawDirectSettlement'
                  : 'acceptDirectSettlement',
                title: sameAccount(direct.proposer, me)
                  ? 'Withdraw settlement'
                  : 'Accept settlement',
                args: {
                  id: bytes(w.requestId),
                  agreement: bytes(w.agreement),
                  digest: bytes(direct.digest),
                },
                details: [
                  [
                    'Work share to specialist',
                    formatCCD(direct.terms.specialist_work),
                  ],
                  [
                    'Client compensation paid',
                    formatCCD(direct.terms.buyer_compensation_paid),
                  ],
                  [
                    'Specialist compensation paid',
                    formatCCD(direct.terms.specialist_compensation_paid),
                  ],
                ],
              };
            }}
          />
        </div>
      )}
      {c?.settlementHash && (
        <div className="stack compact">
          <p className="policy-id">
            {c.phase === 'Settled' ? 'Agreed' : 'Offered'} settlement{' '}
            {c.settlementHash}
          </p>
          {sameAccount(c.settlementProposer, me) && c.phase !== 'Settled' && (
            <WorkForm
              title="Review settlement withdrawal"
              preview={preview}
              prepare={() => ({
                method: 'withdrawSettlement',
                title: 'Withdraw offered settlement',
                args: key(w),
                details: [
                  ['Case', c.id],
                  ['Offer', c.settlementHash!],
                ],
              })}
            />
          )}
          {stored &&
            (!sameAccount(c.settlementProposer, me) ||
              c.phase === 'Settled') && (
              <WorkForm
                title={
                  c.phase === 'Settled'
                    ? 'Review agreed distribution'
                    : 'Review offered distribution'
                }
                preview={preview}
                prepare={async () => {
                  const material = await readMaterial(
                    id,
                    c.settlementHash!,
                    actor,
                  );
                  const values = await settlementFromMaterial(
                    w,
                    material,
                    c.settlementHash!,
                  );
                  return {
                    method:
                      c.phase === 'Settled'
                        ? 'applySettlement'
                        : 'agreeWorkSettlement',
                    title:
                      c.phase === 'Settled'
                        ? 'Apply agreed settlement'
                        : 'Accept this settlement',
                    args: settlementArgs(w, values),
                    details: detailsFor(values),
                  };
                }}
              />
            )}
        </div>
      )}
      {(!stored || c?.phase !== 'Settled') && (
        <WorkForm
          title={
            c?.phase === 'Settled'
              ? 'Review final settlement'
              : 'Review settlement terms'
          }
          preview={preview}
          prepare={async (data) => {
            const values = {
              specialist_work: namedAmount(data, 'work'),
              buyer_compensation_paid: namedAmount(data, 'buyer'),
              specialist_compensation_paid: namedAmount(data, 'specialist'),
            };
            const details = detailsFor(values);
            const shared = {
              id: bytes(w.requestId),
              agreement: bytes(w.agreement),
              ...values,
            };
            if (!c)
              return {
                method: 'proposeDirectSettlement',
                title: 'Propose settlement',
                args: { ...shared, expected_sequence: w.settlementSequence },
                details,
              };
            const args = settlementArgs(w, values);
            if (
              c.phase === 'Settled' &&
              (await commitment(w, 'agreeWorkSettlement', args)) !==
                c.settlementHash
            )
              throw Error('Enter the amounts from the agreed settlement.');
            if (c.phase !== 'Settled') {
              const preimage = commitmentMessage(
                w,
                'agreeWorkSettlement',
                args,
              );
              await upload(
                id,
                w.agreement,
                'settlement',
                new File([preimage], 'settlement.bin'),
                actor,
              );
            }
            return {
              method:
                c.phase === 'Settled'
                  ? 'applySettlement'
                  : 'agreeWorkSettlement',
              title:
                c.phase === 'Settled'
                  ? 'Apply agreed settlement'
                  : 'Approve these settlement terms',
              args,
              details,
            };
          }}
        >
          <p>
            Both account holders must approve the same distribution. The
            contract accounts for review fees and returns unused reserves.
          </p>
          {amt('work', 'Work price allocated to specialist (CCD)')}
          {amt('buyer', 'Compensation paid by client (CCD)')}
          {amt('specialist', 'Compensation paid by specialist (CCD)')}
        </WorkForm>
      )}
    </details>
  );
}
