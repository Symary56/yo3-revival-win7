/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsChange } from './newsChange';

export interface NewsHistoryEntry {
  actor: string;
  at: string;
  change: NewsChange;
  /** Decimal SQLite row ID. Never convert this to a JavaScript number. */
  id: string;
}
