/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsEntry } from './newsEntry';

export interface NewsPreviewRequest {
  /** @maxItems 10 */
  entries: NewsEntry[];
}
