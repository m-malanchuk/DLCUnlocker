import type { ReactNode } from 'react';
import type { Integration, RuntimeMode } from '../api';
import styles from './StatusTag.module.css';

export type StatusTagTone = RuntimeMode | Integration | 'source' | 'official' | 'inactive';

interface StatusTagProps {
  tone: StatusTagTone;
  size?: 'normal' | 'small';
  className?: string;
  children: ReactNode;
}

export default function StatusTag({ tone, size = 'normal', className, children }: StatusTagProps) {
  return <span className={[styles.tag, styles[tone], size === 'small' && styles.small, className].filter(Boolean).join(' ')}>{children}</span>;
}
