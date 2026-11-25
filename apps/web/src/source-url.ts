export function safeSource(url?: string | null) {
  if (!url) return;
  try {
    const source = new URL(url);
    if (source.protocol === 'https:' && !source.username && !source.password)
      return source.href;
  } catch {}
}
