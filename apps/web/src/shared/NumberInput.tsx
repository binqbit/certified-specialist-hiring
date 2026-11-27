import { useRef, useState } from 'react';
import type { ComponentProps } from 'react';
import { Minus, Plus } from 'lucide-react';

type Props = Pick<
  ComponentProps<'input'>,
  | 'id' | 'name' | 'value' | 'defaultValue' | 'min' | 'max' | 'step' | 'required'
  | 'disabled' | 'onChange' | 'aria-describedby' | 'aria-invalid'
>;

export function NumberInput({
  id, value, defaultValue, onChange, min, max, step, disabled, ...rest
}: Props) {
  const input = useRef<HTMLInputElement>(null);
  const [edited, setEdited] = useState(String(defaultValue ?? ''));
  const current = value ?? edited;
  const number = current === '' ? NaN : Number(current);

  function adjust(up: boolean) {
    const field = input.current;
    if (!field) return;
    if (up) field.stepUp();
    else field.stepDown();
    // Native stepping applies the field’s decimal precision and bounds.
    // Notify React and form listeners exactly as a keyboard edit would.
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }

  return (
    <div className="number-input">
      <input
        {...rest}
        ref={input}
        type="number"
        id={id}
        inputMode={Number(step ?? 1) % 1 === 0 ? 'numeric' : 'decimal'}
        value={value}
        defaultValue={defaultValue}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        onChange={(event) => {
          if (value === undefined) setEdited(event.currentTarget.value);
          onChange?.(event);
        }}
      />
      <div className="number-steps">
        <button
          type="button"
          tabIndex={-1}
          aria-label="Decrease"
          aria-describedby={id && id + '-label'}
          disabled={disabled || (min !== undefined && number <= Number(min))}
          onClick={() => adjust(false)}
        >
          <Minus size={15} aria-hidden="true" />
        </button>
        <button
          type="button"
          tabIndex={-1}
          aria-label="Increase"
          aria-describedby={id && id + '-label'}
          disabled={disabled || (max !== undefined && number >= Number(max))}
          onClick={() => adjust(true)}
        >
          <Plus size={15} aria-hidden="true" />
        </button>
      </div>
    </div>
  );
}
