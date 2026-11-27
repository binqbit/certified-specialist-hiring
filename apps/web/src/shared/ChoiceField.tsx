import { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import type { KeyboardEvent } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';
import { anchorPopup, revealPopupItem } from './anchorPopup';
import { focusFirstInvalid } from './validation';
import './ChoiceField.css';

export interface ChoiceOption {
  value: string;
  label: string;
  icon: LucideIcon;
}

interface ChoiceProps {
  label: string;
  options: ChoiceOption[];
  value: string;
  onChange: (value: string) => void;
  name?: string;
  help?: string;
  required?: boolean;
  disabled?: boolean;
  compact?: boolean;
  className?: string;
}

export function ChoiceField({
  label,
  options,
  value,
  onChange,
  name,
  help,
  required = false,
  disabled = false,
  compact = false,
  className = '',
}: ChoiceProps) {
  const uid = useId();
  const listId = uid + '-options';
  const controlId = uid + '-control';
  const trigger = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const search = useRef({ text: '', time: 0 });
  const [cursor, setCursor] = useState<string | null>(null);
  const [attempted, setAttempted] = useState(false);
  const selected = options.find((item) => item.value === value)
    ?? options.find((item) => item.value === '');
  const SelectedIcon = selected?.icon;
  const open = cursor !== null && !disabled && options.length > 0;
  const activeIndex = Math.max(0, options.findIndex((item) => item.value === cursor));
  const invalid = required && attempted && !selected?.value;
  const description = [help && uid + '-help', invalid && uid + '-error'].filter(Boolean).join(' ');

  function close() {
    search.current.text = '';
    setCursor(null);
  }

  function show() {
    setCursor((selected ?? options[0])?.value ?? null);
  }

  function choose(option: ChoiceOption) {
    if (option.value !== value) onChange(option.value);
    close();
  }

  function onKeyDown(event: KeyboardEvent<HTMLButtonElement>) {
    if (!options.length || event.metaKey || event.ctrlKey) return;
    switch (event.key) {
      case 'Tab':
        if (open) choose(options[activeIndex]);
        return;
      case 'Escape':
        if (!open) return;
        event.stopPropagation();
        close();
        break;
      case 'Enter':
      case ' ':
        if (open) choose(options[activeIndex]);
        else show();
        break;
      case 'ArrowUp':
      case 'ArrowDown': {
        if (open && event.altKey && event.key === 'ArrowUp') {
          choose(options[activeIndex]);
        } else if (!open) {
          show();
        } else {
          const direction = event.key === 'ArrowDown' ? 1 : -1;
          const next = Math.max(0, Math.min(options.length - 1, activeIndex + direction));
          setCursor(options[next].value);
        }
        break;
      }
      case 'Home':
      case 'End':
        setCursor(options[event.key === 'Home' ? 0 : options.length - 1].value);
        break;
      default: {
        if (event.altKey || event.key.length !== 1 || event.nativeEvent.isComposing) return;
        const now = Date.now();
        const letter = event.key.toLocaleLowerCase();
        const previous = now - search.current.time < 700 ? search.current.text : '';
        const prefix = previous === letter ? letter : previous + letter;
        search.current = { text: prefix, time: now };
        const current = open ? activeIndex : options.findIndex((item) => item === selected);
        // Consecutive presses of the same initial cycle through matching options.
        const start = Math.max(0, current + (prefix.length === 1 ? 1 : 0));
        for (let n = 0; n < options.length; n++) {
          const item = options[(start + n) % options.length];
          if (item.label.toLocaleLowerCase().startsWith(prefix)) {
            setCursor(item.value);
            break;
          }
        }
      }
    }
    event.preventDefault();
  }

  useEffect(() => {
    if (disabled || !options.length) close();
  }, [disabled, options.length]);

  useLayoutEffect(() => {
    const anchor = trigger.current;
    const popup = list.current;
    if (!open || !anchor || !popup) return;

    return anchorPopup(anchor, popup, {
      width: (anchorWidth) => Math.max(anchorWidth, 236),
      maxHeight: 344,
    }, close);
  }, [open, options.length]);

  useLayoutEffect(() => {
    const popup = list.current;
    const item = popup?.children[activeIndex];
    if (!open || !popup || !item) return;
    revealPopupItem(popup, item);
  }, [open, activeIndex]);

  return (
    <div className={['choice-field', compact ? 'choice-compact' : 'field', className].filter(Boolean).join(' ')}>
      <label id={uid + '-label'} htmlFor={controlId} className={compact ? 'sr-only' : undefined}>
        {label}
      </label>
      <button
        id={controlId}
        ref={trigger}
        type="button"
        className="choice-trigger"
        role="combobox"
        aria-labelledby={uid + '-label'}
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? listId : undefined}
        aria-activedescendant={open ? listId + '-' + activeIndex : undefined}
        aria-required={required || undefined}
        aria-invalid={invalid || undefined}
        aria-describedby={description || undefined}
        disabled={disabled || !options.length}
        onKeyDown={onKeyDown}
        onClick={(event) => {
          event.currentTarget.focus({ preventScroll: true });
          if (open) close();
          else show();
        }}
      >
        {SelectedIcon && <SelectedIcon className="choice-leading" size={17} aria-hidden="true" />}
        <span className="choice-value">{selected?.label ?? label}</span>
        <ChevronDown className="choice-chevron" size={15} aria-hidden="true" />
      </button>
      {(name || required) && (
        <select
          hidden
          aria-hidden="true"
          tabIndex={-1}
          name={name}
          required={required}
          disabled={disabled}
          value={selected?.value ?? ''}
          onChange={(event) => onChange(event.target.value)}
          onInvalid={(event) => {
            event.preventDefault();
            setAttempted(true);
            if (trigger.current) focusFirstInvalid(event.currentTarget, trigger.current);
          }}
        >
          {!options.some((item) => item.value === '') && <option value="" />}
          {options.map((item) => (
            <option value={item.value} key={item.value}>{item.label}</option>
          ))}
        </select>
      )}
      {help && <small id={uid + '-help'}>{help}</small>}
      {invalid && <small className="choice-error" id={uid + '-error'}>Choose an option.</small>}
      {open && createPortal(
        <ul
          id={listId}
          ref={list}
          role="listbox"
          aria-label={label}
          className="choice-popup"
          onMouseDown={(event) => event.preventDefault()}
        >
          {options.map((item, index) => {
            const Icon = item.icon;
            const chosen = item.value === selected?.value;
            return (
              <li
                key={item.value}
                id={listId + '-' + index}
                role="option"
                aria-selected={chosen}
                className={index === activeIndex ? 'choice-option is-active' : 'choice-option'}
                onPointerMove={(event) => {
                  if (event.pointerType === 'mouse') setCursor(item.value);
                }}
                onClick={(event) => {
                  event.preventDefault();
                  choose(item);
                }}
              >
                <span className="choice-glyph">
                  <Icon size={17} aria-hidden="true" />
                </span>
                <span className="choice-option-label">{item.label}</span>
                {chosen && <Check size={16} className="choice-check" aria-hidden="true" />}
              </li>
            );
          })}
        </ul>,
        trigger.current?.closest('dialog') ?? document.body,
      )}
    </div>
  );
}
