import { useState, type DragEvent, type FormEventHandler, type RefObject } from 'react';
import type { GameDirectory, GameRecord, RuntimeMode } from '../api';
import { LOCALES, type Locale } from '../i18n';
import { THEMES, type Theme, type Translator } from './types';
import styles from './Sidebar.module.css';

interface SidebarProps {
  t: Translator;
  locale: Locale;
  theme: Theme;
  onThemeChange: (theme: Theme) => void;
  onLocaleChange: (locale: Locale) => void;
  search: string;
  onSearchChange: (value: string) => void;
  searchInputRef: RefObject<HTMLInputElement | null>;
  libraryLoading: boolean;
  filteredGames: GameRecord[];
  selectedGame?: GameRecord;
  directories: GameDirectory[];
  expandedFolders: Record<string, boolean>;
  onToggleFolder: (folderKey: string) => void;
  showNewFolder: boolean;
  onToggleNewFolder: () => void;
  onCancelNewFolder: () => void;
  newFolderName: string;
  onNewFolderNameChange: (value: string) => void;
  folderBusy: boolean;
  onCreateFolder: FormEventHandler<HTMLFormElement>;
  runtimeForGame: (game: GameRecord) => RuntimeMode;
  onSelectGame: (game: GameRecord) => void;
  onDropGame: (selectionKey: string, directoryId?: string) => void;
  onSelectSteamRoot: () => void;
  onAddLocalGame: () => void;
}

function classNames(...names: Array<string | false | undefined>) {
  return names.filter(Boolean).join(' ');
}

