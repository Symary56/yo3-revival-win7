/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsEntry } from './newsEntry';

export type NewsChange = {
  entries: NewsEntry[];
  kind: 'news';
} | {
  kind: 'maintenance_planned';
  /** @nullable */
  message?: string | null;
  starts_at: string;
} | {
  kind: 'maintenance_off';
} | {
  kind: 'maintenance_message';
  message: string;
};
