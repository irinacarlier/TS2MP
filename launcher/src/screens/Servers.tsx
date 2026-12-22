import { useState, type CSSProperties, type FormEvent } from "react";
import type { Me } from "../compat";
import type { PackDto, ServerInfo } from "../api";
import { arrange, type Row, type Sort, type SortKey } from "../list";
import { t } from "../i18n";
import { GlobeIcon, InfoIcon, KeyIcon, JoinIcon, LockIcon, RefreshIcon, SearchIcon, SortIcon, StarIcon } from "../icons";
import { PackIcon } from "../components/PackIcon";
import { packState, type PackState } from "../packState";

const COLUMNS = "minmax(0,1fr) 128px 66px 60px 60px 56px 24px";

export function Servers(props: {
  servers: ServerInfo[];
  loading: boolean;
  onlineUnavailable: boolean;
  packs: PackDto[];
  favorites: string[];
  me: Me;
  /** Address of the server whose game is being launched. */
  active: string | null;
  recentHosts: string[];
  onRefresh: () => void;
  onToggleFavorite: (addr: string) => void;
  onJoin: (row: Row) => void;
  onDirect: (host: string) => Promise<void>;
}) {
  const [query, setQuery] = useState("");
  const [onlyCompatible, setOnlyCompatible] = useState(false);
  const [sort, setSort] = useState<Sort>({ key: "ping", dir: "asc" });
  const [host, setHost] = useState("");
  const [connecting, setConnecting] = useState(false);
  const { rows, total, compatible } = arrange(props.servers, { favorites: props.favorites, query, onlyCompatible, sort, me: props.me });

  const toggleSort = (key: SortKey) =>
    setSort((s) => (s.key === key ? { key, dir: s.dir === "asc" ? "desc" : "asc" } : { key, dir: key === "ping" ? "asc" : "desc" }));
  const ariaSort = (key: SortKey) => (sort.key === key ? (sort.dir === "asc" ? "ascending" : "descending") : "none");

  const [selected, setSelected] = useState<string | null>(null);
  const busy = connecting || props.active !== null;

  const select = (addr: string) => {
    setSelected(addr);
    setHost(addr);
  };

  const join = (row: Row) => {
    select(row.server.addr);
    if (!busy) props.onJoin(row);
  };

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const target = host.trim();
    if (!target || busy) return;
    const picked = target === selected ? rows.find((r) => r.server.addr === selected) : undefined;
    if (picked) {
      props.onJoin(picked);
      return;
    }
    setConnecting(true);
    try {
      await props.onDirect(target);
    } finally {
      setConnecting(false);
    }
  };

  return (
    <>
      <section style={{ flex: 1, minHeight: 0, display: "flex", flexDirection: "column" }}>
        <div style={{ display: "flex", alignItems: "center", gap: 10, paddingBottom: 16 }}>
          <label style={{ flex: 1, minWidth: 0, display: "flex", alignItems: "center", gap: 10, height: 44, boxSizing: "border-box", padding: "0 14px", borderRadius: 8, background: "#fff", boxShadow: "inset 0 0 0 1.5px #B9CCE3", color: "#4A6185" }}>
            <SearchIcon />
            <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={t("servers.search")} aria-label={t("servers.searchLabel")} style={{ flex: 1, minWidth: 0, border: 0, outline: 0, font: "inherit", fontSize: 15, color: "#10264A", background: "transparent" }} />
          </label>
          <div role="group" aria-label={t("servers.show")} className="tabs" style={{ flex: "none" }}>
            <button type="button" className="seg" aria-pressed={!onlyCompatible} onClick={() => setOnlyCompatible(false)}>
              {t("servers.all")}
              <span className="count">{total}</span>
            </button>
            <button type="button" className="seg" aria-pressed={onlyCompatible} onClick={() => setOnlyCompatible(true)}>
              {t("servers.compatible")}
              <span className="count">{compatible}</span>
            </button>
          </div>
          <button type="button" className="btn line" aria-label={t("servers.refresh")} title={t("servers.refresh")} onClick={props.onRefresh} disabled={props.loading} style={{ flex: "none", width: 44, minHeight: 44, padding: 0 }}>
            <span style={{ display: "grid", animation: props.loading ? "spin 1s linear infinite" : undefined }}>
              <RefreshIcon />
            </span>
          </button>
        </div>

        <div role="table" aria-label={t("servers.table")} style={{ position: "relative", flex: 1, minHeight: 0, display: "flex", flexDirection: "column", borderTop: "1.5px solid #D5E2F1" }}>
          <div role="rowgroup" style={{ flex: 1, minHeight: 0, overflow: "auto", scrollbarGutter: "stable" }}>
            <div role="row" style={{ position: "sticky", top: 0, zIndex: 2, display: "grid", gridTemplateColumns: COLUMNS, gap: 10, alignItems: "center", height: 34, padding: "0 8px", background: "#F8FBFE", fontSize: 13, fontWeight: 600, color: "#4A6185", borderBottom: "1px solid #D5E2F1" }}>
              <span role="columnheader" style={{ paddingLeft: 34 }}>{t("servers.colServer")}</span>
              <span role="columnheader" className="tip" style={{ position: "relative", display: "flex", alignItems: "center", gap: 6, whiteSpace: "nowrap" }}>
                {t("servers.colPacks")}
                <button className="info" type="button" aria-label={t("servers.legendButton")} aria-describedby="pack-legend">
                  <InfoIcon />
                </button>
                <ul id="pack-legend" role="tooltip" className="pop">
                  {LEGEND.map((state) => (
                    <li key={state} style={{ display: "flex", alignItems: "center", gap: 10 }}>
                      {props.packs[0] && <PackIcon pack={props.packs[0]} size={20} alt="" style={PACK_STYLE[state]} />}
                      <span>{t(`servers.legend.${state}`)}</span>
                    </li>
                  ))}
                </ul>
              </span>
              <span role="columnheader" aria-sort={ariaSort("players")} style={{ textAlign: "center" }}>
                <button className="sort" type="button" data-active={sort.key === "players"} onClick={() => toggleSort("players")}>
                  <span>{t("servers.colPlayers")}</span>
                  <SortIcon dir={sort.key === "players" ? sort.dir : "none"} />
                </button>
              </span>
              <span role="columnheader" style={{ textAlign: "center" }}>{t("servers.colGame")}</span>
              <span role="columnheader" style={{ textAlign: "center" }}>{t("servers.colMod")}</span>
              <span role="columnheader" aria-sort={ariaSort("ping")} style={{ textAlign: "center" }}>
                <button className="sort" type="button" data-active={sort.key === "ping"} onClick={() => toggleSort("ping")}>
                  <span>{t("servers.colPing")}</span>
                  <SortIcon dir={sort.key === "ping" ? sort.dir : "none"} />
                </button>
              </span>
              <span role="columnheader" aria-label={t("servers.colStatus")} />
            </div>
            {rows.length === 0 && (
              <div style={{ padding: "40px 8px", textAlign: "center", color: "#4A6185" }}>
                {props.loading ? (
                  <span style={{ fontWeight: 600 }}>{t("servers.searching")}</span>
                ) : (
                  <>
                    <div style={{ fontWeight: 700, fontSize: 16, color: "#10264A" }}>{t("servers.empty")}</div>
                    <div style={{ marginTop: 6 }}>{t("servers.emptyHint")}</div>
                  </>
                )}
              </div>
            )}
            {rows.map((row) => (
              <ServerRow key={row.server.addr} row={row} packs={props.packs} selected={selected === row.server.addr} onSelect={select} onToggleFavorite={props.onToggleFavorite} onJoin={join} />
            ))}
          </div>
        </div>
        {props.onlineUnavailable && <p style={{ margin: "8px 0 0", fontSize: 13, fontWeight: 500, color: "#6A7C96" }}>{t("servers.onlineUnavailable")}</p>}
      </section>

      <form onSubmit={submit} style={{ flex: "none", display: "flex", alignItems: "center", gap: 12 }}>
        <label htmlFor="direct" className="label" style={{ whiteSpace: "nowrap" }}>{t("direct.label")}</label>
        <input id="direct" className="field" list="recent-hosts" autoComplete="off" value={host} onChange={(e) => { setHost(e.target.value); if (e.target.value.trim() !== selected) setSelected(null); }} placeholder={t("direct.placeholder")} style={{ flex: 1, minWidth: 0, fontSize: 16 }} />
        <datalist id="recent-hosts">
          {props.recentHosts.map((h) => (
            <option key={h} value={h} />
          ))}
        </datalist>
        {busy ? (
          <button type="button" className="btn busy" aria-disabled="true" style={joinStyle}>
            <span className="spinner" aria-hidden="true" />
            {t("servers.launching")}
          </button>
        ) : (
          <button type="submit" className="btn" style={joinStyle} disabled={!host.trim()}>
            <JoinIcon />
            {t("servers.join")}
          </button>
        )}
      </form>
    </>
  );
}

