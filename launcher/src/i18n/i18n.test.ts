import { describe, expect, it } from "vitest";
import fr from "./fr.json";
import en from "./en.json";
import es from "./es.json";
import de from "./de.json";
import { getLanguage, LANGUAGES, setLanguage, t } from "./index";

describe("i18n", () => {
  it.each([["en", en], ["es", es], ["de", de]] as const)("%s has exactly the same keys as fr, with no empty value", (_, table) => {
    expect(Object.keys(table).sort()).toEqual(Object.keys(fr).sort());
    for (const [k, v] of [...Object.entries(fr), ...Object.entries(table)]) {
      expect(v, k).not.toBe("");
    }
  });
  it("starts in English, listed first, and falls back to English", () => {
    expect(getLanguage()).toBe("en");
    expect(LANGUAGES[0].code).toBe("en");
    setLanguage("xx");
    expect(getLanguage()).toBe("en");
  });
  it("fills variables and switches language", () => {
    setLanguage("fr");
    expect(t("join.title", { name: "Lilas" })).toBe("Rejoindre Lilas ?");
    setLanguage("en");
    expect(t("join.title", { name: "Lilas" })).toBe("Join Lilas?");
    setLanguage("es");
    expect(t("join.title", { name: "Lilas" })).toBe("¿Unirse a Lilas?");
    setLanguage("de");
    expect(t("join.title", { name: "Lilas" })).toBe("Lilas beitreten?");
  });
  it("returns the key when it is missing", () => {
    expect(t("nope.missing")).toBe("nope.missing");
  });
});
