/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsPiece } from './newsPiece';

/**
 * One entry as each place shows it. The launcher writes a title as it is; the game's list takes both as plain words.
 */
export interface NewsPreviewEntry {
  body: NewsPiece[];
  game_body: string;
  game_title: string;
  title: string;
}
