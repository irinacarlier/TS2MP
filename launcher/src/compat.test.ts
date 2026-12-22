import { describe, expect, it } from "vitest";
import { compat, confirmKey } from "./compat";
import type { ServerInfo } from "./api";

const server = (over: Partial<ServerInfo> = {}): ServerInfo => ({
  name: "S",
  addr: "1.2.3.4:7777",
  players: 1,
  max_players: 8,
  game_version: "1.10.7",
  mod_version: "1.4.1",
  disabled_packs: [],
  ping_ms: 10,
  online: false,
  password: false,
  ...over,
});
const me = { gameVersion: "1.10.7" as string | null, modVersion: "1.4.1" as string | null };

describe("compat", () => {
  it("ok when everything matches", () => {
    expect(compat(server(), me)).toEqual({ kind: "ok", disabled: [], missing: [] });
  });
  it("game before mod when both differ", () => {
    expect(compat(server({ game_version: "1.0.0", mod_version: "9.9.9" }), me).kind).toBe("game");
  });
  it("mod when the mod differs", () => {
    expect(compat(server({ mod_version: "1.2.7" }), me).kind).toBe("mod");
  });
  it("mod when the mod is missing", () => {
    expect(compat(server(), { ...me, modVersion: null }).kind).toBe("mod");
  });
  it("noGame when the game is missing or its version unknown", () => {
    expect(compat(server(), { ...me, gameVersion: null }).kind).toBe("noGame");
    expect(compat(server(), { gameVersion: null, modVersion: null }).kind).toBe("noGame");
  });
  it("confirmKey depends on the server and the disabled packs", () => {
    expect(confirmKey("a:1", [4, 1])).toBe("a:1|1,4");
    expect(confirmKey("a:1", [1, 4])).not.toBe(confirmKey("a:1", [1]));
  });
  it("pack when the player lacks a pack the server accepts, unless it refuses it", () => {
    const packs = [{ number: 1, installed: true }, { number: 4, installed: false }, { number: 9, installed: false }];
    expect(compat(server({ disabled_packs: [9] }), { ...me, packs })).toMatchObject({ kind: "pack", missing: [4] });
    expect(compat(server({ disabled_packs: [4, 9] }), { ...me, packs })).toMatchObject({ kind: "ok", missing: [] });
    expect(compat(server({ mod_version: "0.1.0" }), { ...me, packs }).kind).toBe("mod");
  });
  it("disabled drops 17 and numbers outside 1–31", () => {
    expect(compat(server({ disabled_packs: [0, 1, 17, 31, 32, 4, 4] }), me).disabled).toEqual([1, 4, 31]);
  });
});
