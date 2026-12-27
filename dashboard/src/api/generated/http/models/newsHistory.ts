/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsHistoryEntry } from './newsHistoryEntry';

export interface NewsHistory {
  checked_at: string;
  entries: NewsHistoryEntry[];
  /** @nullable */
  next_before?: string | null;
}
