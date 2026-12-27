/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */

export interface CardUnlockResult {
  /**
     * The copies given to all of them together.
     * @minimum 0
     */
  added: number;
  message: string;
  /**
     * The players who got cards.
     * @minimum 0
     * @maximum 4294967295
     */
  players: number;
  request_id: string;
}
