import type { DlcRecord, Integration } from './api';

export function integrationName(integration: Integration): string {
  return integration === 'smoke' ? 'Smoke' : 'CreamAPI';
}

export function isDlcNotActivated(item: DlcRecord): boolean {
  return !item.integrationEnabled;
}

export function statusRank(item: DlcRecord): number {
  if (item.steamInstalled && item.integrationEnabled) return 0;
  if (item.steamInstalled) return 1;
  if (item.integrationEnabled) return 2;
  return 3;
}
