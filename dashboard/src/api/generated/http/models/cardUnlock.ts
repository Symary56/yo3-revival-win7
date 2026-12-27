/**
 * Generated from Rust endpoints by Orval. DO NOT EDIT.
 * Regenerate: npm run api:generate
 */

/**
 * Unlock all cards as the dashboard shows it before asking (#141).
 */
export interface CardUnlock {
  /**
     * Every card artwork a player can own.
     * @minimum 0
     * @maximum 4294967295
     */
  cards: number;
  /**
     * Those an unlock would give: all of them the first time, then only the ones an update added since.
     * @minimum 0
     * @maximum 4294967295
     */
  new: number;
  /**
     * @minimum 0
     * @maximum 4294967295
     */
  players: number;
  /** The cards were unlocked before: new players start with them. */
  unlocked: boolean;
}
