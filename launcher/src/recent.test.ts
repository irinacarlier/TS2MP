import { describe, expect, it } from "vitest";
import { rememberHost } from "./recent";

describe("rememberHost", () => {
  it("puts the address first and drops its older copy", () => {
    expect(rememberHost(["a:1", "b:2"], "b:2")).toEqual(["b:2", "a:1"]);
  });
  it("keeps at most 5 addresses", () => {
    expect(rememberHost(["1", "2", "3", "4", "5"], "6")).toEqual(["6", "1", "2", "3", "4"]);
  });
  it("ignores case and spaces when comparing", () => {
    expect(rememberHost(["Host:1"], " host:1 ")).toEqual(["host:1"]);
  });
});
