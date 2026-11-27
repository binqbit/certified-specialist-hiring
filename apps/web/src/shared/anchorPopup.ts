interface PopupLayout {
  width: (anchorWidth: number) => number;
  alignRight?: boolean;
  maxHeight?: number;
  content?: HTMLElement;
}

/** Keep a fixed-position popup beside its field, including while the page or visual viewport scrolls. */
export function anchorPopup(
  anchor: HTMLElement,
  popup: HTMLElement,
  layout: PopupLayout,
  close: () => void,
) {
  const viewport = window.visualViewport;
  function position() {
    const rect = anchor.getBoundingClientRect();
    const left = viewport?.offsetLeft ?? 0;
    const top = viewport?.offsetTop ?? 0;
    const right = left + (viewport?.width ?? document.documentElement.clientWidth);
    const bottom = top + (viewport?.height ?? window.innerHeight);
    if (rect.bottom <= top || rect.top >= bottom || rect.right <= left || rect.left >= right) {
      close();
      return;
    }
    const margin = 8;
    const gap = 6;
    const width = Math.max(0, Math.min(layout.width(rect.width), right - left - 2 * margin));
    popup.style.width = width + 'px';
    const preferredLeft = layout.alignRight ? rect.right - width : rect.left;
    popup.style.left = Math.max(left + margin, Math.min(preferredLeft, right - margin - width)) + 'px';
    const below = bottom - rect.bottom - gap - margin;
    const above = rect.top - top - gap - margin;
    const maxHeight = layout.maxHeight ?? Infinity;
    const upward = below < Math.min(maxHeight, popup.scrollHeight + 2) && above > below;
    popup.style.maxHeight = Math.max(0, Math.min(maxHeight, upward ? above : below)) + 'px';
    popup.style.top = (upward ? rect.top - gap - popup.offsetHeight : rect.bottom + gap) + 'px';
  }
  function scroll(event: Event) {
    if (!(event.target instanceof Node) || !popup.contains(event.target)) position();
  }
  function dismiss(event: Event) {
    const target = event.target;
    if (target instanceof Node && !anchor.contains(target) && !popup.contains(target)) close();
  }

  position();
  const observer = new ResizeObserver(position);
  observer.observe(anchor);
  if (layout.content) observer.observe(layout.content);
  window.addEventListener('scroll', scroll, true);
  window.addEventListener('resize', position);
  viewport?.addEventListener('resize', position);
  viewport?.addEventListener('scroll', position);
  document.addEventListener('pointerdown', dismiss, true);
  document.addEventListener('focusin', dismiss);
  return () => {
    observer.disconnect();
    window.removeEventListener('scroll', scroll, true);
    window.removeEventListener('resize', position);
    viewport?.removeEventListener('resize', position);
    viewport?.removeEventListener('scroll', position);
    document.removeEventListener('pointerdown', dismiss, true);
    document.removeEventListener('focusin', dismiss);
  };
}

/** Scroll only the popup, so keyboard navigation never moves the surrounding form. */
export function revealPopupItem(popup: HTMLElement, item: Element) {
  const row = item.getBoundingClientRect();
  const top = popup.getBoundingClientRect().top + popup.clientTop;
  const bottom = top + popup.clientHeight;
  if (row.top < top) popup.scrollTop += row.top - top - 4;
  else if (row.bottom > bottom) popup.scrollTop += row.bottom - bottom + 4;
}
