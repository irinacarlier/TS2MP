import { useEffect, useState, useRef } from "react";
import type { AppState, GameError, Release, Settings as SettingsData } from "../api";
import { LANGUAGES, t } from "../i18n";
import { CheckIcon, FlagIcon, FolderIcon, RefreshIcon } from "../icons";
import { PackIcon } from "../components/PackIcon";
import { UpdateBanner } from "../components/UpdateBanner";

export const NICKNAME_MIN = 3;
export const NICKNAME_MAX = 20;
export const nicknameValid = (n: string) => {
  const len = [...n.trim()].length;
  return len >= NICKNAME_MIN && len <= NICKNAME_MAX;
};

export function Settings(props: {
  state: AppState;
  pickError: GameError | null;
  release: Release | null;
  installing: boolean;
  checking: boolean;
  checkResult: "upToDate" | null;
  onChange: (patch: Partial<SettingsData>) => void;
  onBrowse: () => void;
  onNotes: () => void;
  onInstall: () => void;
  onCheck: () => void;
}) {
  const { settings, game } = props.state;
  const packs = props.state.packs.filter((p) => p.installed);
  const [nickname, setNickname] = useState(settings.nickname);
  useEffect(() => setNickname(settings.nickname), [settings.nickname]);
  const valid = nicknameValid(nickname);
  const gameError = props.pickError ?? props.state.game_error;

  const [saved, setSaved] = useState(false);
  const savedTimer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(savedTimer.current), []);
  const commitNickname = (value: string) => {
    if (nicknameValid(value) && value.trim() !== settings.nickname) {
      props.onChange({ nickname: value.trim() });
      setSaved(true);
      window.clearTimeout(savedTimer.current);
      savedTimer.current = window.setTimeout(() => setSaved(false), 1500);
    }
  };

  return (
    <div style={{ flex: 1, minHeight: 0, overflow: "auto", display: "flex", flexDirection: "column", gap: 12 }}>
      <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
        <div style={{ display: "flex", alignItems: "baseline", gap: 12 }}>
          <label htmlFor="nickname" className="label">{t("settings.nickname")}</label>
          <span id="nickname-help" className={valid || !nickname ? "help" : "err"}>
            {valid || !nickname ? t("settings.nicknameHelp") : t("settings.nicknameInvalid")}
          </span>
        </div>
        <span style={{ position: "relative", display: "block", width: 360 }}>
          <input
            id="nickname"
            className="field"
            value={nickname}
            maxLength={NICKNAME_MAX}
            aria-describedby="nickname-help"
            aria-invalid={!valid}
            onChange={(e) => {
              setNickname(e.target.value);
              commitNickname(e.target.value);
            }}
            style={{ width: "100%", paddingRight: 40 }}
          />
          {saved && (
            <span className="saved" role="status" aria-label={t("settings.saved")}>
              <CheckIcon />
            </span>
          )}
        </span>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 6, paddingBottom: 12, borderBottom: "1px solid #E3ECF6" }}>
        <span className="label">{t("settings.language")}</span>
        <div role="group" aria-label={t("settings.language")} style={{ display: "flex", flexWrap: "wrap", gap: 8 }}>
          {LANGUAGES.map((l) => {
            const on = settings.language === l.code;
            return (
              <button
                key={l.code}
                type="button"
                aria-pressed={on}
                onClick={() => props.onChange({ language: l.code })}
                style={{ display: "inline-flex", alignItems: "center", gap: 10, minHeight: 44, padding: "0 14px", borderRadius: 8, border: 0, background: "#fff", boxShadow: on ? "inset 0 0 0 2px #2F8A2F" : "inset 0 0 0 1.5px #B9CCE3", font: "inherit", fontSize: 15, fontWeight: on ? 700 : 600, color: "#10264A", cursor: "pointer" }}
              >
                <FlagIcon language={l.code} />
                {l.label}
              </button>
            );
          })}
        </div>
      </div>

      <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <label htmlFor="game-dir" className="label">{t("settings.gameDir")}</label>
          {game && (
            <span className="tag">
              {t("settings.version", { version: game.game_version ?? t("settings.versionUnknown") })}
            </span>
          )}
        </div>
        <div style={{ display: "flex", gap: 10 }}>
          <input id="game-dir" className="field" readOnly value={game?.dir ?? settings.game_dir ?? ""} aria-invalid={!!gameError} style={{ flex: 1, minWidth: 0 }} />
          <button className="btn line" type="button" style={{ minHeight: 44 }} onClick={props.onBrowse}>
            <FolderIcon />
            {t("settings.browse")}
          </button>
        </div>
        {gameError && (
          <span className="err" role="alert">
            {props.pickError ? t(`settings.${gameError}`) : t("settings.gameMissing")}
          </span>
        )}
      </div>

      {packs.length > 0 && (
        <div style={{ display: "flex", flexDirection: "column", gap: 8, paddingBottom: 10, borderBottom: "1px solid #E3ECF6" }}>
          <div style={{ display: "flex", alignItems: "baseline", gap: 12 }}>
            <span className="label">{t("settings.packs")}</span>
            <span className="help">{t("settings.packsHelp", { count: packs.length })}</span>
          </div>
          <div style={{ display: "grid", gridTemplateColumns: "repeat(auto-fill, minmax(94px, 1fr))", rowGap: 12 }}>
            {packs.map((p) => (
              <span key={p.number} style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 4, textAlign: "center" }}>
                <PackIcon pack={p} size={44} alt={t("settings.packInstalled", { name: p.name })} />
                <span aria-hidden="true" style={{ fontSize: 12, fontWeight: 600, lineHeight: 1.2, color: "#2D4B78" }}>{p.name}</span>
              </span>
            ))}
          </div>
        </div>
      )}

      <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
          <span className="label">{t("settings.updates")}</span>
          <span className="tag">
            {props.state.mod_version ? t("settings.modVersion", { version: props.state.mod_version }) : t("settings.modMissing")}
          </span>
        </div>
        {props.release ? (
          <UpdateBanner release={props.release} modInstalled={!!props.state.mod_version} installing={props.installing} onNotes={props.onNotes} onInstall={props.onInstall} />
        ) : (
          <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
            <button className="btn line" type="button" onClick={props.onCheck} disabled={props.checking}>
              <RefreshIcon />
              {props.checking ? t("update.checking") : t("update.check")}
            </button>
            {!props.checking && props.checkResult === "upToDate" && <span className="help">{t("update.none")}</span>}
          </div>
        )}
      </div>
    </div>
  );
}