const LEGEND: PackState[] = ["have", "missing", "off", "absent"];
const PACK_STYLE: Record<PackState, CSSProperties> = {
  have: {},
  missing: { boxShadow: "0 0 0 2px #fff, 0 0 0 4px #C0392B" },
  off: { filter: "grayscale(1)", opacity: 0.55, outline: "1.5px dashed #6A7C96", outlineOffset: 1 },
  absent: { filter: "grayscale(1)", opacity: 0.2 },
};

function ServerRow(props: {
  row: Row;
  packs: PackDto[];
  selected: boolean;
  onSelect: (addr: string) => void;
  onToggleFavorite: (addr: string) => void;
  onJoin: (row: Row) => void;
}) {
  const { server: s, kind, favorite } = props.row;
  const starLabel = favorite ? t("servers.favRemove") : t("servers.favAdd");
  return (
    <div
      className="row"
      role="row"
      tabIndex={0}
      aria-selected={props.selected}
      onClick={() => props.onSelect(s.addr)}
      onDoubleClick={() => props.onJoin(props.row)}
      onKeyDown={(e) => {
        if (e.target !== e.currentTarget) return;
        if (e.key === "Enter") props.onJoin(props.row);
        else if (e.key === " ") {
          e.preventDefault();
          props.onSelect(s.addr);
        }
      }}
      style={{ display: "grid", gridTemplateColumns: COLUMNS, gap: 10, alignItems: "center", height: 76, boxSizing: "border-box", padding: "0 8px", borderBottom: "1px solid #E3ECF6", fontSize: 15, fontWeight: 600, cursor: "pointer" }}
    >
      <div role="cell" style={{ display: "flex", alignItems: "center", gap: 6, minWidth: 0 }}>
        <button type="button" className="star" aria-pressed={favorite} aria-label={starLabel} title={starLabel} style={{ color: favorite ? "#1F7A2A" : "#6F86A8" }} onClick={(e) => { e.stopPropagation(); props.onToggleFavorite(s.addr); }} onDoubleClick={(e) => e.stopPropagation()}>
          <StarIcon fill={favorite ? "#4CC552" : "none"} />
        </button>
        <div style={{ display: "flex", flexDirection: "column", minWidth: 0 }}>
          <span style={{ display: "flex", alignItems: "center", gap: 6, minWidth: 0 }}>
            <span className="d" style={{ fontSize: 16, letterSpacing: "-.2px", fontWeight: 600, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>{s.name}</span>
            {s.online && (
              <span role="img" aria-label={t("servers.online")} title={t("servers.online")} style={{ display: "grid", flex: "none", color: "#6F86A8" }}>
                <GlobeIcon />
              </span>
            )}
            {s.password && (
              <span role="img" aria-label={t("servers.password")} title={t("servers.password")} style={{ display: "grid", flex: "none", color: "#6F86A8" }}>
                <KeyIcon />
              </span>
            )}
          </span>
          <span style={{ fontSize: 13, fontWeight: 500, color: "#4A6185", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis", userSelect: "text" }}>{s.addr}</span>
        </div>
      </div>
      <div role="cell" style={{ display: "grid", gridTemplateColumns: "repeat(4, 22px)", gap: 4 }}>
        {props.packs.map((p) => {
          const state = packState(p, props.row.disabled);
          return <PackIcon key={p.number} pack={p} size={22} alt={t(`servers.pack.${state}`, { name: p.name })} style={PACK_STYLE[state]} />;
        })}
      </div>
      <span role="cell" style={{ textAlign: "center" }}>{s.players}/{s.max_players}</span>
      <span role="cell" style={{ textAlign: "center", }}>{s.game_version}</span>
      <span role="cell" style={{ textAlign: "center", }}>{s.mod_version}</span>
      <span role="cell" style={{ textAlign: "center", fontWeight: 500, color: "#4A6185" }}>{s.ping_ms} ms</span>
      <div role="cell" style={{ display: "flex", justifyContent: "center", color: "#6F86A8" }}>
        {kind !== "ok" && (
          <span role="img" aria-label={t("servers.incompatible")} style={{ display: "grid" }}>
            <LockIcon />
          </span>
        )}
      </div>
    </div>
  );
}

const joinStyle = { width: 136, height: 36, minHeight: 36, boxSizing: "border-box" as const, padding: "0 12px", gap: 8, fontSize: 14 };
