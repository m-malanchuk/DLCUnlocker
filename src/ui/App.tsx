import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import {
  chooseGameFolder,
  chooseSteamRoot,
  createGameDirectory,
  enableDlc,
  errorMessage,
  getGameDetails,
  listGameDirectories,
  openSteamStorePage,
  saveLocalGame,
  saveSteamGame,
  scanLibrary as scanLibraryApi,
  searchSteamGames,
  setDlcEnabled,
  setGameDirectory,
  type DlcRecord,
  type GameDetails,
  type GameDirectory,
  type GameRecord,
  type GameRecordInput,
  type Integration,
  type RuntimeMode,
  type ScanResult,
  type SteamSearchResult,
} from './api';
import {
  backendMessageKey,
  DEFAULT_LOCALE,
  isLocale,
  isMessageKey,
  translate,
  type Locale,
  type MessageKey,
} from './i18n';
import Sidebar from './components/Sidebar';
import GameEditorDialog from './components/GameEditorDialog';
import GameHeader from './components/GameHeader';
import DlcPanel from './components/DlcPanel';
import { THEMES, type DlcFilter, type DlcSort, type Theme, type Translator } from './components/types';
import { integrationName, isDlcNotActivated, statusRank } from './dlcUtils';

const THEME_STORAGE_KEY = 'dlc-unlocker-theme';
const LANGUAGE_STORAGE_KEY = 'dlc-unlocker-language';
const FOLDER_EXPANSION_STORAGE_KEY = 'dlc-unlocker-folder-expansion';
const LEGACY_THEME_STORAGE_KEY = 'steam-content-inspector-theme';
const LEGACY_LANGUAGE_STORAGE_KEY = 'steam-content-inspector-language';
const LEGACY_FOLDER_EXPANSION_STORAGE_KEY = 'steam-content-inspector-folder-expansion';
const FOCUS_NAVIGATION_KEYS = new Set<string>(['Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown', 'Enter', ' ']);
function readTheme(): Theme {
  try {
    const saved = readStorageValue(THEME_STORAGE_KEY, LEGACY_THEME_STORAGE_KEY);
    return THEMES.some((theme) => theme.value === saved) ? saved as Theme : 'graphite';
  } catch {
    return 'graphite';
  }
}

function readLocale(): Locale {
  try {
    const saved = readStorageValue(LANGUAGE_STORAGE_KEY, LEGACY_LANGUAGE_STORAGE_KEY);
    return isLocale(saved) ? saved : DEFAULT_LOCALE;
  } catch {
    return DEFAULT_LOCALE;
  }
}

function readFolderExpansion(): Record<string, boolean> {
  const defaults = { all: true, linux: false, proton: false };
  try {
    const saved = readStorageValue(FOLDER_EXPANSION_STORAGE_KEY, LEGACY_FOLDER_EXPANSION_STORAGE_KEY);
    const value = saved ? JSON.parse(saved) as Record<string, unknown> : {};
    const expansion = { ...defaults } as Record<string, boolean>;
    for (const [key, isOpen] of Object.entries(value)) {
      if (typeof isOpen === 'boolean') expansion[key] = isOpen;
    }
    return expansion;
  } catch {
    return defaults;
  }
}

function readStorageValue(key: string, legacyKey: string): string | null {
  const saved = localStorage.getItem(key);
  if (saved !== null) return saved;

  const legacy = localStorage.getItem(legacyKey);
  if (legacy !== null) {
    try {
      localStorage.setItem(key, legacy);
    } catch {
      // The legacy value remains readable if storage is read-only.
    }
  }
  return legacy;
}

function localizedError(error: unknown, fallbackKey: MessageKey, t: Translator): string {
  return errorMessage(error, t(fallbackKey), (code) => (isMessageKey(code) ? t(code) : undefined));
}

function localizedBackendMessage(code: string | undefined, fallbackKey: MessageKey, t: Translator): string {
  const key = backendMessageKey(code);
  return key ? t(key) : t(fallbackKey);
}

