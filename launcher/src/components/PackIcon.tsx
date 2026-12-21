import type { CSSProperties } from "react";
import type { PackDto } from "../api";

const images = import.meta.glob("../assets/packs/*.png", { eager: true, import: "default" }) as Record<string, string>;

function imageFor(folder: string): string | undefined {
  return images[`../assets/packs/${folder.toLowerCase()}.png`];
}

function initials(name: string): string {
  return name
    .replace(/\b(Kit|Stuff|La|Le|Les|Au|Ou|Et|De|Des)\b/gi, "")
    .split(/[\s&-]+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0].toUpperCase())
    .join("");
}

export function PackIcon({ pack, size, alt, style }: { pack: PackDto; size: number; alt: string; style?: CSSProperties }) {
  const src = imageFor(pack.folder);
  const base: CSSProperties = { width: size, height: size, flex: "none", ...style };
  if (src) return <img src={src} alt={alt} title={pack.name} style={base} />;
  return (
    <span role="img" aria-label={alt} title={pack.name} className="pack-fallback" style={{ ...base, borderRadius: "50%", fontSize: Math.round(size * 0.38) }}>
      {initials(pack.name)}
    </span>
  );
}
