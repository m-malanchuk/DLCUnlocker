import { invoke } from '@tauri-apps/api/core';

export type RuntimeMode = 'native' | 'proton' | 'unknown';
export type Integration = 'creamlinux' | 'smoke';
export type GameSource = 'steam' | 'local';

export interface GameRecord {
  appId?: string;
  name: string;
  libraryPath: string;
  installPath: string;
  selectionKey: string;
  source: GameSource;
  localGameId?: string;
  modeOverride?: RuntimeMode;
  runtimeMode?: RuntimeMode;
  integrationChoice?: Integration;
  steamInstallPath?: string;
  steamManagedPath?: boolean;
  steamRoot?: string;
  buildId?: string;
  depotIds?: string[];
  depotManifests?: Record<string, string>;
}

export interface GameDirectory {
  id: string;
  name: string;
  gameKeys: string[];
}

export interface ScanNotice {
  path: string;
  messageCode: string;
}

export interface ScanResult {
  roots: string[];
  libraries: string[];
  games: GameRecord[];
  notices: ScanNotice[];
  unclassifiedCount: number;
}

export interface SteamSearchResult {
  appId: string;
  name: string;
}

export interface GameRecordInput {
  id?: string;
  name: string;
  installPath: string;
  appId?: string;
  runtimeMode: Exclude<RuntimeMode, 'unknown'>;
  integration: Integration;
}

export interface DlcRecord {
  appId: string | number;
  name: string;
  nameAvailable?: boolean;
  steamInstalled: boolean;
  integrationEnabled: boolean;
  enabled?: boolean;
  status?: string;
}

export interface GameDetails {
  appId?: string;
  name: string;
  source: GameSource;
  steamLinked: boolean;
  localGameId?: string;
  libraryPath: string;
  installPath: string;
  mode: RuntimeMode;
  modeReason?: string;
  runtimeVersion?: string;
  runtimeLabel?: string;
  integration: Integration;
  integrationCompatibility?: {
    status?: 'confirmed' | 'unsupported' | 'unverified' | 'unknown';
    reason?: string;
  };
  dlc: DlcRecord[];
  catalogIsStale?: boolean;
  catalogUnavailable?: boolean;
  appInfoUnavailable?: boolean;
}

export interface DlcMutationResult {
  appId?: string | number;
  enabled?: boolean;
  restartRequired?: boolean;
  setup?: boolean;
  skipped?: boolean;
  canceled?: boolean;
  messageCode?: string;
}

export interface BulkDlcResult {
  canceled?: boolean;
  messageCode?: string;
  results?: DlcMutationResult[];
}

export interface PickerResult {
  canceled: boolean;
  steamRoot?: string;
  installPath?: string;
}

export async function scanLibrary(): Promise<ScanResult> {
  return invoke<ScanResult>('scan_library');
}

export async function listGameDirectories(): Promise<GameDirectory[]> {
  return invoke<GameDirectory[]>('list_game_directories');
}

export async function createGameDirectory(name: string): Promise<GameDirectory> {
  return invoke<GameDirectory>('create_game_directory', { name });
}

export async function setGameDirectory(selectionKey: string, directoryId?: string): Promise<GameDirectory[]> {
  return invoke<GameDirectory[]>('set_game_directory', { selectionKey, directoryId: directoryId ?? null });
}

export async function chooseSteamRoot(title: string): Promise<PickerResult> {
  return invoke<PickerResult>('choose_steam_root', { title });
}

export async function chooseGameFolder(defaultPath: string | undefined, title: string): Promise<PickerResult> {
  return invoke<PickerResult>('choose_game_folder', { defaultPath, title });
}

export async function searchSteamGames(term: string, locale: string): Promise<SteamSearchResult[]> {
  return invoke<SteamSearchResult[]>('search_steam_games', { term, locale });
}

export async function saveLocalGame(record: GameRecordInput): Promise<{ id: string }> {
  return invoke<{ id: string }>('save_local_game', { record });
}

export async function saveSteamGame(selectionKey: string, record: GameRecordInput): Promise<void> {
  return invoke<void>('save_steam_game', { selectionKey, record });
}

export async function getGameDetails(appId: string, libraryPath: string, locale: string): Promise<GameDetails> {
  return invoke<GameDetails>('get_game_details', { appId, libraryPath, locale });
}

export async function enableDlc(appId: string, libraryPath: string): Promise<BulkDlcResult> {
  return invoke<BulkDlcResult>('enable_dlc', { appId, libraryPath });
}

export async function setDlcEnabled(
  appId: string,
  libraryPath: string,
  dlcId: string,
  enabled: boolean,
): Promise<DlcMutationResult> {
  return invoke<DlcMutationResult>('set_dlc_enabled', { appId, libraryPath, dlcId, enabled });
}

export async function openDlcManagement(appId: string, libraryPath: string): Promise<{ opened: boolean }> {
  return invoke<{ opened: boolean }>('open_dlc_management', { appId, libraryPath });
}

export async function openSteamStorePage(appId: string): Promise<{ opened: boolean }> {
  return invoke<{ opened: boolean }>('open_steam_store_page', { appId });
}

export type BackendCodeLocalizer = (code: string) => string | undefined;

export function errorMessage(
  error: unknown,
  fallback: string,
  localizeCode?: BackendCodeLocalizer,
): string {
  const code = typeof error === 'string'
    ? error
    : error instanceof Error
      ? error.message
      : undefined;
  return (code && localizeCode?.(code)) || fallback;
}