function runtimeName(mode: RuntimeMode, label: string | undefined, t: Translator): string {
  if (mode === 'native') return t('runtime.native');
  if (mode !== 'proton') return t('runtime.unknown');
  const raw = label?.trim();
  if (!raw) return t('runtime.proton');
  if (/experimental/i.test(raw)) return t('runtime.protonExperimental');
  if (/^proton[\s_-]/i.test(raw)) {
    const version = raw.replace(/^proton[\s_-]*/i, '').trim();
    return t('runtime.protonVersion', { version });
  }
  const version = raw.match(/(?:proton)[-_ ]?(?:ge[-_ ]?)?([0-9][\w.-]*)/i)?.[1];
  if (version) return t('runtime.protonVersion', { version: /ge/i.test(raw) ? `GE ${version}` : version });
  return t('runtime.protonVersion', { version: raw });
}

type LocalizedGameLabels = {
  name: string;
  dlc: Pick<DlcRecord, 'appId' | 'name' | 'nameAvailable'>[];
};

function localizedLabels(details: GameDetails): LocalizedGameLabels {
  return {
    name: details.name,
    dlc: details.dlc.map(({ appId, name, nameAvailable }) => ({ appId, name, nameAvailable })),
  };
}

function applyLocalizedLabels(details: GameDetails, labels: LocalizedGameLabels): GameDetails {
  const dlcLabels = new Map(labels.dlc.map((item) => [String(item.appId), item]));
  return {
    ...details,
    name: labels.name,
    dlc: details.dlc.map((item) => {
      const label = dlcLabels.get(String(item.appId));
      return label ? { ...item, name: label.name, nameAvailable: label.nameAvailable } : item;
    }),
  };
}

