import type { Release } from "../api";
import { t } from "../i18n";
import { DownloadIcon, NotesIcon } from "../icons";
import updateImage from "../assets/update.png";

export function UpdateBanner(props: {
  release: Release;
  /** Without the mod the banner becomes the first-install call to action. */
  modInstalled: boolean;
  installing: boolean;
  onNotes: () => void;
  onInstall: () => void;
}) {
  const { release, installing } = props;
  const firstInstall = !props.modInstalled && release.mod_version !== null;
  const headline = t(firstInstall ? "update.firstVersion" : "update.available", { version: release.version });
  const title = firstInstall ? t("update.firstTitle") : release.title;
  const summary = firstInstall
    ? t("update.firstBody")
    : (release.notes.split(/\r?\n/).find((l) => l.trim() !== "")?.replace(/^[#*\-\s]+/, "") ?? "");
  return (
    <section className="update">
      <div role="img" aria-label={t("update.image")} className="update-art" style={{ backgroundImage: `url("${release.banner ?? updateImage}")` }} />
      <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: 4 }}>
        <span style={{ fontSize: 14, fontWeight: 600, color: "#6B5A1E" }}>
          {headline}
          {release.prerelease ? ` · ${t("update.prerelease")}` : ""}
        </span>
        <h2 className="d" style={{ margin: 0, fontSize: 24, fontWeight: 800, letterSpacing: "-.3px", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
          {title}
        </h2>
        {summary && (
          <p style={{ margin: 0, fontSize: 15, lineHeight: 1.45, color: "#3B4F6E", maxWidth: "62ch", overflow: "hidden", display: "-webkit-box", WebkitLineClamp: 2, WebkitBoxOrient: "vertical" }}>
            {summary}
          </p>
        )}
      </div>
      <div style={{ display: "flex", flexDirection: "column", alignItems: "stretch", gap: 8 }}>
        <button className="btn line" type="button" onClick={props.onNotes}>
          <NotesIcon />
          {t("update.readNotes")}
        </button>
        <button className="btn sun" type="button" onClick={props.onInstall} disabled={installing}>
          <DownloadIcon />
          {installing ? t("update.installing") : t(firstInstall ? "update.firstInstall" : "update.install")}
        </button>
      </div>
    </section>
  );
}

