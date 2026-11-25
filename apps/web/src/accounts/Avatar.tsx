import { useState } from 'react';

export function initials(name: string) {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((x) => x[0])
    .join('')
    .toUpperCase();
}
function AvatarImage({ src, name }: { src: string; name: string }) {
  const [failed, setFailed] = useState(false);
  return failed
    ? initials(name)
    : <img src={src} alt="" onError={() => setFailed(true)} />;
}
export function Avatar({
  name,
  src,
  small = false,
}: {
  name: string;
  src?: string | null;
  small?: boolean;
}) {
  const color = [...name].reduce((n, c) => n + c.charCodeAt(0), 0) % 5;
  return (
    <span
      aria-hidden="true"
      className={'avatar tone-' + color + (small ? ' small' : '')}
    >
      {src ? <AvatarImage key={src} src={src} name={name} /> : initials(name)}
    </span>
  );
}