function App() {
  const [theme, setTheme] = useState<Theme>(readTheme);
  const [locale, setLocale] = useState<Locale>(readLocale);
  const t = useCallback<Translator>((key, values) => translate(locale, key, values), [locale]);
  const [scan, setScan] = useState<ScanResult>();
  const [games, setGames] = useState<GameRecord[]>([]);
  const [directories, setDirectories] = useState<GameDirectory[]>([]);
  const [expandedFolders, setExpandedFolders] = useState<Record<string, boolean>>(readFolderExpansion);
  const [showNewFolder, setShowNewFolder] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const [folderBusy, setFolderBusy] = useState(false);
  const [selectedGame, setSelectedGame] = useState<GameRecord>();
  const [details, setDetails] = useState<GameDetails>();
  const [gameSearch, setGameSearch] = useState('');
  const [dlcFilter, setDlcFilter] = useState<DlcFilter>('all');
  const [dlcSort, setDlcSort] = useState<DlcSort>('name');
  const [libraryLoading, setLibraryLoading] = useState(true);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [enablingAll, setEnablingAll] = useState(false);
  const [busyDlcIds, setBusyDlcIds] = useState<Set<string>>(() => new Set());
  const [notice, setNotice] = useState('');
  const [error, setError] = useState('');
  const [actionMessage, setActionMessage] = useState('');

  const [editingGame, setEditingGame] = useState<GameRecord>();
  const [editorName, setEditorName] = useState('');
  const [editorPath, setEditorPath] = useState('');
  const [editorRuntime, setEditorRuntime] = useState<Exclude<RuntimeMode, 'unknown'>>('native');
  const [editorIntegration, setEditorIntegration] = useState<Integration>('creamlinux');
  const [editorAppId, setEditorAppId] = useState<string>();
  const [steamQuery, setSteamQuery] = useState('');
  const [steamResults, setSteamResults] = useState<SteamSearchResult[]>([]);
  const [steamSearchMessage, setSteamSearchMessage] = useState('');
  const [editorBusy, setEditorBusy] = useState(false);
  const [editorError, setEditorError] = useState('');

  const searchInputRef = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const translatorRef = useRef(t);
  const localeRef = useRef(locale);
  const selectionSequence = useRef(0);
  const localeRequestSequence = useRef(0);
  const localeRefreshTimer = useRef<number | undefined>(undefined);
  const localizedLabelsCache = useRef(new Map<string, Map<Locale, LocalizedGameLabels>>());
  const scanSequence = useRef(0);
  const steamSearchSequence = useRef(0);
  const selectedKeyRef = useRef<string | undefined>(undefined);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.inputModality = 'pointer';
    const onPointerDown = () => {
      root.dataset.inputModality = 'pointer';
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (FOCUS_NAVIGATION_KEYS.has(event.key)) {
        root.dataset.inputModality = 'keyboard';
      }
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, []);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch {
      // Theme selection still works for the current session when storage is disabled.
    }
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = locale;
    try {
      localStorage.setItem(LANGUAGE_STORAGE_KEY, locale);
    } catch {
      // Language selection still works for the current session when storage is disabled.
    }
  }, [locale]);

  useEffect(() => {
    try {
      localStorage.setItem(FOLDER_EXPANSION_STORAGE_KEY, JSON.stringify(expandedFolders));
    } catch {
      // Folders remain collapsible for the current session when storage is disabled.
    }
  }, [expandedFolders]);

  useEffect(() => {
    let active = true;
    void listGameDirectories().then((items) => {
      if (active) setDirectories(items);
    }).catch((directoryError) => {
      if (active) setError(localizedError(directoryError, 'sidebar.folderCreateError', translatorRef.current));
    });
    return () => { active = false; };
  }, []);

  useEffect(() => {
    translatorRef.current = t;
  }, [t]);

  const selectGame = useCallback(async (game: GameRecord) => {
    if (localeRefreshTimer.current !== undefined) {
      window.clearTimeout(localeRefreshTimer.current);
      localeRefreshTimer.current = undefined;
    }
    ++localeRequestSequence.current;
    const sequence = ++selectionSequence.current;
    const requestedLocale = localeRef.current;
    selectedKeyRef.current = game.selectionKey;
    setSelectedGame(game);
    setDetails(undefined);
    setBusyDlcIds(new Set());
    setEnablingAll(false);
    setActionMessage('');
    setError('');

    if (!game.appId) {
      const mode = game.modeOverride || 'unknown';
      setDetails({
        name: game.name,
        source: game.source,
        steamLinked: false,
        localGameId: game.localGameId,
        libraryPath: game.libraryPath,
        installPath: game.installPath,
        mode,
        modeReason: '',
        integration: game.integrationChoice || (mode === 'proton' ? 'smoke' : 'creamlinux'),
        dlc: [],
      });
      setDetailsLoading(false);
      return;
    }

    setDetailsLoading(true);
    try {
      const next = await getGameDetails(game.appId, game.libraryPath, requestedLocale);
      if (sequence !== selectionSequence.current) return;
      const perGame = localizedLabelsCache.current.get(game.appId) || new Map<Locale, LocalizedGameLabels>();
      perGame.set(requestedLocale, localizedLabels(next));
      localizedLabelsCache.current.set(game.appId, perGame);
      setDetails(next);
    } catch (requestError) {
      if (sequence !== selectionSequence.current) return;
      setError(localizedError(requestError, 'game.loadingError', translatorRef.current));
    } finally {
      if (sequence === selectionSequence.current) setDetailsLoading(false);
    }
  }, []);

  const scanLibrary = useCallback(async (preferredKey?: string, preferredLocalId?: string) => {
    const sequence = ++scanSequence.current;
    const previousKey = preferredKey || selectedKeyRef.current;
    setLibraryLoading(true);
    setNotice('');
    setError('');
    try {
      const result = await scanLibraryApi();
      if (sequence !== scanSequence.current) return;
      setScan(result);
      setGames(result.games);
      const preferred = preferredLocalId
        ? result.games.find((game) => game.localGameId === preferredLocalId)
        : undefined;
      const next = preferred
        || result.games.find((game) => game.selectionKey === previousKey)
        || result.games[0];
      if (next) {
        await selectGame(next);
      } else {
        ++selectionSequence.current;
        selectedKeyRef.current = undefined;
        setSelectedGame(undefined);
        setDetails(undefined);
        setDetailsLoading(false);
      }

      const messages: string[] = [];
      if (result.unclassifiedCount > 0) messages.push(translatorRef.current('scan.hiddenUnknown', { count: result.unclassifiedCount }));
      if (result.notices.length > 0) messages.push(translatorRef.current('scan.warnings', { count: result.notices.length }));
      if (messages.length > 0) setNotice(messages.join(' · '));
    } catch (scanError) {
      if (sequence !== scanSequence.current) return;
      setScan(undefined);
      setGames([]);
      setSelectedGame(undefined);
      setDetails(undefined);
      setError(localizedError(scanError, 'game.scanError', translatorRef.current));
    } finally {
      if (sequence === scanSequence.current) setLibraryLoading(false);
    }
  }, [selectGame]);

  useEffect(() => {
    void scanLibrary();
  }, [scanLibrary]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === '/' && !event.ctrlKey && !event.metaKey && !event.altKey) {
        const target = event.target as HTMLElement | null;
        const typing = target?.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target?.tagName || '');
        if (!typing) {
          event.preventDefault();
          searchInputRef.current?.focus();
        }
      }
    };
    document.addEventListener('keydown', onKeyDown);
    return () => document.removeEventListener('keydown', onKeyDown);
  }, []);

  useEffect(() => {
    if (!editingGame || editingGame.source !== 'local') return;
    const query = steamQuery.trim();
    const sequence = ++steamSearchSequence.current;
    setSteamResults([]);
    if (query.length < 2) {
      setSteamSearchMessage(query ? t('search.typeAnotherCharacter') : t('search.enterGameTitle'));
      return;
    }

    setSteamSearchMessage(t('search.searchingSteam'));
    const timer = window.setTimeout(async () => {
      try {
        const results = await searchSteamGames(query, locale);
        if (sequence !== steamSearchSequence.current) return;
        setSteamResults(results);
        setSteamSearchMessage(results.length ? '' : t('search.noResults'));
      } catch (searchError) {
        if (sequence !== steamSearchSequence.current) return;
        setSteamResults([]);
        setSteamSearchMessage(localizedError(searchError, 'search.error', t));
      }
    }, 300);
    return () => {
      window.clearTimeout(timer);
      ++steamSearchSequence.current;
    };
  }, [editingGame, steamQuery, t]);

  const filteredGames = useMemo(() => {
    const query = gameSearch.trim().toLocaleLowerCase(locale);
    return games.filter((game) => game.name.toLocaleLowerCase(locale).includes(query));
  }, [games, gameSearch, locale]);

  const gameRuntimeMode = (game: GameRecord): RuntimeMode => selectedGame?.selectionKey === game.selectionKey
    ? details?.mode || game.runtimeMode || game.modeOverride || 'unknown'
    : game.runtimeMode || game.modeOverride || 'unknown';

  const toggleFolder = (folderKey: string) => {
    setExpandedFolders((current) => ({ ...current, [folderKey]: !current[folderKey] }));
  };

  const handleCreateFolder = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const name = newFolderName.trim();
    if (!name || folderBusy) return;
    setFolderBusy(true);
    setError('');
    try {
      const directory = await createGameDirectory(name);
      setDirectories((current) => [...current, directory]);
      setExpandedFolders((current) => ({ ...current, [`custom:${directory.id}`]: true }));
      setNewFolderName('');
      setShowNewFolder(false);
    } catch (directoryError) {
      setError(localizedError(directoryError, 'sidebar.folderCreateError', t));
    } finally {
      setFolderBusy(false);
    }
  };

  const handleDropOnDirectory = async (selectionKey: string, directoryId?: string) => {
    if (!selectionKey || !directoryId || folderBusy) return;
    setFolderBusy(true);
    setError('');
    try {
      const next = await setGameDirectory(selectionKey, directoryId);
      setDirectories(next);
    } catch (directoryError) {
      setError(localizedError(directoryError, 'sidebar.folderCreateError', t));
    } finally {
      setFolderBusy(false);
    }
  };

  const dlcCounts = useMemo(() => {
    const items = details?.dlc || [];
    return {
      total: items.length,
      official: items.filter((item) => item.steamInstalled).length,
      integration: items.filter((item) => item.integrationEnabled).length,
      inactive: items.filter(isDlcNotActivated).length,
    };
  }, [details]);

  const visibleDlc = useMemo(() => {
    const items = [...(details?.dlc || [])].filter((item) => {
      if (dlcFilter === 'official') return item.steamInstalled;
      if (dlcFilter === 'integration') return item.integrationEnabled;
      if (dlcFilter === 'inactive') return isDlcNotActivated(item);
      return true;
    });
    items.sort((left, right) => {
      if (dlcSort === 'status') {
        const byStatus = statusRank(left) - statusRank(right);
        if (byStatus !== 0) return byStatus;
      }
      return left.name.localeCompare(right.name, locale, { sensitivity: 'base' });
    });
    return items;
  }, [details, dlcFilter, dlcSort, locale]);

  const openEditor = (game: GameRecord, focusSteamLink = false) => {
    setEditingGame(game);
    setEditorName(game.name);
    setEditorPath(game.installPath);
    const mode = game.modeOverride || (selectedGame?.selectionKey === game.selectionKey ? details?.mode : undefined) || 'native';
    const integration = game.integrationChoice || (selectedGame?.selectionKey === game.selectionKey ? details?.integration : undefined)
      || (mode === 'proton' ? 'smoke' : 'creamlinux');
    setEditorRuntime(mode === 'unknown' ? 'native' : mode);
    setEditorIntegration(mode === 'proton' ? 'smoke' : integration);
    setEditorAppId(game.source === 'local' ? game.appId : undefined);
    setSteamQuery('');
    setSteamResults([]);
    setSteamSearchMessage(t('search.enterGameTitle'));
    setEditorError('');
    window.setTimeout(() => {
      dialogRef.current?.showModal();
      if (focusSteamLink) document.querySelector<HTMLInputElement>('#steam-game-search')?.focus();
    }, 0);
  };

  const closeEditor = () => {
    if (dialogRef.current?.open) dialogRef.current.close();
    setEditingGame(undefined);
    setEditorError('');
  };

  const addLocalGame = async () => {
    setError('');
    try {
      const picked = await chooseGameFolder(undefined, t('editor.gameFolder'));
      if (picked.canceled || !picked.installPath) return;
      const name = picked.installPath.split(/[\\/]/).filter(Boolean).at(-1) || t('editor.localGame');
      openEditor({
        appId: undefined,
        name,
        libraryPath: `local:new`,
        installPath: picked.installPath,
        selectionKey: 'local:new',
        source: 'local',
        modeOverride: 'native',
        integrationChoice: 'creamlinux',
      });
    } catch (pickError) {
      setError(localizedError(pickError, 'game.folderPickError', t));
    }
  };

  const selectSteamRoot = async () => {
    setError('');
    try {
      const result = await chooseSteamRoot(t('sidebar.chooseSteam'));
      if (!result.canceled) await scanLibrary();
    } catch (pickError) {
      setError(localizedError(pickError, 'game.steamPickError', t));
    }
  };

  const handleSaveGame = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const game = editingGame;
    if (!game || editorBusy) return;
    setEditorBusy(true);
    setEditorError('');
    const record: GameRecordInput = {
      name: editorName.trim(),
      installPath: editorPath.trim(),
      runtimeMode: editorRuntime,
      integration: editorRuntime === 'proton' ? 'smoke' : editorIntegration,
    };
    try {
      if (game.source === 'local') {
        record.id = game.localGameId;
        record.appId = editorAppId;
        const saved = await saveLocalGame(record);
        closeEditor();
        await scanLibrary(undefined, saved.id);
      } else {
        await saveSteamGame(game.selectionKey, record);
        closeEditor();
        await scanLibrary(game.selectionKey);
      }
      setNotice(t('game.saveSuccess'));
    } catch (saveError) {
      setEditorError(localizedError(saveError, 'game.saveError', t));
    } finally {
      setEditorBusy(false);
    }
  };

  const browseEditorPath = async () => {
    setEditorError('');
    try {
      const picked = await chooseGameFolder(editorPath || undefined, t('editor.gameFolder'));
      if (!picked.canceled && picked.installPath) setEditorPath(picked.installPath);
    } catch (pickError) {
      setEditorError(localizedError(pickError, 'editor.folderError', t));
    }
  };

  const goToStorePage = async (appId?: string | number) => {
    if (appId === undefined || appId === '') return;
    setError('');
    try {
      await openSteamStorePage(String(appId));
    } catch (openError) {
      setError(localizedError(openError, 'game.openStoreError', t));
    }
  };

  const updateDlc = async (item: DlcRecord, enabled: boolean) => {
    const current = details;
    const game = selectedGame;
    if (!current?.appId || !game || !['native', 'proton'].includes(current.mode)) return;
    const key = String(item.appId);
    const selectionKey = game.selectionKey;
    const busyKey = `${selectionKey}\\0${key}`;
    setBusyDlcIds((previous) => new Set(previous).add(busyKey));
    setActionMessage('');
    setError('');
    try {
      const result = await setDlcEnabled(current.appId, current.libraryPath, key, enabled);
      if (selectedKeyRef.current !== selectionKey) return;
      if (result.canceled) {
        setActionMessage(t('action.cancelled'));
      } else if (result.setup && current.integration === 'smoke') {
        const next = await getGameDetails(current.appId, current.libraryPath, locale);
        if (selectedKeyRef.current !== selectionKey) return;
        setDetails(next);
        setActionMessage(localizedBackendMessage(result.messageCode, 'action.smokeSetup', t));
      } else {
        setDetails((previous) => previous ? {
          ...previous,
          dlc: previous.dlc.map((entry) => String(entry.appId) === key
            ? { ...entry, integrationEnabled: result.enabled ?? enabled, enabled: result.enabled ?? enabled }
            : entry),
        } : previous);
        setActionMessage(localizedBackendMessage(result.messageCode, 'action.restartRequired', t));
      }
    } catch (toggleError) {
      if (selectedKeyRef.current === selectionKey) {
        setError(localizedError(toggleError, 'game.updateDlcError', t));
      }
    } finally {
      if (selectedKeyRef.current === selectionKey) {
        setBusyDlcIds((previous) => {
          const next = new Set(previous);
          next.delete(busyKey);
          return next;
        });
      }
    }
  };

  const enableAllDlc = async () => {
    const current = details;
    const game = selectedGame;
    if (!current?.appId || !game || enablingAll) return;
    const selectionKey = game.selectionKey;
    setEnablingAll(true);
    setActionMessage('');
    setError('');
    try {
      const result = await enableDlc(current.appId, current.libraryPath);
      if (selectedKeyRef.current !== selectionKey) return;
      if (result.canceled) setActionMessage(t('action.cancelled'));
      else {
        const next = await getGameDetails(current.appId, current.libraryPath, locale);
        if (selectedKeyRef.current !== selectionKey) return;
        setDetails(next);
        setActionMessage(localizedBackendMessage(result.messageCode, 'action.allEnabled', t));
      }
    } catch (enableError) {
      if (selectedKeyRef.current === selectionKey) {
        setError(localizedError(enableError, 'game.enableDlcError', t));
      }
    } finally {
      if (selectedKeyRef.current === selectionKey) setEnablingAll(false);
    }
  };

  const changeLocale = (nextLocale: Locale) => {
    if (nextLocale === locale) return;
    localeRef.current = nextLocale;
    setLocale(nextLocale);
    const game = selectedGame;
    if (!game?.appId) return;
    if (localeRefreshTimer.current !== undefined) {
      window.clearTimeout(localeRefreshTimer.current);
      localeRefreshTimer.current = undefined;
    }
    const sequence = ++selectionSequence.current;
    const requestSequence = ++localeRequestSequence.current;
    const cachedLabels = localizedLabelsCache.current.get(game.appId)?.get(nextLocale);
    if (cachedLabels && details) {
      setDetails((current) => current ? applyLocalizedLabels(current, cachedLabels) : current);
      setDetailsLoading(false);
      return;
    }

    setDetailsLoading(!details);
    localeRefreshTimer.current = window.setTimeout(() => {
      localeRefreshTimer.current = undefined;
      void getGameDetails(game.appId!, game.libraryPath, nextLocale)
      .then((next) => {
        if (sequence !== selectionSequence.current
          || requestSequence !== localeRequestSequence.current
          || selectedKeyRef.current !== game.selectionKey) return;
        const perGame = localizedLabelsCache.current.get(game.appId!) || new Map<Locale, LocalizedGameLabels>();
        const labels = localizedLabels(next);
        perGame.set(nextLocale, labels);
        localizedLabelsCache.current.set(game.appId!, perGame);
        setDetails((current) => current ? applyLocalizedLabels(current, labels) : next);
      })
      .catch((requestError) => {
        if (sequence === selectionSequence.current && !details) {
          const nextTranslator: Translator = (key, values) => translate(nextLocale, key, values);
          setError(localizedError(requestError, 'game.loadingError', nextTranslator));
        }
      })
      .finally(() => {
        if (sequence === selectionSequence.current
          && requestSequence === localeRequestSequence.current) setDetailsLoading(false);
      });
    }, 140);
  };

  useEffect(() => () => {
    if (localeRefreshTimer.current !== undefined) window.clearTimeout(localeRefreshTimer.current);
  }, []);

  const handleSteamSearchInput = (value: string) => {
    setSteamQuery(value);
    setEditorAppId(undefined);
  };

  const chooseSteamSearchResult = (result: SteamSearchResult) => {
    setEditorAppId(result.appId);
    setSteamQuery(result.name);
    setSteamResults([]);
    setSteamSearchMessage(t('search.linkedAppId', { appId: result.appId }));
  };

  const integration = details?.integration || selectedGame?.integrationChoice || 'creamlinux';
  const backendLabel = integrationName(integration);
  const runtimeLabel = runtimeName(details?.mode || selectedGame?.modeOverride || 'unknown', details?.runtimeLabel, t);
  const gameAppId = selectedGame?.appId || details?.appId;
  const enableableCount = details?.dlc.filter((item) => integration === 'smoke'
    ? !item.integrationEnabled
    : !item.steamInstalled && !item.integrationEnabled).length || 0;
  const canEnableAll = Boolean(details?.appId && ['native', 'proton'].includes(details.mode) && enableableCount > 0);

  return (
    <div className="app-shell">
      <Sidebar
        t={t}
        locale={locale}
        theme={theme}
        onThemeChange={setTheme}
        onLocaleChange={changeLocale}
        search={gameSearch}
        onSearchChange={setGameSearch}
        searchInputRef={searchInputRef}
        libraryLoading={libraryLoading}
        filteredGames={filteredGames}
        selectedGame={selectedGame}
        directories={directories}
        expandedFolders={expandedFolders}
        onToggleFolder={toggleFolder}
        showNewFolder={showNewFolder}
        onToggleNewFolder={() => setShowNewFolder((current) => !current)}
        onCancelNewFolder={() => { setShowNewFolder(false); setNewFolderName(''); }}
        newFolderName={newFolderName}
        onNewFolderNameChange={setNewFolderName}
        folderBusy={folderBusy}
        onCreateFolder={(event) => void handleCreateFolder(event)}
        runtimeForGame={gameRuntimeMode}
        onSelectGame={(game) => void selectGame(game)}
        onDropGame={(selectionKey, directoryId) => void handleDropOnDirectory(selectionKey, directoryId)}
        onSelectSteamRoot={() => void selectSteamRoot()}
        onAddLocalGame={() => void addLocalGame()}
      />

      <main className="main-panel">
        <header className="topbar">
          <span className="topbar-label">{selectedGame ? t('top.game') : t('top.library')}</span>
          <button className="icon-button" type="button" title={t('top.refresh')} aria-label={t('top.refresh')} onClick={() => void scanLibrary()} disabled={libraryLoading}>
            <RefreshIcon />
          </button>
        </header>

        <div className="workspace">
          {(error || notice || (scan?.notices.length || 0) > 0) && (
            <div className={`notice${error ? ' is-error' : ''}`} role={error ? 'alert' : 'status'}>
              <div className="notice-copy">
                <span>{error || notice}</span>
                {!error && scan?.notices.length ? (
                  <details className="notice-details">
                    <summary>{t('scan.showReasons')}</summary>
                    <ul>
                      {scan.notices.map((item, index) => (
                        <li key={`${item.path}-${index}`}>
                          <span>{localizedBackendMessage(item.messageCode, 'game.scanError', t)}</span>
                          <code>{item.path}</code>
                        </li>
                      ))}
                    </ul>
                  </details>
                ) : null}
              </div>
              {error && <button className="notice-close" type="button" onClick={() => setError('')} aria-label={t('common.close')}>×</button>}
            </div>
          )}

          {libraryLoading && games.length === 0 ? (
            <div className="welcome-state"><span className="loader" /><span>{t('scan.loading')}</span></div>
          ) : !games.length ? (
            <section className="empty-state">
              <div className="empty-mark" aria-hidden="true"><LibraryIcon /></div>
              <h1>{error ? t('scan.emptyReadFailed') : scan?.roots.length ? t('scan.emptyNoGames') : t('scan.emptySteamMissing')}</h1>
              <p>{error || (scan?.roots.length ? t('scan.checkLibrary') : t('scan.chooseInstalledGamesFolder'))}</p>
              <button className="primary-button" type="button" onClick={() => void selectSteamRoot()}>
                {t('scan.chooseSteam')}
              </button>
            </section>
          ) : selectedGame ? (
            <>
              <GameHeader
                game={selectedGame}
                name={details?.name || selectedGame.name}
                appId={gameAppId}
                installPath={details?.installPath || selectedGame.installPath}
                runtime={details?.mode || selectedGame.modeOverride || 'unknown'}
                runtimeLabel={runtimeLabel}
                integration={integration}
                integrationLabel={backendLabel}
                t={t}
                onOpenStorePage={(appId) => void goToStorePage(appId)}
                onLinkSteam={() => openEditor(selectedGame, true)}
                onEdit={() => openEditor(selectedGame)}
              />
              <DlcPanel
                details={details}
                detailsLoading={detailsLoading}
                integration={integration}
                backendLabel={backendLabel}
                counts={dlcCounts}
                filter={dlcFilter}
                sort={dlcSort}
                visibleDlc={visibleDlc}
                actionMessage={actionMessage}
                enablingAll={enablingAll}
                busyCount={busyDlcIds.size}
                canEnableAll={canEnableAll}
                isBusy={(item) => busyDlcIds.has(`${selectedGame.selectionKey}\\0${String(item.appId)}`)}
                t={t}
                onFilterChange={setDlcFilter}
                onSortChange={setDlcSort}
                onEnableAll={() => void enableAllDlc()}
                onOpenStorePage={(appId) => void goToStorePage(appId)}
                onUpdateDlc={(item, enabled) => void updateDlc(item, enabled)}
              />
            </>
          ) : (
            <div className="welcome-state">{t('scan.selectGame')}</div>
          )}
        </div>
      </main>

      <GameEditorDialog
        dialogRef={dialogRef}
        game={editingGame}
        name={editorName}
        path={editorPath}
        runtime={editorRuntime}
        integration={editorIntegration}
        steamAppId={editorAppId}
        steamQuery={steamQuery}
        steamResults={steamResults}
        steamSearchMessage={steamSearchMessage}
        busy={editorBusy}
        error={editorError}
        t={t}
        onClose={closeEditor}
        onSubmit={(event) => void handleSaveGame(event)}
        onNameChange={setEditorName}
        onPathChange={setEditorPath}
        onRuntimeChange={(next) => {
          setEditorRuntime(next);
          if (next === 'proton') setEditorIntegration('smoke');
        }}
        onIntegrationChange={setEditorIntegration}
        onBrowse={() => void browseEditorPath()}
        onSteamQueryChange={handleSteamSearchInput}
        onChooseSteamResult={chooseSteamSearchResult}
        onUnlinkSteam={() => { setEditorAppId(undefined); setSteamQuery(''); }}
      />
    </div>
  );
}

function RefreshIcon() {
  return <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M16.4 8A6.6 6.6 0 0 0 4.6 5.3L3 7m0 0V3.8M3 7h3.2M3.6 12a6.6 6.6 0 0 0 11.8 2.7L17 13m0 0v3.2m0-3.2h-3.2" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" /></svg>;
}

function LibraryIcon() {
  return <svg viewBox="0 0 32 32" fill="none" aria-hidden="true"><path d="M5 8.5h22M7 8.5v16h18v-16M11 12h10M11 16h10M11 20h6" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" /></svg>;
}

export default App;
