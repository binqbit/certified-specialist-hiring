import '../shared/file-input.css';
import { useRef, useState } from 'react';
import { Field } from '../shared/ui';
import { hex } from '../wallet/values';
import './registry.css';

export function DocumentHash({
  name,
  label,
  fileLabel,
  help,
  initial = '',
}: {
  name: string;
  label: string;
  fileLabel: string;
  help: string;
  initial?: string;
}) {
  const [value, setValue] = useState(initial);
  const [status, setStatus] = useState('');
  const revision = useRef(0);
  const fileInput = useRef<HTMLInputElement>(null);

  async function calculate(file: File) {
    const request = ++revision.current;
    setValue('');
    if (file.size > 16 * 1024 * 1024) {
      if (fileInput.current) fileInput.current.value = '';
      setStatus('For a document over 16 MiB, paste its SHA-256 above.');
      return;
    }
    setStatus('Calculating SHA-256…');
    try {
      const digest = await crypto.subtle.digest(
        'SHA-256',
        await file.arrayBuffer(),
      );
      if (request !== revision.current) return;
      setValue(hex(new Uint8Array(digest)));
      setStatus('Calculated from ' + file.name + '.');
    } catch {
      if (request === revision.current) {
        if (fileInput.current) fileInput.current.value = '';
        setStatus(
          'Could not read that file. Choose it again or paste the SHA-256 above.',
        );
      }
    }
  }

  return (
    <div className="registry-document">
      <Field label={label} help={help}>
        <input
          required
          name={name}
          pattern="[a-fA-F0-9]{64}"
          value={value}
          onChange={(event) => {
            revision.current++;
            if (fileInput.current) fileInput.current.value = '';
            setStatus('');
            setValue(event.target.value);
          }}
        />
      </Field>
      <details>
        <summary>Calculate from the {fileLabel.toLowerCase()}</summary>
        <Field
          label={fileLabel}
          help="The file stays in this browser. Only its SHA-256 goes into the registry."
        >
          <input
            className="document-file"
            type="file"
            ref={fileInput}
            onChange={(event) => {
              const file = event.currentTarget.files?.[0];
              if (file) void calculate(file);
            }}
          />
        </Field>
      </details>
      <p className="registry-hash-status" role="status">
        {status}
      </p>
    </div>
  );
}
