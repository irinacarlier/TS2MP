import { useState, type FormEvent } from "react";
import { t } from "../i18n";
import { JoinIcon } from "../icons";

/** Protocol v2 limit on the password sent in `hello`. */
export const PASSWORD_MAX = 64;

export function PasswordDialog(props: {
  serverName: string;
  /** Remembered password for this server, if any. */
  remembered: string | null;
  onCancel: () => void;
  onConfirm: (password: string, remember: boolean) => void;
}) {
  const [password, setPassword] = useState(props.remembered ?? "");
  const [remember, setRemember] = useState(props.remembered !== null);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (password) props.onConfirm(password, remember);
  };
  return (
    <div className="overlay" onClick={props.onCancel}>
      <form role="dialog" aria-modal="true" aria-labelledby="password-title" className="dialog" onClick={(e) => e.stopPropagation()} onSubmit={submit}>
        <h2 id="password-title" className="d" style={{ margin: "0 0 8px", fontSize: 26, fontWeight: 800, letterSpacing: "-.4px" }}>
          {t("password.title", { name: props.serverName })}
        </h2>
        <p style={{ margin: "0 0 18px", fontSize: 15, lineHeight: 1.5, color: "#3B4F6E" }}>{t("password.body")}</p>
        <label htmlFor="server-password" className="label" style={{ display: "block", marginBottom: 6 }}>
          {t("password.label")}
        </label>
        <input
          id="server-password"
          className="field"
          type="password"
          autoComplete="off"
          maxLength={PASSWORD_MAX}
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoFocus
          style={{ width: "100%", boxSizing: "border-box", fontSize: 16 }}
        />
        <label style={{ display: "flex", alignItems: "center", gap: 8, margin: "14px 0 22px", fontSize: 15, fontWeight: 600 }}>
          <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} style={{ width: 18, height: 18, accentColor: "#2F8A2F" }} />
          {t("password.remember")}
        </label>
        <div style={{ display: "flex", justifyContent: "flex-end", gap: 10 }}>
          <button className="btn line" type="button" onClick={props.onCancel}>
            {t("join.cancel")}
          </button>
          <button className="btn" type="submit" disabled={!password}>
            <JoinIcon />
            {t("servers.join")}
          </button>
        </div>
      </form>
    </div>
  );
}
