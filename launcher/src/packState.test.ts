import { describe, expect, it } from "vitest";
import { packState } from "./packState";

describe("packState", () => {
  it("gives the four mockup states from installed + disabled", () => {
    expect(packState({ installed: true, number: 1 }, [])).toBe("have");
    expect(packState({ installed: false, number: 1 }, [])).toBe("missing");
    expect(packState({ installed: true, number: 1 }, [1])).toBe("off");
    expect(packState({ installed: false, number: 1 }, [1])).toBe("absent");
  });
});
