/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */
import type { NewsMark } from './newsMark';

/**
 * A piece of an entry's Markdown, in order: `open` and `link` last until their `close`.
 */
export type NewsPiece = {
  kind: 'open';
  mark: NewsMark;
} | {
  kind: 'close';
} | {
  kind: 'link';
  url: string;
} | {
  kind: 'text';
  text: string;
} | {
  kind: 'code';
  text: string;
} | {
  kind: 'block';
  text: string;
} | {
  amounts: string;
  button: string;
  kind: 'progress';
  label: string;
  /** @nullable */
  link?: string | null;
  percent: number;
} | {
  kind: 'break';
} | {
  kind: 'rule';
};
