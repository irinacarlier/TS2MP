import { describe, expect, it } from "vitest";
import { arrange } from "./list";
import type { ServerInfo } from "./api";

const s = (name: string, ping: number, players = 1, over: Partial<ServerInfo> = {}): ServerInfo => ({
  name, addr: `${name}:7777`, players, max_players: 8, game_version: "1.10.7", mod_version: "1.4.1", disabled_packs: [], ping_ms: ping, ...over,
});
const me = { gameVersion: "1.10.7", modVersion: "1.4.1" };
const list = [s("a", 50, 1), s("b", 10, 5), s("c", 30, 3, { mod_version: "0.1.0" })];

describe("arrange", () => {
  it("favorites first, then lowest ping", () => {
    const r = arrange(list, { favorites: ["a:7777"], query: "", onlyCompatible: false, sort: { key: "ping", dir: "asc" }, me });
    expect(r.rows.map((x) => x.server.name)).toEqual(["a", "b", "c"]);
  });
  it("sort by players, most first", () => {
    const r = arrange(list, { favorites: [], query: "", onlyCompatible: false, sort: { key: "players", dir: "desc" }, me });
    expect(r.rows.map((x) => x.server.name)).toEqual(["b", "c", "a"]);
  });
  it("compatible filter and search, counts follow the search", () => {
    const r = arrange(list, { favorites: [], query: "", onlyCompatible: true, sort: { key: "ping", dir: "asc" }, me });
    expect(r.rows.map((x) => x.server.name)).toEqual(["b", "a"]);
    expect([r.total, r.compatible]).toEqual([3, 2]);
    const q = arrange(list, { favorites: [], query: "C:77", onlyCompatible: false, sort: { key: "ping", dir: "asc" }, me });
    expect(q.rows.map((x) => x.server.name)).toEqual(["c"]);
  });
});
