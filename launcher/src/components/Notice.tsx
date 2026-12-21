import { t } from "../i18n";
import { AlertIcon, CheckIcon, CloseIcon } from "../icons";

export type NoticeData = { kind: "good" | "bad"; text: string };

export function Notice({ notice, onClose }: { notice: NoticeData; onClose: () => void }) {
  return (
    <div className={`notice ${notice.kind}`} role={notice.kind === "bad" ? "alert" : "status"}>
      <span className="notice-mark">{notice.kind === "bad" ? <AlertIcon /> : <CheckIcon />}</span>
      <span>{notice.text}</span>
      <button className="icon" type="button" aria-label={t("error.dismiss")} onClick={onClose} style={{ width: 28, height: 28, color: "inherit" }}>
        <CloseIcon />
      </button>
    </div>
  );
}
