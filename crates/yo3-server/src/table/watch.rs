//! Spectators: a duel seen from seat 0's side, with both sides' hidden cards hidden.
use std::time::Instant;

use serde_json::Value as Json;
use yo3_proto::Message;

use super::Table;
use crate::duel::{CLIENT, CPU, FIRST, SECOND, command, piles, setup};
use crate::front::Outbox;
use crate::translate::Translator;
use crate::wire::cmd;

/// A client watching the duel, with its own view once the duel opened, and what it is to be sent.
pub(super) struct Spectator {
    outbox: Outbox,
    view: Option<Translator>,
    pub out: Vec<Message>,
}

impl Spectator {
    /// What the engine did, `creating` while a debug duel's command runs.
    pub fn show(&mut self, messages: &[Json], creating: bool) {
        let Some(t) = self.view.as_mut() else { return };
        t.creating(creating);
        self.out.extend(t.events(messages));
    }

    /// Sends what is due; false once the connection is gone.
    pub fn flush(&mut self) -> bool {
        std::mem::take(&mut self.out).into_iter().all(|m| self.outbox.send(m).is_ok())
    }
}

impl Table {
    /// A spectator joins (0x1838 on the duel connection): if the duel is on it gets seat 0's opening and the duel so far,
    /// replayed through its own view, and the clocks.
    pub fn watch(&mut self, outbox: Outbox) {
        let mut spectator = Spectator { outbox, view: None, out: vec![] };
        if self.engine.is_some() {
            let (mut view, opening) = self.spectator_opening();
            spectator.out = opening;
            spectator.out.extend(view.events(&self.history));
            if let Some(c) = &self.clocks { spectator.out.push(c.message(0, Instant::now())); }
            spectator.view = Some(view);
        }
        self.spectators.push(spectator);
        self.flush();
    }

    /// The duel opens for those who already watch.
    pub(super) fn open_for_spectators(&mut self) {
        for i in 0..self.spectators.len() {
            let (view, opening) = self.spectator_opening();
            self.spectators[i].view = Some(view);
            self.spectators[i].out.extend(opening);
        }
    }

    /// Seat 0's opening for a spectator: its janken and turn order (which take the pre-duel screen to the field; 1502 {0}:
    /// no choice to make), then the setup, card table, duel start and LP.
    fn spectator_opening(&self) -> (Translator, Vec<Message>) {
        let (mine, theirs) = (&self.seats[0].dealt, &self.seats[2].dealt);
        let order = if self.first == 0 { CLIENT } else { CPU };
        let view = self.world.card_view();
        let (mut translator, mut table) = Translator::spectating(order, [&mine.main, &theirs.main], view.cards);
        translator.tokens(self.world.token_rows.clone());
        translator.tuners(view.tuners);
        table.extend(translator.extra_decks([&mine.extra, &theirs.extra]));
        let [result, their_hand, my_hand] = self.janken;
        let mut out = vec![
            command(cmd::JANKEN_BEGIN, [0; 4]),
            command(cmd::JANKEN_RESOLVE, [result, their_hand, my_hand, 0]),
            command(cmd::FIRST_BEGIN, [0; 4]),
            command(cmd::FIRST_RESOLVE, [if self.first == 0 { FIRST } else { SECOND }, 0, 0, 0]),
            setup(order, mine, theirs),
        ];
        out.extend(table);
        out.extend(translator.opening(self.lp));
        out.extend(piles());
        (translator, out)
    }

    pub(super) fn tell_spectators(&mut self, message: &Message) {
        for w in &mut self.spectators { w.out.push(message.clone()); }
    }
}
