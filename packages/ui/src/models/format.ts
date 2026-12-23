/** A size as `yai models list` shows it, in the user's number format. */
export function bytes(value: number, lang: string): string {
  const [unit, size] = value >= 1 << 30 ? ["GiB", 2 ** 30] : ["MiB", 2 ** 20];
  return `${new Intl.NumberFormat(lang, { maximumFractionDigits: 1 }).format(value / size)} ${unit}`;
}
