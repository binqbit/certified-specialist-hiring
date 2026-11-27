import type { ComponentPropsWithRef } from 'react';
import { Paperclip } from 'lucide-react';
import './file-input.css';

export function FileInput(props: Omit<ComponentPropsWithRef<'input'>, 'type'>) {
  return (
    <label className="file-picker">
      <span className="file-picker-action" aria-hidden="true">
        <Paperclip size={16} /> Choose file
      </span>
      <input {...props} type="file" />
    </label>
  );
}
