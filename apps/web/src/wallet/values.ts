export function bytes(hex: string) {
  if (!/^[0-9a-f]{64}$/.test(hex)) throw Error('Invalid 32-byte commitment.');
  return Array.from(hex.match(/../g)!, (value) => parseInt(value, 16));
}
export const hex = (raw: ArrayLike<number>) =>
  Array.from(raw, (v) => Number(v).toString(16).padStart(2, '0')).join('');
export function money(input: string) {
  const m = /^(0|[1-9]\d*)(?:\.(\d{1,6}))?$/.exec(input.trim());
  if (!m) throw Error('Enter a CCD amount with up to six decimal places.');
  const n = BigInt(m[1]) * 1000000n + BigInt((m[2] || '').padEnd(6, '0'));
  if (n > 18446744073709551615n)
    throw Error('The amount exceeds the maximum supported by the contract.');
  return n.toString();
}

export function decimalCcd(micro: string) {
  const n = BigInt(micro);
  const fraction = (n % 1000000n)
    .toString()
    .padStart(6, '0')
    .replace(/0+$/, '');
  return (n / 1000000n).toString() + (fraction ? '.' + fraction : '');
}
