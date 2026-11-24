import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { bytes, hex, key, sameAccount } from './model';
import { amt, namedAmount, WorkForm, type FormProps } from './forms';
import { readMaterial, upload } from './materials';
import {
  commitment,
  commitmentMessage,
  settlementArgs,
  settlementFromMaterial,
  type Distribution,
} from './transaction';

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
