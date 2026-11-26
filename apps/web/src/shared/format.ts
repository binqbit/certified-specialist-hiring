const ccdNumber = new Intl.NumberFormat('en');
const utcDate = new Intl.DateTimeFormat('en', {
  day: 'numeric',
  month: 'short',
  year: 'numeric',
  timeZone: 'UTC',
});

export function ccd(micro: number) {
  const [whole, fraction] = units(micro).split('.');
  return (
    ccdNumber.format(BigInt(whole)) +
    (fraction ? '.' + fraction : '')
  );
}
export function units(micro: number) {
  return (
    (BigInt(micro) / 1_000_000n).toString() +
    (micro % 1_000_000
      ? '.' +
        String(micro % 1_000_000)
          .padStart(6, '0')
          .replace(/0+$/, '')
      : '')
  );
}
export function micros(input: string) {
  if (!/^(0|[1-9]\d*)(\.\d{1,6})?$/.test(input))
    throw Error('Enter a CCD amount with up to six decimal places.');
  const [integer, fraction = ''] = input.split('.');
  const value = BigInt(integer) * 1_000_000n + BigInt(fraction.padEnd(6, '0'));
  if (value <= 0n || value > BigInt(Number.MAX_SAFE_INTEGER))
    throw Error('Enter a positive CCD amount within the supported range.');
  return Number(value);
}
export const dateLabel = (s: string) =>
  utcDate.format(new Date(s + 'T00:00:00Z'));
export function timestamp(value: string) {
  return new Date(value).toLocaleString('en', {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
    timeZoneName: 'short',
  });
}

export const today = () => new Date().toISOString().slice(0, 10);
export function duration(minutes: number) {
  const h = Math.floor(minutes / 60),
    m = minutes % 60;
  return [h ? h + 'h' : '', m ? m + 'm' : ''].filter(Boolean).join(' ') || '0m';
}
