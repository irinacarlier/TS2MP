import { describe, expect, it } from "vitest";
import { rememberPassword } from "./passwords";

describe("rememberPassword", () => {
  const saved = { "a:1": "old", "b:2": "other" };
  it("remembers a new or changed password", () => {
    expect(rememberPassword(saved, "a:1", "new pass # =é", true)).toEqual({ "a:1": "new pass # =é", "b:2": "other" });
    expect(rememberPassword({}, "c:3", "x", true)).toEqual({ "c:3": "x" });
  });
  it("forgets it when Remember is unticked", () => {
    expect(rememberPassword(saved, "a:1", "old", false)).toEqual({ "b:2": "other" });
  });
  it("changes nothing when there is nothing to change", () => {
    expect(rememberPassword(saved, "a:1", "old", true)).toBeNull();
    expect(rememberPassword(saved, "c:3", "x", false)).toBeNull();
  });
});
