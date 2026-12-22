import type { Language } from "./i18n";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface ServerInfo {
  name: string;
  addr: string;
  players: number;
  max_players: number;
  game_version: string;
  mod_version: string;
  disabled_packs: number[];
  ping_ms: number;
  online: boolean;
  /** The server asks for a password. */
  password: boolean;
}

export interface Settings {
  nickname: string;
  language: Language;
  game_dir: string | null;
  favorites: string[];
  no_confirm: string[];
  recent_hosts: string[];
  /** Remembered server passwords, by server address. */
  passwords: Record<string, string>;
}

export interface GameInfo {
  dir: string;
  exe: string;
  game_version: string | null;
  installed_pack_folders: string[];
}

export type GameError = "ExeMissing" | "NotLegacyCollection";

export interface PackDto {
  number: number;
  folder: string;
  name: string;
  installed: boolean;
}

export interface AppState {
  settings: Settings;
  game: GameInfo | null;
  game_error: GameError | null;
  mod_version: string | null;
  packs: PackDto[];
}

export interface Release {
  version: string;
  title: string;
  notes: string;
  prerelease: boolean;
  page_url: string;
  banner_url: string | null;
  banner: string | null;
  mod_version: string | null;
  launcher_version: string | null;
}

export type JoinError =
  | "NicknameInvalid"
  | "GameNotFound"
  | "SteamNotRunning"
  | "GameAlreadyRunning"
  | "ExeMissing"
  | "Io";

export type InstallError = "GameNotFound" | "GameRunning" | "Network" | "Io";

export const getState = () => invoke<AppState>("get_state");
export const saveSettings = (settings: Settings) => invoke<void>("save_settings", { settings });
export const pickGameDir = () => invoke<GameInfo | null>("pick_game_dir");
export const discover = () => invoke<ServerInfo[]>("discover");
/** Rejects with "RegistryUnavailable" when the online list cannot be read. */
export const discoverOnline = () => invoke<ServerInfo[]>("discover_online");
export const queryServer = (host: string) => invoke<ServerInfo | null>("query_server", { host });
export const joinServer = (server: string, disabled: number[], password: string) =>
  invoke<void>("join_server", { server, disabled, password });
/** Rejects with "Network" when GitHub cannot be reached. */
export const checkUpdate = () => invoke<Release | null>("check_update");
export const installUpdate = (version: string) => invoke<"Done" | "Restarting">("install_update", { version });
export const onGameExited = (cb: () => void): Promise<UnlistenFn> => listen("game-exited", cb);
