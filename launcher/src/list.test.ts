import { describe, expect, it } from "vitest";
import { arrange, mergeServers } from "./list";
import type { ServerInfo } from "./api";

const s = (name: string, ping: number, players = 1, over: Partial<ServerInfo> = {}): ServerInfo => ({
  name, addr: `${name}:7777`, players, max_players: 8, game_version: "1.10.7", mod_version: "1.4.1", disabled_packs: [], ping_ms: ping, online: false, password: false, ...over,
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

describe("mergeServers", () => {
  const at = (name: string, addr: string, online = false) => s(name, 10, 1, { addr, online });
  it("keeps two internet servers with the same default name and port", () => {
    const out = mergeServers([], [at("TS2MP server", "203.0.113.4:7777", true), at("TS2MP server", "198.51.100.7:7777", true)], []);
    expect(out.map((x) => x.addr)).toEqual(["203.0.113.4:7777", "198.51.100.7:7777"]);
  });
  it("shows the host's own server once, as LAN", () => {
    const out = mergeServers([at("Home", "192.168.1.10:7777")], [at("Home", "203.0.113.4:7777", true)], []);
    expect(out).toEqual([at("Home", "192.168.1.10:7777")]);
  });
  it("LAN, then internet, then favorites, one row per address", () => {
    const out = mergeServers([at("L", "10.0.0.2:7777")], [at("I", "203.0.113.4:7777", true)], [at("I", "203.0.113.4:7777"), at("F", "198.51.100.9:7777")]);
    expect(out.map((x) => [x.name, x.online])).toEqual([["L", false], ["I", true], ["F", false]]);
  });
});

describe("mergeServers with default names", () => {
  const def = (addr: string, players: number, online = false) => s("TS2MP server", 10, players, { addr, online });
  it("a LAN server hides at most one internet server", () => {
    const out = mergeServers([def("192.168.1.10:7777", 2)], [def("203.0.113.4:7777", 2, true), def("198.51.100.7:7777", 5, true)], []);
    expect(out.map((x) => x.addr)).toEqual(["192.168.1.10:7777", "198.51.100.7:7777"]);
  });
  it("hides the internet entry whose live data match the LAN server", () => {
    const out = mergeServers([def("192.168.1.10:7777", 5)], [def("203.0.113.4:7777", 2, true), def("198.51.100.7:7777", 5, true)], []);
    expect(out.map((x) => x.addr)).toEqual(["192.168.1.10:7777", "203.0.113.4:7777"]);
  });
  it("the host's own server saved as a favorite by its public address shows once", () => {
    expect(mergeServers([def("192.168.1.10:7777", 2)], [], [def("203.0.113.4:7777", 2)]).map((x) => x.addr)).toEqual(["192.168.1.10:7777"]);
    expect(mergeServers([def("192.168.1.10:7777", 2)], [def("203.0.113.4:7777", 2, true)], [def("203.0.113.4:7777", 2)]).map((x) => x.addr)).toEqual(["192.168.1.10:7777"]);
  });
});

describe("mergeServers with a private LAN server", () => {
  it("a LAN server whose players differ hides no public server", () => {
    const def = (addr: string, players: number, online = false) => s("TS2MP server", 10, players, { addr, online });
    const out = mergeServers([def("192.168.1.10:7777", 1)], [def("203.0.113.4:7777", 2, true), def("198.51.100.7:7777", 5, true)], []);
    expect(out.map((x) => x.addr)).toEqual(["192.168.1.10:7777", "203.0.113.4:7777", "198.51.100.7:7777"]);
  });
});
