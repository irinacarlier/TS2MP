export type PackState = "have" | "missing" | "off" | "absent";

export function packState(pack: { installed: boolean; number: number }, disabled: number[]): PackState {
  const off = disabled.includes(pack.number);
  if (pack.installed) return off ? "off" : "have";
  return off ? "absent" : "missing";
}
