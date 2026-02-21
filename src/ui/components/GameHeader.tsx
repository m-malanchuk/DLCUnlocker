import type { GameRecord, Integration, RuntimeMode } from '../api';
import type { Translator } from './types';
import StatusTag from './StatusTag';
import styles from './GameHeader.module.css';

interface GameHeaderProps {
  game: GameRecord;
  name: string;
  appId?: string;
  installPath: string;
  runtime: RuntimeMode;
  runtimeLabel: string;
  integration: Integration;
  integrationLabel: string;
  t: Translator;
  onOpenStorePage: (appId: string) => void;
  onLinkSteam: () => void;
  onEdit: () => void;
}

export default function GameHeader({
  game,
  name,
  appId,
  installPath,
  runtime,
  runtimeLabel,
  integration,
  integrationLabel,
  t,
  onOpenStorePage,
  onLinkSteam,
  onEdit,
}: GameHeaderProps) {
  return (
    <section className={styles.gameHeader} aria-labelledby="game-title">
      <div className={styles.gameHeadingCopy}>
        <div className={styles.titleLine}>
          {appId ? (
            <button className={styles.gameTitleLink} type="button" onClick={() => onOpenStorePage(appId)}>
              <h1 id="game-title">{name}</h1>
              <ExternalIcon />
            </button>
          ) : <h1 id="game-title">{name}</h1>}
        </div>
        <div className={styles.identityLine}>
          <p className={styles.appIdLine}>{appId ? <span>AppID {appId}</span> : <span>{t('game.appIdMissing')}</span>}</p>
          {game.source === 'local' && (
            <button className={styles.steamLinkButton} type="button" onClick={onLinkSteam}>
              {appId ? t('game.changeSteamLink') : t('game.linkSteam')}
            </button>
          )}
        </div>
        <p className={styles.gameLocation} title={installPath}>{installPath}</p>
      </div>
      <div className={styles.gameHeaderMeta}>
        <div className={styles.gameTags} aria-label={t('game.tagsLabel')}>
          <StatusTag tone={runtime}>{runtimeLabel}</StatusTag>
          <StatusTag tone="source">{game.source === 'steam' ? t('game.sourceSteam') : t('game.sourceNonSteam')}</StatusTag>
          <StatusTag tone={integration}>{integrationLabel}</StatusTag>
        </div>
        <button className="icon-button" type="button" onClick={onEdit} aria-label={t('game.editCard')}>
          <EditIcon />
        </button>
      </div>
    </section>
  );
}

function EditIcon() {
  return <svg viewBox="0 0 20 20" fill="none" aria-hidden="true"><path d="m12.8 4.2 3 3M4 16l3.5-.7 8.7-8.7a1.4 1.4 0 0 0-2-2l-8.7 8.7L4 16Z" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>;
}

function ExternalIcon() {
  return <svg className={styles.externalIcon} viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M8.8 3H13v4.2M12.8 3.2 7 9M12 8.5v3.2a1 1 0 0 1-1 1H4.3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3.2" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" strokeLinejoin="round" /></svg>;
}
