//! Debug duels (#104): an admin's `!dev` commands at a table, and the board as `--duel-field` takes it.
use super::{Table, team};

const NO_COMMANDS: &str = "This duel was started without debug commands.";
const OVER: &str = "The duel is over.";

impl Table {
    /// `seat`'s admin's commands, run now when the engine waits on that player's Main or Battle Phase choice, else at their
    /// next one. The answer is for the chat.
    pub fn dev(&mut self, seat: usize, commands: Vec<crate::devduel::Command>) -> String {
        let of_team = u64::from(self.engine_team(team(seat)));
        let Some(runner) = self.dev.iter_mut().find(|r| r.team == of_team) else { return NO_COMMANDS.into() };
        if self.engine.is_none() || self.over { return OVER.into() }
        let n = commands.len();
        runner.push(commands);
        let Some((_, prompt)) = self.waiting_on.clone().filter(|(_, p)| runner.can_run_at(p)) else {
            return format!("Queued ({} waiting): they run at your next Main or Battle Phase choice.", runner.waiting());
        };
        let Some(answer) = runner.answer(&prompt) else { return "Queued.".into() };
        self.respond(answer);
        self.flush();
        if n == 1 { "Done.".into() } else { format!("Done ({n} commands).") }
    }

    /// `!dev field` for `seat`'s player: the board's chat lines and the whole `--duel-field` line (both Decks and Extra
    /// Decks too), which also goes to the log.
    pub fn dev_field(&mut self, seat: usize) -> (Vec<String>, String) {
        let said = |line: &str| (vec![line.to_string()], String::new());
        if self.dev.is_empty() { return said(NO_COMMANDS) }
        let of_team = self.engine_team(team(seat)) as usize;
        let Some(engine) = self.engine.as_mut().filter(|_| !self.over) else { return said(OVER) };
        match engine.state() {
            Ok(state) => {
                let (lines, whole) = crate::devduel::field_lines(&state, of_team);
                tracing::info!(player = self.plan.seats[seat].player(), "[dev] field: {whole}");
                (lines, whole)
            }
            Err(e) => said(&format!("The board can't be read: {e}")),
        }
    }
}
