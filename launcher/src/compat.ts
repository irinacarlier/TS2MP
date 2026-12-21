import type { ServerInfo } from "./api";

export type CompatKind = "ok" | "noGame" | "game" | "mod" | "pack";

export type Me = {
  gameVersion: string | null;
  modVersion: string | null;
  packs?: { number: number; installed: boolean }[];
};

export const REQUIRED_PACK = 17;
const MAX_PACK = 31;

export function compat(
  server: ServerInfo,
  me: Me,
): { kind: CompatKind; disabled: number[]; missing: number[] } {
  const disabled = [...new Set(server.disabled_packs)]
    .filter((n) => Number.isInteger(n) && n >= 1 && n <= MAX_PACK && n !== REQUIRED_PACK)
    .sort((a, b) => a - b);
  const missing = (me.packs ?? []).filter((p) => !p.installed && !disabled.includes(p.number)).map((p) => p.number);
  const kind: CompatKind = !me.gameVersion
    ? "noGame"
    : server.game_version !== me.gameVersion
      ? "game"
      : server.mod_version !== me.modVersion
        ? "mod"
        : missing.length > 0
          ? "pack"
          : "ok";
  return { kind, disabled, missing };
}

/** "Don't ask again" only holds for the exact set of packs the server turned off when the player agreed. */
export function confirmKey(addr: string, disabled: number[]): string {
  return `${addr}|${[...disabled].sort((a, b) => a - b).join(",")}`;
}
