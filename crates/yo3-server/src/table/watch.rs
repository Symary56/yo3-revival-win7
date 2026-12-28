//! Spectators: a duel seen from one team's side ([`Table::watched`]), with both sides' hidden cards hidden.
use std::time::Instant;

use serde_json::Value as Json;
use yo3_proto::Message;

use super::{Table, TagSeat};
use crate::duel::{CLIENT, CPU, FIRST, SECOND, command, janken_of, piles, setup};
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

    /// The monsters a duelist can attack with, as the other duelists see them.
    pub fn show_attackers(&mut self, prompt: &Json, computer: bool) {
        self.out.extend(self.view.as_ref().and_then(|t| t.attackers(prompt, computer)));
    }

    /// Sends what is due; false once the connection is gone.
    pub fn flush(&mut self) -> bool {
        std::mem::take(&mut self.out).into_iter().all(|m| self.outbox.send(m).is_ok())
    }
}

impl Table {
    /// The team whose side spectators see: team 0, or the other when the computer leads it. A client's own side is always a
    /// person's, as in every duel it plays, and has no portrait of a character's to show there.
    pub(super) fn watched(&self) -> usize {
        usize::from(self.plan.seats[0].player().is_none())
    }

    /// The two duelists a spectator comes to watch, their own side's first, once everybody sat.
    pub fn duelists_to_watch(&self) -> Option<[TagSeat; 2]> {
        let t = self.watched();
        (!self.awaits_someone()).then(|| [t, 1 - t].map(|t| self.plan.seats[t * 2].clone()))
    }

    /// A spectator joins (0x1838 on the duel connection): if the duel is on it gets the opening and the duel so far,
    /// replayed through its own view, and the clocks.
    pub fn watch(&mut self, outbox: Outbox) {
        let mut spectator = Spectator { outbox, view: None, out: vec![] };
        if self.engine.is_some() {
            let (mut view, opening) = self.spectator_opening();
            spectator.out = opening;
            spectator.out.extend(view.events(&self.history));
            if let Some(c) = &self.clocks { spectator.out.push(c.message(self.watched(), Instant::now())); }
            spectator.view = Some(view);
            if let Some((_, asked)) = &self.waiting_on { spectator.show_attackers(asked, false); }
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

    /// The watched side's opening for a spectator: its janken and turn order (which take the pre-duel screen to the field; 1502 {0}:
    /// no choice to make), then the setup, card table, duel start and LP.
    fn spectator_opening(&self) -> (Translator, Vec<Message>) {
        let own = self.watched();
        let (playing, tag) = self.sides([own * 2, (1 - own) * 2]);
        let [mine, theirs] = playing.map(|p| &self.seats[p].dealt);
        let order = if self.first == own { CLIENT } else { CPU };
        let view = self.world.card_view();
        let (mut translator, mut table) = Translator::spectating(order, [&mine.main, &theirs.main], view.cards);
        translator.tokens(self.world.token_rows.clone());
        translator.tuners(view.tuners);
        table.extend(translator.extra_decks([&mine.extra, &theirs.extra]));
        if let Some(sides) = &tag { translator.tag_sides(sides); }
        let [result, their_hand, my_hand] = janken_of(self.janken, own == 0);
        let mut out = vec![
            command(cmd::JANKEN_BEGIN, [0; 4]),
            command(cmd::JANKEN_RESOLVE, [result, their_hand, my_hand, 0]),
            command(cmd::FIRST_BEGIN, [0; 4]),
            command(cmd::FIRST_RESOLVE, [if self.first == own { FIRST } else { SECOND }, 0, 0, 0]),
            setup(order, mine, theirs),
        ];
        out.extend(table);
        out.extend(translator.opening_each(self.lps([own, 1 - own])));
        out.extend(piles());
        out.extend(translator.tag_opening());
        (translator, out)
    }

    pub(super) fn tell_spectators(&mut self, message: &Message) {
        for w in &mut self.spectators { w.out.push(message.clone()); }
    }
}
