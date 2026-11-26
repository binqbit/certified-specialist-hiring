import { formatCCD } from 'qualified-booking-wallet/src/booking.ts';
import { bytes, delivery, hex, optional, type Action } from './model';
import { WorkForm, type FormProps } from './forms';
import { file, FileField, upload } from './materials';

export function DeliveryActions({ id, actor, w, preview }: FormProps) {
  const d = w.latestDelivery,
    editable = w.phase === 'Working' || w.phase === 'CorrectionRequested';
  if (w.role !== 'buyer' && w.role !== 'specialist') return null;
  if (!d && !(editable && w.role === 'specialist')) return null;
  const late =
    w.phase === 'Disputed' &&
    w.case?.ground === 'Silence' &&
    w.case.delivery === d?.content &&
    !['Decided', 'Settled'].includes(w.case.phase);
  return (
    <section className="record-reading stack">
      <h2>Delivery</h2>
      {d && (
        <div>
          <p className="policy-id">Content {d.content}</p>
          <p>
            Submitted {new Date(d.submittedAt).toLocaleString()}.
            {d.reviewEnds &&
              ' Review ends ' + new Date(d.reviewEnds).toLocaleString() + '.'}
          </p>
        </div>
      )}
      {editable && w.role === 'specialist' && (
        <WorkForm
          title="Review delivery"
          preview={preview}
          prepare={async (data) => {
            const content = await upload(
              id,
              w.agreement,
              'delivery',
              file(data, 'delivery'),
              actor,
            );
            const details: Action['details'] = [['Content', content]];
            if (w.invoiceHash)
              details.push([
                'Pending change',
                'Submitting the delivery clears the unapproved change.',
              ]);
            return {
              method: 'submitDelivery',
              title: 'Submit delivery',
              args: {
                id: bytes(w.requestId),
                expected_agreement: bytes(w.agreement),
                previous_delivery: optional(d?.content),
                content: bytes(content),
              },
              details,
            };
          }}
        >
          <FileField name="delivery" label="Work file for the client" />
          {w.invoiceHash && (
            <p>Submitting the delivery clears the unapproved change.</p>
          )}
        </WorkForm>
      )}
      {w.phase === 'AwaitingAccess' &&
        d &&
        (w.accessReceipt ? (
          <WorkForm
            title="Review proof of access"
            preview={preview}
            prepare={() => {
              const r = w.accessReceipt!;
              if (
                hex(r.id) !== w.requestId ||
                hex(r.agreement) !== w.agreement ||
                hex(r.content) !== d.content
              )
                throw Error('The access receipt belongs to different work.');
              return {
                method: 'attestAccess',
                title: 'Record proof of client access',
                args: r,
                details: [
                  ['Content', d.content],
                  ['Access granted', new Date(r.granted_at).toLocaleString()],
                ],
              };
            }}
          />
        ) : (
          <p>Waiting for the delivery service to confirm client access.</p>
        ))}
      {w.role === 'buyer' && d && (w.phase === 'Review' || late) && (
        <WorkForm
          title="Review acceptance"
          preview={preview}
          prepare={() => ({
            method: 'acceptDelivery',
            title: 'Accept this delivery',
            args: delivery(w),
            details: [
              ['Content', d.content],
              ['Work price credited to the specialist', formatCCD(w.price)],
              [
                'On acceptance',
                late
                  ? 'This closes the booking and the non-response dispute. The parties share any earned audit fees equally.'
                  : 'This closes the booking. No further corrections can be requested.',
              ],
            ],
          })}
        />
      )}
      {w.role === 'buyer' &&
        d &&
        w.phase === 'Review' &&
        w.corrections < w.maxCorrections &&
        d.reviewEnds &&
        Date.parse(d.reviewEnds) > Date.now() && (
          <details className="revision">
            <summary>Request an included correction</summary>
            <WorkForm
              title="Review correction request"
              preview={preview}
              prepare={async (data) => {
                const reason = await upload(
                  id,
                  w.agreement,
                  'correction',
                  file(data, 'reason'),
                  actor,
                );
                return {
                  method: 'requestCorrection',
                  title: 'Request a correction',
                  args: { delivery: delivery(w), reason: bytes(reason) },
                  details: [
                    ['Delivery', d.content],
                    ['Correction document', reason],
                    [
                      'Correction',
                      String(w.corrections + 1) + ' of ' + w.maxCorrections,
                    ],
                  ],
                };
              }}
            >
              <FileField name="reason" label="Correction instructions" />
            </WorkForm>
          </details>
        )}
    </section>
  );
}
