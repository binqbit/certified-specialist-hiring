export function focusFirstInvalid(
  field: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement,
  visible: HTMLElement = field,
) {
  const first = field.form?.querySelector('input:invalid, textarea:invalid, select:invalid');
  if (first && first !== field) return;
  let disclosure = visible.closest('details');
  while (disclosure) {
    disclosure.open = true;
    disclosure = disclosure.parentElement?.closest('details') ?? null;
  }
  visible.focus();
}

export function fieldError(field: HTMLInputElement | HTMLTextAreaElement) {
  if (field.validity.patternMismatch && field.ariaDescription) return field.ariaDescription;
  return field.validationMessage;
}
