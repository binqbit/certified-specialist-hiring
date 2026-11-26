import { useState, type FormEvent } from 'react';
import { Check, CircleHelp, PencilLine } from 'lucide-react';
import type { Actor } from '../../accounts/model';
import { useWrite } from '../../shared/api';
import { ChoiceField } from '../../shared/ChoiceField';
import { ErrorBox, Field } from '../../shared/ui';
import { safeSource } from '../../evidence/source-url';

const answers = [
  { value: 'confirmed', label: 'Confirm', icon: Check },
  { value: 'needsRevision', label: 'Request a revision', icon: PencilLine },
  { value: 'notKnown', label: 'I don’t know yet', icon: CircleHelp },
];

export function ClarificationReply({
  actor,
  path,
  questionId,
  revision,
  refresh,
}: {
  actor: Actor;
  path: string;
  questionId: string;
  revision: number;
  refresh: () => void;
}) {
  const action = useWrite(actor);
  const [answer, setAnswer] = useState('');
  const [error, setError] = useState('');
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError('');
    const form = new FormData(event.currentTarget);
    const note = String(form.get('note') ?? '').trim();
    const sourceUrl = String(form.get('sourceUrl') ?? '').trim();
    if (!answer) return setError('Choose a response before sharing.');
    if (sourceUrl && (!safeSource(sourceUrl) || !note)) {
      return setError(
        'Add a note describing the source and use a public HTTPS link without credentials.',
      );
    }
    const response = await action.write(
      path + '/clarifications/' + encodeURIComponent(questionId) + '/answer',
      {
        expectedProposalRevision: revision,
        answer,
        ...(note && { note }),
        ...(sourceUrl && { sourceUrl }),
      },
    );
    if (response) refresh();
  }
  return (
    <details className="research-disclosure">
      <summary>Reply to this question</summary>
      <form className="stack compact" onSubmit={submit}>
        <ChoiceField
          label="Your response"
          required
          value={answer}
          options={answers}
          onChange={setAnswer}
        />
        <Field
          label="Shared note (optional)"
          help="Both participants can read the reply and its source. An enabled negotiation agent can use the shared note."
        >
          <textarea name="note" maxLength={1200} rows={3} />
        </Field>
        <Field label="Supporting HTTPS link (optional)">
          <input name="sourceUrl" type="url" maxLength={2048} />
        </Field>
        {(error || action.error) && (
          <ErrorBox
            label="Refresh question"
            retry={
              action.conflict
                ? () => {
                    action.resetError();
                    refresh();
                  }
                : undefined
            }
          >
            {error || action.error}
          </ErrorBox>
        )}
        <button
          className="button secondary fit"
          type="submit"
          disabled={action.busy || action.conflict}
        >
          {action.busy ? 'Sharing reply…' : 'Share reply'}
        </button>
      </form>
    </details>
  );
}
