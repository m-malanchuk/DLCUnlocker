import type { DlcRecord, GameDetails, Integration } from '../api';
import { integrationName, isDlcNotActivated } from '../dlcUtils';
import type { DlcCounts, DlcFilter, DlcSort, Translator } from './types';
import StatusTag from './StatusTag';
import styles from './DlcPanel.module.css';

interface DlcPanelProps {
  details?: GameDetails;
  detailsLoading: boolean;
  integration: Integration;
  backendLabel: string;
  counts: DlcCounts;
  filter: DlcFilter;
  sort: DlcSort;
  visibleDlc: DlcRecord[];
  actionMessage: string;
  enablingAll: boolean;
  busyCount: number;
  canEnableAll: boolean;
  isBusy: (item: DlcRecord) => boolean;
  t: Translator;
  onFilterChange: (filter: DlcFilter) => void;
  onSortChange: (sort: DlcSort) => void;
  onEnableAll: () => void;
  onOpenStorePage: (appId: string | number) => void;
  onUpdateDlc: (item: DlcRecord, enabled: boolean) => void;
}

export default function DlcPanel({
  details,
  detailsLoading,
  integration,
  backendLabel,
  counts,
  filter,
  sort,
  visibleDlc,
  actionMessage,
  enablingAll,
  busyCount,
  canEnableAll,
  isBusy,
  t,
  onFilterChange,
  onSortChange,
  onEnableAll,
  onOpenStorePage,
  onUpdateDlc,
}: DlcPanelProps) {
  return (
    <section className={styles.contentSection} aria-labelledby="dlc-heading">
      <div className={styles.sectionHeading}>
        <div className={styles.sectionTitleBlock}>
          <div className={styles.sectionTitleLine}>
            <h2 id="dlc-heading">{t('dlc.title')}</h2>
            <span className={styles.sectionTotal} aria-label={t('dlc.count', { count: counts.total })}>{counts.total}</span>
          </div>
          <div className={styles.statusCounts} aria-label={t('dlc.statusSummary')}>
            <StatusTag tone="official" className={styles.countTag}>{t('dlc.official')} <b>{counts.official}</b></StatusTag>
            <StatusTag tone={integration} className={styles.countTag}>{backendLabel} <b>{counts.integration}</b></StatusTag>
            <StatusTag tone="inactive" className={styles.countTag}>{t('dlc.notActivated')} <b>{counts.inactive}</b></StatusTag>
          </div>
        </div>
        <div className={styles.sectionActions}>
          <label className="compact-select">
            <span className="visually-hidden">{t('dlc.filterLabel')}</span>
            <select value={filter} onChange={(event) => onFilterChange(event.target.value as DlcFilter)} aria-label={t('dlc.filterLabel')}>
              <option value="all">{t('dlc.filterAll')}</option>
              <option value="official">{t('dlc.filterOfficial')}</option>
              <option value="integration">{backendLabel}</option>
              <option value="inactive">{t('dlc.filterInactive')}</option>
            </select>
          </label>
          <label className="compact-select sort-select">
            <span className="visually-hidden">{t('dlc.sortLabel')}</span>
            <select value={sort} onChange={(event) => onSortChange(event.target.value as DlcSort)} aria-label={t('dlc.sortLabel')}>
              <option value="name">{t('dlc.sortName')}</option>
              <option value="status">{t('dlc.sortStatus')}</option>
            </select>
          </label>
          <button className="primary-button bulk-button" type="button" onClick={onEnableAll} disabled={!canEnableAll || enablingAll || detailsLoading}>
            {enablingAll ? t('dlc.enablingAll') : t('dlc.enableAll')}
          </button>
        </div>
      </div>

      {actionMessage && <div className={styles.inlineMessage} role="status">{actionMessage}</div>}

      {detailsLoading ? <DlcSkeletons /> : details?.catalogUnavailable ? (
        <div className={styles.dlcEmpty}>{t('dlc.catalogUnavailable')}</div>
      ) : !details?.appId ? (
        <div className={styles.dlcEmpty}>{t('dlc.linkRequired')}</div>
      ) : !details.dlc.length ? (
        <div className={styles.dlcEmpty}>{t('dlc.none')}</div>
      ) : visibleDlc.length ? (
        <div className={styles.dlcList} aria-busy={busyCount > 0 || enablingAll}>
          {visibleDlc.map((item) => {
            const busy = isBusy(item) || enablingAll;
            const supported = ['native', 'proton'].includes(details.mode);
            const disableToggle = busy || !supported
              || (details.integration === 'creamlinux' && item.steamInstalled && !item.integrationEnabled);
            return (
              <article className={styles.dlcRow} key={String(item.appId)}>
                <div className={styles.dlcCopy}>
                  <button className={styles.dlcTitleLink} type="button" onClick={() => onOpenStorePage(item.appId)}>
                    {item.nameAvailable === false ? t('dlc.nameUnavailable') : item.name}
                    <ExternalIcon />
                  </button>
                  <span className={styles.dlcAppId}>AppID {item.appId}</span>
                </div>
                <div className={styles.dlcTags} aria-label={t('dlc.statusFor', { name: item.name })}>
                  {item.steamInstalled && <StatusTag tone="official" size="small">{t('dlc.official')}</StatusTag>}
                  {item.integrationEnabled && <StatusTag tone={details.integration} size="small">{integrationName(details.integration)}</StatusTag>}
                  {isDlcNotActivated(item) && <StatusTag tone="inactive" size="small">{t('dlc.notActivated')}</StatusTag>}
                </div>
                <label className={`${styles.dlcToggle}${disableToggle ? ` ${styles.isDisabled}` : ''}`}>
                  <input
                    type="checkbox"
                    checked={item.integrationEnabled}
                    disabled={disableToggle}
                    aria-label={t(item.integrationEnabled ? 'dlc.disableIntegration' : 'dlc.enableIntegration', { provider: integrationName(details.integration), name: item.name })}
                    onChange={(event) => onUpdateDlc(item, event.target.checked)}
                  />
                  <span className={styles.toggleTrack} aria-hidden="true"><span /></span>
                  <span className={styles.toggleLabel}>{busy ? t('dlc.saving') : item.integrationEnabled ? t('dlc.enabled') : t('dlc.disabled')}</span>
                </label>
              </article>
            );
          })}
        </div>
      ) : (
        <div className={styles.dlcEmpty}>{t('dlc.noFilteredItems')}</div>
      )}

      {details?.catalogIsStale && <p className={styles.cacheNote}>{t('dlc.cachedData')}</p>}
    </section>
  );
}

function ExternalIcon() {
  return <svg className={styles.externalIcon} viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M8.8 3H13v4.2M12.8 3.2 7 9M12 8.5v3.2a1 1 0 0 1-1 1H4.3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3.2" stroke="currentColor" strokeWidth="1.35" strokeLinecap="round" strokeLinejoin="round" /></svg>;
}

function DlcSkeletons() {
  return <div className={styles.dlcSkeletons} aria-busy="true">{Array.from({ length: 4 }, (_, index) => <div className={styles.dlcSkeleton} key={index}><span /><span /><span /></div>)}</div>;
}
