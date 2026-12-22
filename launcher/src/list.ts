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

const port = (addr: string) => addr.slice(addr.lastIndexOf(":") + 1);
const sameServer = (a: ServerInfo, b: ServerInfo) =>
  a.name === b.name && port(a.addr) === port(b.addr) && a.game_version === b.game_version && a.mod_version === b.mod_version;

const sameLiveData = (a: ServerInfo, b: ServerInfo) =>
  a.players === b.players && a.max_players === b.max_players && a.disabled_packs.join() === b.disabled_packs.join();

/** One row per address: LAN first, then internet, then favorites. The host's own server, seen on the LAN and again
 *  by its public address, shows once, as LAN. Each LAN server hides at most one public address, preferring the
 *  entry whose live data also match, so other servers that kept the default name still show. */
export function mergeServers(lan: ServerInfo[], online: ServerInfo[], favorites: ServerInfo[]): ServerInfo[] {
  const remote = [...online, ...favorites].filter((r) => !lan.some((l) => l.addr === r.addr));
  const hidden = new Set<string>();
  for (const l of lan) {
    const candidates = remote.filter((r) => !hidden.has(r.addr) && sameServer(l, r));
    const twin = candidates.find((r) => sameLiveData(l, r)) ?? candidates[0];
    if (twin) hidden.add(twin.addr);
  }
  const byAddr = new Map<string, ServerInfo>();
  for (const s of [...lan, ...online, ...favorites]) if (!hidden.has(s.addr) && !byAddr.has(s.addr)) byAddr.set(s.addr, s);
  return [...byAddr.values()];
}
