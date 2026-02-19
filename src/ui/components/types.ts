import type { MessageKey } from '../i18n';

export type Theme = 'graphite' | 'light' | 'midnight' | 'nord' | 'plum' | 'sand';
export type Translator = (key: MessageKey, values?: Readonly<Record<string, string | number>>) => string;
export type DlcFilter = 'all' | 'official' | 'integration' | 'inactive';
export type DlcSort = 'name' | 'status';
export type DlcCounts = { total: number; official: number; integration: number; inactive: number };
export const THEMES: { value: Theme; labelKey: MessageKey; color: string }[] = [
  { value: 'graphite', labelKey: 'theme.graphite', color: '#59627a' },
  { value: 'light', labelKey: 'theme.light', color: '#e5e8ef' },
  { value: 'midnight', labelKey: 'theme.midnight', color: '#304d72' },
  { value: 'nord', labelKey: 'theme.nord', color: '#83aab2' },
  { value: 'plum', labelKey: 'theme.plum', color: '#84658f' },
  { value: 'sand', labelKey: 'theme.sand', color: '#c4a070' },
];