export default function Sidebar({
  t,
  locale,
  theme,
  onThemeChange,
  onLocaleChange,
  search,
  onSearchChange,
  searchInputRef,
  libraryLoading,
  filteredGames,
  selectedGame,
  directories,
  expandedFolders,
  onToggleFolder,
  showNewFolder,
  onToggleNewFolder,
  onCancelNewFolder,
  newFolderName,
  onNewFolderNameChange,
  folderBusy,
  onCreateFolder,
  runtimeForGame,
  onSelectGame,
  onDropGame,
  onSelectSteamRoot,
  onAddLocalGame,
}: SidebarProps) {
  const [draggedGameKey, setDraggedGameKey] = useState<string>();
  const [dropTargetId, setDropTargetId] = useState<string>();

  const renderGameItems = (items: GameRecord[]) => items.map((game) => (
    <button
      className={classNames(
        styles.gameItem,
        game.selectionKey === selectedGame?.selectionKey && styles.gameSelected,
        draggedGameKey === game.selectionKey && styles.gameDragging,
      )}
      key={game.selectionKey}
      type="button"
      draggable
      aria-current={game.selectionKey === selectedGame?.selectionKey ? 'true' : undefined}
      onClick={() => onSelectGame(game)}
      onDragStart={(event) => {
        event.dataTransfer.setData('text/plain', game.selectionKey);
        event.dataTransfer.effectAllowed = 'move';
        setDraggedGameKey(game.selectionKey);
      }}
      onDragEnd={() => {
        setDraggedGameKey(undefined);
        setDropTargetId(undefined);
      }}
    >
      <span className={styles.gameItemIcon} aria-hidden="true">{game.name.trim().slice(0, 1).toLocaleUpperCase(locale)}</span>
      <span className={styles.gameItemCopy}>
        <span className={styles.gameItemName}>{game.name}</span>
        <span className={styles.gameItemPath}>{game.installPath}</span>
      </span>
      <span className={styles.gameItemArrow} aria-hidden="true">›</span>
    </button>
  ));

  const renderFolder = (
    folderKey: string,
    label: string,
    items: GameRecord[],
    directoryId?: string,
    acceptsDrop = false,
  ) => {
    const expanded = Boolean(expandedFolders[folderKey]);
    return (
      <section
        className={classNames(styles.sidebarFolder, acceptsDrop && dropTargetId === folderKey && styles.dropTarget)}
        key={folderKey}
        onDragOver={acceptsDrop ? (event) => {
          event.preventDefault();
          event.dataTransfer.dropEffect = 'move';
          setDropTargetId(folderKey);
        } : undefined}
        onDragLeave={acceptsDrop ? (event) => {
          if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDropTargetId(undefined);
        } : undefined}
        onDrop={acceptsDrop ? (event: DragEvent<HTMLElement>) => {
          event.preventDefault();
          setDropTargetId(undefined);
          const selectionKey = event.dataTransfer.getData('text/plain');
          if (selectionKey && directoryId && !folderBusy) onDropGame(selectionKey, directoryId);
        } : undefined}
      >
        <button className={styles.sidebarFolderHeading} type="button" aria-expanded={expanded} onClick={() => onToggleFolder(folderKey)}>
          <span className={classNames(styles.folderChevron, expanded && styles.expanded)} aria-hidden="true">›</span>
          <span className={styles.sidebarFolderName}>{label}</span>
          {folderKey !== 'all' && <span className={styles.countPill}>{items.length}</span>}
        </button>
        {expanded && (
          <div className={styles.sidebarFolderItems}>
            {items.length ? renderGameItems(items) : <p className={styles.listEmpty}>{t('sidebar.noMatches')}</p>}
          </div>
        )}
      </section>
    );
  };

  return (
    <aside className={styles.sidebar} aria-label={t('sidebar.library')}>
      <div className={styles.sidebarTopbar}>
        <label className={styles.searchBox}>
          <SearchIcon />
          <input
            ref={searchInputRef}
            type="search"
            value={search}
            onChange={(event) => onSearchChange(event.target.value)}
            placeholder={t('sidebar.search')}
            aria-label={t('sidebar.search')}
          />
          <kbd>/</kbd>
        </label>
      </div>
      <div className={styles.libraryTools}>
        <div className={styles.libraryHeading}>
          <span>{t('sidebar.games')}</span>
          <div className={styles.libraryHeadingActions}>
            <button
              className={styles.folderAddButton}
              type="button"
              title={t('sidebar.newFolder')}
              aria-label={t('sidebar.newFolder')}
              onClick={onToggleNewFolder}
            >
              <PlusIcon />
            </button>
          </div>
        </div>
      </div>

      <nav className={styles.gameList} aria-label={t('sidebar.installedGames')} aria-busy={libraryLoading}>
        {libraryLoading && filteredGames.length === 0 ? (
          <GameSkeletons />
        ) : (
          <>
            {showNewFolder && (
              <form className={styles.newFolderForm} onSubmit={onCreateFolder}>
                <input
                  autoFocus
                  value={newFolderName}
                  onChange={(event) => onNewFolderNameChange(event.target.value)}
                  placeholder={t('common.name')}
                  aria-label={t('common.name')}
                  maxLength={60}
                  required
                />
                <button type="submit" disabled={folderBusy || !newFolderName.trim()} aria-label={t('common.save')} title={t('common.save')}>✓</button>
                <button type="button" disabled={folderBusy} aria-label={t('common.cancel')} title={t('common.cancel')} onClick={onCancelNewFolder}>×</button>
              </form>
            )}
            {renderFolder('all', t('sidebar.allGames'), filteredGames, undefined, true)}
            {renderFolder('linux', t('sidebar.linux'), filteredGames.filter((game) => runtimeForGame(game) === 'native'))}
            {renderFolder('proton', t('sidebar.protonFolder'), filteredGames.filter((game) => runtimeForGame(game) === 'proton'))}
            {directories.map((directory) => renderFolder(
              'custom:' + directory.id,
              directory.name,
              filteredGames.filter((game) => directory.gameKeys.includes(game.selectionKey)),
              directory.id,
              true,
            ))}
          </>
        )}
      </nav>

      <div className={styles.sidebarFooter}>
        <button className={styles.sidebarAction} type="button" onClick={onSelectSteamRoot}>
          <PlusIcon />
          {t('sidebar.chooseSteam')}
        </button>
        <button className={styles.sidebarAction} type="button" onClick={onAddLocalGame}>
          <PlusIcon />
          {t('sidebar.addLocal')}
        </button>
        <div className={styles.appearanceSettings}>
          <div className={styles.themePicker}>
            <span className={styles.themeSwatch} aria-hidden="true"><PaletteIcon /></span>
            <span>{t('settings.theme')}</span>
            <div className={classNames(styles.appearanceChoices, styles.themeChoices)} role="group" aria-label={t('settings.theme')}>
              {THEMES.map((item) => (
                <button
                  key={item.value}
                  className={classNames(styles.appearanceChoice, styles.themeChoice)}
                  type="button"
                  title={t(item.labelKey)}
                  aria-label={t(item.labelKey)}
                  aria-pressed={theme === item.value}
                  style={{ backgroundColor: item.color }}
                  onClick={() => onThemeChange(item.value)}
                />
              ))}
            </div>
          </div>
          <div className={styles.languagePicker}>
            <span className={styles.languageSymbol} aria-hidden="true">文</span>
            <span>{t('settings.language')}</span>
            <div className={classNames(styles.appearanceChoices, styles.languageChoices)} role="group" aria-label={t('settings.language')}>
              {LOCALES.map((item) => {
                const shortCode = item.value.slice(0, 2).toUpperCase();
                return (
                  <button
                    key={item.value}
                    className={classNames(styles.appearanceChoice, styles.languageChoice, locale === item.value && styles.languageSelected)}
                    type="button"
                    title={item.label}
                    aria-label={item.label}
                    aria-pressed={locale === item.value}
                    onClick={() => onLocaleChange(item.value)}
                  >
                    {shortCode}
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      </div>
    </aside>
  );
}

function GameSkeletons() {
  return <div className={styles.gameSkeletons} aria-hidden="true">{Array.from({ length: 5 }, (_, index) => <span className={styles.gameSkeleton} key={index} />)}</div>;
}

function SearchIcon() {
  return <svg className={styles.searchIcon} viewBox="0 0 20 20" fill="none" aria-hidden="true"><circle cx="8.5" cy="8.5" r="5.6" stroke="currentColor" strokeWidth="1.6" /><path d="m12.8 12.8 4 4" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
}

function PlusIcon() {
  return <svg className={styles.actionIcon} viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M10 4v12M4 10h12" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" /></svg>;
}

function PaletteIcon() {
  return <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="M10 2.8a7.2 7.2 0 1 0 0 14.4h1.2a1.8 1.8 0 0 0 1.4-2.9c-.5-.7-.1-1.7.8-1.7h.7A3.1 3.1 0 0 0 17.2 9a7.2 7.2 0 0 0-7.2-6.2Z" stroke="currentColor" strokeWidth="1.4" /><circle cx="6.4" cy="9" r=".9" fill="currentColor" /><circle cx="9.2" cy="6.2" r=".9" fill="currentColor" /><circle cx="12.9" cy="6.8" r=".9" fill="currentColor" /></svg>;
}
