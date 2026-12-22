import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import type { AppState, GameError, PackDto, Release, ServerInfo, Settings as SettingsData } from "./api";
import { setLanguage, t, useLanguage } from "./i18n";
import { CloseIcon, MinimizeIcon, ServersIcon, SettingsIcon } from "./icons";
import { openUrl } from "@tauri-apps/plugin-opener";
import { mergeServers, type Row } from "./list";
import { confirmKey, compat } from "./compat";
import { Servers } from "./screens/Servers";
import { Settings } from "./screens/Settings";
import { JoinDialog } from "./components/JoinDialog";
import { PasswordDialog } from "./components/PasswordDialog";
import { Notice, type NoticeData } from "./components/Notice";
import { UpdateBanner } from "./components/UpdateBanner";
import { rememberHost } from "./recent";
import { rememberPassword } from "./passwords";
import logo from "./assets/logo.png";
import characters from "./assets/characters.png";

type Tab = "servers" | "settings";
type PendingJoin = { server: ServerInfo; disabled: number[]; packs: PackDto[]; password: string };

const errorText = (e: unknown) => {
  const key = typeof e === "string" ? `error.${e}` : "error.unknown";
  const text = t(key);
  return text === key ? t("error.unknown") : text;
};

export default function App() {
  useLanguage();
  const [state, setState] = useState<AppState | null>(null);
  const [tab, setTab] = useState<Tab>("servers");
  const [servers, setServers] = useState<ServerInfo[]>([]);
  const [loading, setLoading] = useState(false);
  const [onlineUnavailable, setOnlineUnavailable] = useState(false);
  const [gameRunning, setGameRunning] = useState(false);
  const [active, setActive] = useState<string | null>(null);
  const [notice, setNotice] = useState<NoticeData | null>(null);
  const [pending, setPending] = useState<PendingJoin | null>(null);
  const [askPassword, setAskPassword] = useState<Row | null>(null);
  const [release, setRelease] = useState<Release | null>(null);
  const [installing, setInstalling] = useState(false);
  const [checking, setChecking] = useState(false);
  const [checkResult, setCheckResult] = useState<"upToDate" | null>(null);
  const [pickError, setPickError] = useState<GameError | null>(null);
  const stateRef = useRef<AppState | null>(null);
  stateRef.current = state;

  const reload = useCallback(async () => {
    const s = await api.getState();
    setLanguage(s.settings.language);
    setState(s);
    return s;
  }, []);

  const refreshId = useRef(0);
  const refresh = useCallback(async () => {
    const id = ++refreshId.current;
    const current = () => id === refreshId.current;
    setLoading(true);
    let lan: ServerInfo[] = [];
    let online: ServerInfo[] = [];
    let favs: ServerInfo[] = [];
    const show = () => current() && setServers(mergeServers(lan, online, favs));
    const local = (async () => {
      lan = await api.discover();
      show();
      const favorites = stateRef.current?.settings.favorites ?? [];
      const missing = favorites.filter((f) => !lan.some((s) => s.addr === f));
      favs = (await Promise.all(missing.map((f) => api.queryServer(f)))).filter((s): s is ServerInfo => !!s);
      show();
    })();
    const internet = api.discoverOnline().then(
      (list) => {
        online = list;
        if (current()) setOnlineUnavailable(false);
        show();
      },
      () => current() && setOnlineUnavailable(true),
    );
    try {
      await Promise.all([local, internet]);
    } finally {
      if (current()) setLoading(false);
    }
  }, []);

  const checkUpdate = useCallback(async (manual = false) => {
    setChecking(true);
    try {
      const found = await api.checkUpdate();
      setRelease(found);
      setCheckResult(found ? null : "upToDate");
    } catch {
      setCheckResult(null);
      if (manual) setNotice({ kind: "bad", text: t("error.Network") });
    } finally {
      setChecking(false);
    }
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    api.onGameExited(() => {
      setGameRunning(false);
      setActive(null);
    }).then((u) => (unlisten = u));
    reload().then(() => {
      refresh();
      checkUpdate();
    });
    return () => unlisten?.();
  }, [reload, refresh, checkUpdate]);

  const updateSettings = useCallback(async (patch: Partial<SettingsData>) => {
    const current = stateRef.current;
    if (!current) return;
    const settings = { ...current.settings, ...patch };
    await api.saveSettings(settings);
    if (patch.language) {
      await reload();
    } else {
      setState({ ...current, settings });
    }
  }, [reload]);

  if (!state) return <div className="shell" />;

  const me = { gameVersion: state.game?.game_version ?? null, modVersion: state.mod_version, packs: state.packs };
  const nickname = state.settings.nickname.trim();

  const toggleFavorite = (addr: string) => {
    const favs = state.settings.favorites;
    updateSettings({ favorites: favs.includes(addr) ? favs.filter((f) => f !== addr) : [...favs, addr] });
  };

  const launch = async (server: ServerInfo, disabled: number[], password: string) => {
    setNotice(null);
    setActive(server.addr);
    try {
      await api.joinServer(server.addr, disabled, password);
      setGameRunning(true);
      setActive(null);
    } catch (e) {
      setActive(null);
      setNotice({ kind: "bad", text: errorText(e) });
    }
  };

  const join = (row: Row, password: string) => {
    const packs = state.packs.filter((p) => p.installed && row.disabled.includes(p.number));
    if (packs.length > 0 && !state.settings.no_confirm.includes(confirmKey(row.server.addr, row.disabled))) {
      setPending({ server: row.server, disabled: row.disabled, packs, password });
    } else {
      launch(row.server, row.disabled, password);
    }
  };

  const confirmPassword = async (password: string, remember: boolean) => {
    if (!askPassword) return;
    const row = askPassword;
    setAskPassword(null);
    const passwords = rememberPassword(state.settings.passwords, row.server.addr, password, remember);
    if (passwords) await updateSettings({ passwords });
    join(row, password);
  };

  const confirmJoin = async (dontAsk: boolean) => {
    if (!pending) return;
    const p = pending;
    setPending(null);
    if (dontAsk) await updateSettings({ no_confirm: [...state.settings.no_confirm, confirmKey(p.server.addr, p.disabled)] });
    launch(p.server, p.disabled, p.password);
  };

  const directConnect = async (host: string) => {
    setNotice(null);
    const found = await api.queryServer(host);
    if (!found) {
      setNotice({ kind: "bad", text: t("direct.noReply", { host }) });
      return;
    }
    await updateSettings({ recent_hosts: rememberHost(state.settings.recent_hosts, host) });
    tryJoin({ server: found, ...compat(found, me), favorite: false });
  };

  /** Joins, or says in a notice why this server cannot be joined. */
  const tryJoin = (row: Row) => {
    if (active) return;
    setNotice(null);
    if (row.kind !== "ok") {
      const packs = state.packs.filter((pk) => row.missing.includes(pk.number)).map((pk) => pk.name).join(", ");
      const s = row.server;
      setNotice({ kind: "bad", text: t(`blocked.${row.kind}`, { name: s.name, game: s.game_version, mod: s.mod_version, packs }) });
    } else if (gameRunning) {
      setNotice({ kind: "bad", text: t("error.GameAlreadyRunning") });
    } else if (row.server.password) {
      setAskPassword(row);
    } else {
      join(row, "");
    }
  };

  const browse = async () => {
    try {
      const info = await api.pickGameDir();
      if (info) {
        setPickError(null);
        await reload();
      }
    } catch (e) {
      setPickError(e as GameError);
    }
  };

  const install = async () => {
    if (!release) return;
    setInstalling(true);
    setNotice(null);
    try {
      const result = await api.installUpdate(release.version);
      if (result === "Restarting") return;
      setNotice({ kind: "good", text: state?.mod_version ? t("update.done", { version: release.version }) : t("update.firstDone") });
      setRelease(null);
      await reload();
    } catch (e) {
      setNotice({ kind: "bad", text: errorText(e) });
    } finally {
      setInstalling(false);
    }
  };

  const win = getCurrentWindow();

  return (
    <div className="shell">
      <aside className="side" data-tauri-drag-region>
        <div className="logo" data-tauri-drag-region>
          <img src={logo} alt={t("brand.logo")} draggable={false} />
        </div>
        <img className="chars" src={characters} alt={t("brand.characters")} draggable={false} />
      </aside>
      <div className="main">
        <div className="topbar" data-tauri-drag-region>
          <nav aria-label={t("nav.sections")} className="tabs">
            <button type="button" className="tab" aria-current={tab === "servers" ? "page" : undefined} onClick={() => setTab("servers")}>
              <ServersIcon />
              {t("nav.servers")}
            </button>
            <button type="button" className="tab" aria-current={tab === "settings" ? "page" : undefined} onClick={() => setTab("settings")}>
              <SettingsIcon />
              {t("nav.settings")}
            </button>
          </nav>
          <button type="button" className="me" onClick={() => setTab("settings")} style={{ border: 0, background: "transparent", font: "inherit", color: "inherit", cursor: "pointer" }}>
            <span aria-hidden="true" className="avatar">{nickname ? [...nickname][0].toUpperCase() : "?"}</span>
            {nickname || t("nickname.none")}
          </button>
          <div style={{ display: "flex" }}>
            <button className="icon" type="button" aria-label={t("window.minimize")} onClick={() => win.minimize()}>
              <MinimizeIcon />
            </button>
            <button className="icon close" type="button" aria-label={t("window.close")} onClick={() => win.close()}>
              <CloseIcon />
            </button>
          </div>
        </div>
        <div className="content">
          {notice && <Notice notice={notice} onClose={() => setNotice(null)} />}
          {tab === "servers" ? (
            <>
              <Servers
                servers={servers}
                loading={loading}
                onlineUnavailable={onlineUnavailable}
                packs={state.packs}
                favorites={state.settings.favorites}
                me={me}
                active={active}
                recentHosts={state.settings.recent_hosts}
                onRefresh={refresh}
                onToggleFavorite={toggleFavorite}
                onJoin={tryJoin}
                onDirect={directConnect}
              />
              {release && (
                <UpdateBanner release={release} modInstalled={!!state.mod_version} installing={installing} onNotes={() => openUrl(release!.page_url)} onInstall={install} />
              )}
            </>
          ) : (
            <Settings
              state={state}
              pickError={pickError}
              release={release}
              installing={installing}
              checking={checking}
              checkResult={checkResult}
              onChange={updateSettings}
              onBrowse={browse}
              onNotes={() => openUrl(release!.page_url)}
              onInstall={install}
              onCheck={() => checkUpdate(true)}
            />
          )}
        </div>
      </div>
      {askPassword && (
        <PasswordDialog
          serverName={askPassword.server.name}
          remembered={state.settings.passwords[askPassword.server.addr] ?? null}
          onCancel={() => setAskPassword(null)}
          onConfirm={confirmPassword}
        />
      )}
      {pending && <JoinDialog serverName={pending.server.name} packs={pending.packs} onCancel={() => setPending(null)} onConfirm={confirmJoin} />}
    </div>
  );
}
