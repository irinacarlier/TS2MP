/** Remembered passwords after a join: kept or replaced when "Remember" is ticked, forgotten otherwise.
 *  Returns null when nothing changes, so settings are not rewritten for nothing. */
export function rememberPassword(saved: Record<string, string>, addr: string, password: string, remember: boolean): Record<string, string> | null {
  const { [addr]: previous, ...others } = saved;
  if (remember) return previous === password ? null : { ...others, [addr]: password };
  return previous === undefined ? null : others;
}
