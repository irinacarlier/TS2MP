import { useSyncExternalStore } from "react";
import fr from "./fr.json";
import en from "./en.json";
import es from "./es.json";
import de from "./de.json";

export type Language = "fr" | "en" | "es" | "de";
export const LANGUAGES: { code: Language; label: string }[] = [
  { code: "en", label: "English" },
  { code: "fr", label: "Français" },
  { code: "es", label: "Español" },
  { code: "de", label: "Deutsch" },
];

const tables: Record<Language, Record<string, string>> = { fr, en, es, de };
let current: Language = "en";
const listeners = new Set<() => void>();

export function setLanguage(lang: string) {
  const next: Language = lang in tables ? (lang as Language) : "en";
  if (next === current) return;
  current = next;
  if (typeof document !== "undefined") document.documentElement.lang = next;
  listeners.forEach((l) => l());
}

export function getLanguage(): Language {
  return current;
}

export function t(key: string, vars?: Record<string, string | number>): string {
  const raw = tables[current][key] ?? tables.en[key] ?? key;
  return vars ? raw.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : raw;
}

export function useLanguage(): Language {
  return useSyncExternalStore(
    (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    getLanguage,
  );
}
