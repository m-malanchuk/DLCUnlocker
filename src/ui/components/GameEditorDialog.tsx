import type { FormEventHandler, RefObject } from 'react';
import type { GameRecord, Integration, RuntimeMode, SteamSearchResult } from '../api';
import type { Translator } from './types';
import styles from './GameEditorDialog.module.css';

type EditableRuntime = Exclude<RuntimeMode, 'unknown'>;

interface GameEditorDialogProps {
  dialogRef: RefObject<HTMLDialogElement | null>;
  game?: GameRecord;
  name: string;
  path: string;
  runtime: EditableRuntime;
  integration: Integration;
  steamAppId?: string;
  steamQuery: string;
  steamResults: SteamSearchResult[];
  steamSearchMessage: string;
  busy: boolean;
  error: string;
  t: Translator;
  onClose: () => void;
  onSubmit: FormEventHandler<HTMLFormElement>;
  onNameChange: (value: string) => void;
  onPathChange: (value: string) => void;
  onRuntimeChange: (value: EditableRuntime) => void;
  onIntegrationChange: (value: Integration) => void;
  onBrowse: () => void;
  onSteamQueryChange: (value: string) => void;
  onChooseSteamResult: (result: SteamSearchResult) => void;
  onUnlinkSteam: () => void;
}

export default function GameEditorDialog({
  dialogRef,
  game,
  name,
  path,
  runtime,
  integration,
  steamAppId,
  steamQuery,
  steamResults,
  steamSearchMessage,
  busy,
  error,
  t,
  onClose,
  onSubmit,
  onNameChange,
  onPathChange,
  onRuntimeChange,
  onIntegrationChange,
  onBrowse,
  onSteamQueryChange,
  onChooseSteamResult,
  onUnlinkSteam,
}: GameEditorDialogProps) {
  return (
    <dialog
      ref={dialogRef}
      className={styles.gameEditor}
      aria-label={t('editor.card')}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <form onSubmit={onSubmit}>
        <div className={styles.editorHeading}>
          <div>
            <span className={styles.editorEyebrow}>{t('editor.card')}</span>
            {game?.source === 'local' && <h2>{t('editor.localGame')}</h2>}
          </div>
          <button className="icon-button" type="button" onClick={onClose} aria-label={t('common.close')}>×</button>
        </div>

        <label className={styles.editorField}>
          <span>{t('common.name')}</span>
          <input value={name} onChange={(event) => onNameChange(event.target.value)} maxLength={160} required autoFocus />
        </label>
        <label className={styles.editorField}>
          <span>{t('editor.gameFolder')}</span>
          <span className={styles.editorPathRow}>
            <input value={path} onChange={(event) => onPathChange(event.target.value)} spellCheck={false} required />
            <button className={`secondary-button ${styles.browseButton}`} type="button" onClick={onBrowse}>{t('editor.browse')}</button>
          </span>
        </label>

        <div className={styles.editorSelectRow}>
          <label className={styles.editorField}>
            <span>{t('editor.mode')}</span>
            <select value={runtime} onChange={(event) => onRuntimeChange(event.target.value as EditableRuntime)}>
              <option value="native">{t('editor.nativeOption')}</option>
              <option value="proton">{t('editor.protonOption')}</option>
            </select>
          </label>
          <label className={styles.editorField}>
            <span>{t('editor.integration')}</span>
            <select value={runtime === 'proton' ? 'smoke' : integration} onChange={(event) => onIntegrationChange(event.target.value as Integration)} disabled={runtime === 'proton'}>
              <option value="creamlinux">CreamAPI</option>
              <option value="smoke">Smoke</option>
            </select>
          </label>
        </div>

        {game?.source === 'local' && (
          <section className={styles.steamLinkField}>
            <label className={styles.editorField} htmlFor="steam-game-search">
              <span>{t('editor.linkSteam')}</span>
              <input
                id="steam-game-search"
                type="search"
                value={steamQuery}
                onChange={(event) => onSteamQueryChange(event.target.value)}
                placeholder={t('editor.searchPlaceholder')}
                autoComplete="off"
              />
            </label>
            {steamAppId && <p className={styles.selectionNote}>{t('search.linkedAppId', { appId: steamAppId })}</p>}
            {!steamAppId && steamSearchMessage && <p className={styles.selectionNote}>{steamSearchMessage}</p>}
            {steamResults.length > 0 && (
              <div className={styles.steamResults} id="steam-game-results">
                {steamResults.map((result) => (
                  <button className={styles.steamResult} key={result.appId} type="button" onClick={() => onChooseSteamResult(result)}>
                    <span>{result.name}</span><span className={styles.steamResultId}>AppID {result.appId}</span>
                  </button>
                ))}
              </div>
            )}
            {steamAppId && <button className={styles.unlinkButton} type="button" onClick={onUnlinkSteam}>{t('editor.unlinkSteam')}</button>}
          </section>
        )}

        {error && <div className={styles.editorError} role="alert">{error}</div>}
        <div className={styles.editorActions}>
          <button className="secondary-button" type="button" onClick={onClose}>{t('common.cancel')}</button>
          <button className="primary-button" type="submit" disabled={busy}>{busy ? t('common.saving') : t('common.save')}</button>
        </div>
      </form>
    </dialog>
  );
}
