import { useState } from "react";
import type { PackDto } from "../api";
import { t } from "../i18n";
import { JoinIcon } from "../icons";
import { PackIcon } from "./PackIcon";

export function JoinDialog(props: {
  serverName: string;
  packs: PackDto[];
  onCancel: () => void;
  onConfirm: (dontAskAgain: boolean) => void;
}) {
  const [dontAsk, setDontAsk] = useState(false);
  const count = props.packs.length;
  return (
    <div className="overlay" onClick={props.onCancel}>
      <div role="dialog" aria-modal="true" aria-labelledby="confirm-title" className="dialog" onClick={(e) => e.stopPropagation()}>
        <h2 id="confirm-title" className="d" style={{ margin: "0 0 8px", fontSize: 26, fontWeight: 800, letterSpacing: "-.4px" }}>
          {t("join.title", { name: props.serverName })}
        </h2>
        <p style={{ margin: "0 0 18px", fontSize: 15, lineHeight: 1.5, color: "#3B4F6E" }}>
          {count === 1 ? t("join.body.one") : t("join.body.many", { count })}
        </p>
        <ul style={{ margin: "0 0 18px", padding: "14px 16px", listStyle: "none", display: "flex", flexDirection: "column", gap: 10, borderRadius: 10, background: "#F1F6FC" }}>
          {props.packs.map((p) => (
            <li key={p.number} style={{ display: "flex", alignItems: "center", gap: 12, fontSize: 15, fontWeight: 600 }}>
              <PackIcon pack={p} size={32} alt="" />
              {p.name}
            </li>
          ))}
        </ul>
        <label style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 22, fontSize: 15, fontWeight: 600 }}>
          <input type="checkbox" checked={dontAsk} onChange={(e) => setDontAsk(e.target.checked)} style={{ width: 18, height: 18, accentColor: "#2F8A2F" }} />
          {t("join.dontAsk")}
        </label>
        <div style={{ display: "flex", justifyContent: "flex-end", gap: 10 }}>
          <button className="btn line" type="button" onClick={props.onCancel}>
            {t("join.cancel")}
          </button>
          <button className="btn" type="button" onClick={() => props.onConfirm(dontAsk)} autoFocus>
            <JoinIcon />
            {t("join.confirm")}
          </button>
        </div>
      </div>
    </div>
  );
}
