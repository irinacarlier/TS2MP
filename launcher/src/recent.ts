const MAX_RECENT = 5;

/** Newest first, no duplicates (case and spaces ignored), at most 5. */
export function rememberHost(list: string[], host: string): string[] {
  const clean = host.trim();
  const key = clean.toLowerCase();
  return [clean, ...list.filter((h) => h.trim().toLowerCase() !== key)].slice(0, MAX_RECENT);
}
