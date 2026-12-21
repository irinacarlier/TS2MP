import type { ServerInfo } from "./api";
import type { Me } from "./compat";
import { compat, type CompatKind } from "./compat";

export type SortKey = "ping" | "players";
export type Sort = { key: SortKey; dir: "asc" | "desc" };
export type Row = { server: ServerInfo; kind: CompatKind; disabled: number[]; missing: number[]; favorite: boolean };

export function arrange(
  servers: ServerInfo[],
  opts: {
    favorites: string[];
    query: string;
    onlyCompatible: boolean;
    sort: Sort;
    me: Me;
  },
): { rows: Row[]; total: number; compatible: number } {
  const q = opts.query.trim().toLowerCase();
  const matching: Row[] = servers
    .filter((s) => !q || s.name.toLowerCase().includes(q) || s.addr.toLowerCase().includes(q))
    .map((s) => ({ server: s, ...compat(s, opts.me), favorite: opts.favorites.includes(s.addr) }));
  const sign = opts.sort.dir === "asc" ? 1 : -1;
  const value = (r: Row) => (opts.sort.key === "ping" ? r.server.ping_ms : r.server.players);
  const rows = matching
    .filter((r) => !opts.onlyCompatible || r.kind === "ok")
    .sort((a, b) => Number(b.favorite) - Number(a.favorite) || sign * (value(a) - value(b)) || a.server.name.localeCompare(b.server.name));
  return { rows, total: matching.length, compatible: matching.filter((r) => r.kind === "ok").length };
}
