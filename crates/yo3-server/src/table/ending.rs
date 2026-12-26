//! How a duel ends: won or drawn in the engine, surrendered, out of time, somebody gone, or the engine failed. Then the
//! match goes on with Card Swap and another janken, or it is over: the results, the records and the replay.
use std::time::Instant;

use super::{DISCONNECTED, NO_SHOW, SIGNED_OUT, SWAP_GRACE, SWAP_TIME, TagSeat, Table, Who, team};
use crate::duel::{ReplayTag, command, lead_janken, tag_replay_commands};
use crate::front::{Ended, Hub, MATCH_MODE, SINGLE_MODE, chat_note};
use crate::lock::Locked;
use crate::wire::{cmd, result};

/// The team that won, when team `t` got `result`; none for a draw.
pub(super) fn winner(t: usize, result: u32) -> Option<usize> {
    match result { result::WON => Some(t), result::LOST => Some(1 - t), _ => None }
}

/// What team `t` got when `won` did.
fn result_of(won: Option<usize>, t: usize) -> u32 {
    match won { Some(w) if w == t => result::WON, Some(_) => result::LOST, None => result::DRAW }
}

impl Table {
    /// A duel's end: the match's once a side has won the majority of `best_of` (the result screens), else the next duel's
    /// janken (1500; DuelResult 0x512070 sees it at the head of the queue and the match goes on), or Card Swap (1504,
    /// which DuelResult lets through the same way) for a player with a side deck. A drawn duel counts for neither.
    pub(super) fn duel_over(&mut self, won: Option<usize>) {
        self.clocks = None;
        self.waiting_on = None;
        self.played += 1;
        if let Some(t) = won { self.wins[t] += 1 }
        let needed = self.best_of / 2 + 1;
        if self.best_of <= 1 { return self.report(won) }
        if let Some(t) = self.wins.iter().position(|&w| w >= needed) { return self.report(Some(t)) }
        // A match's earlier duels count for titles too.
        for (earlier, s) in self.earlier.iter_mut().zip(&mut self.seats) {
            if let Some(t) = s.view.take() { earlier.merge(t.stats()); }
        }
        (self.hands, self.picker, self.ordered) = ([None; 2], None, false);
        for s in (0..4).filter(|&s| self.here(s)).collect::<Vec<_>>() {
            self.swapping[s] = !self.seats[s].deck.side.is_empty();
            self.out[s].push(command(if self.swapping[s] { cmd::SWAP_BETWEEN_DUELS } else { cmd::JANKEN_BEGIN }, [0; 4]));
            if self.swapping[s] { self.out[s].push(crate::clock::countdown(SWAP_TIME.as_secs() as u32)); }
        }
        // The janken's countdown starts once both seats are at the janken.
        if self.swapping.contains(&true) { self.swap_by = Some(Instant::now() + SWAP_TIME + SWAP_GRACE) } else { self.ask_hands() }
    }

    /// A seat's Card Swap is done (0xE, after the front kept the swapped deck as its match entry, 0x1F4F update_type 2):
    /// the next duel uses that deck when it holds the same cards (a swap only moves cards between the side deck and the
    /// others), and the seat's janken begins (1500).
    pub(super) fn swapped(&mut self, seat: usize) {
        if !std::mem::take(&mut self.swapping[seat]) || self.over { return }
        let entry = self.plan.seats[seat].player().and_then(|id| self.hub.locked().duel_entry(id));
        let sorted = |d: &crate::front::Deck| {
            let mut cards: Vec<u16> = d.cards().collect();
            cards.sort_unstable();
            cards
        };
        match entry.filter(|e| e.duel_id == Some(self.duel_id)) {
            Some(e) if sorted(&e.deck) == sorted(&self.seats[seat].deck) => self.seats[seat].deck = e.deck,
            _ => tracing::warn!("duel {}: seat {seat}'s swapped deck isn't its deck; kept the one it had", self.duel_id),
        }
        self.out[seat].push(command(cmd::JANKEN_BEGIN, [0; 4]));
        if !self.swapping.contains(&true) {
            self.swap_by = None;
            self.ask_hands();
        }
    }

    /// Someone surrendered (the deck menu's Surrender, confirmed): their team loses as Konami's server sent it (their LP to
    /// 0, command 2 {result, 12}), once a partner who is here surrenders too. The engine is left where it was.
    pub(super) fn surrender(&mut self, seat: usize) {
        self.seats[seat].gives_up = true;
        if self.here(seat ^ 1) && !self.seats[seat ^ 1].gives_up {
            let name = self.plan.seats[seat].name();
            let ask = format!("{name} wants to surrender. To agree, surrender too on your turn (click your Deck).");
            self.tell(seat, &chat_note("Server", "Your partner has to surrender too: the duel goes on until they do."));
            self.tell(seat ^ 1, &chat_note("Server", &ask));
            if let (Some((_, prompt)), Some(view)) = (&self.waiting_on, self.seats[seat].view.as_mut()) { self.out[seat].extend(view.play_on(prompt)); }
            return;
        }
        let loses = team(seat);
        for (s, out) in self.out.iter_mut().enumerate() {
            if let Some(t) = self.seats[s].view.as_mut() { out.extend(t.surrender_end(team(s) == loses)); }
        }
        // A spectator watches from seat 0's side.
        for m in crate::translate::surrender_commands(loses == 0) { self.tell_spectators(&m); }
        self.duel_over(Some(1 - loses));
    }

    /// Everyone's screen ends the duel, won by team `won` for a `reason` of the client's.
    fn end_screens(&mut self, won: Option<usize>, reason: u32) {
        for s in (0..4).filter(|&s| self.seats[s].who == Who::Here) {
            self.out[s].push(command(cmd::DUEL_END, [result_of(won, team(s)), reason, 0, 0]));
        }
        self.tell_spectators(&command(cmd::DUEL_END, [result_of(won, 0), reason, 0, 0]));
    }

    /// Team `t` loses the duel for a reason of the client's: out of time.
    pub(super) fn lose(&mut self, t: usize, reason: u32) {
        if self.over { return }
        self.end_screens(Some(1 - t), reason);
        self.duel_over(Some(1 - t));
    }

    /// The engine failed (it died, hung or could not start): nobody could be asked anything again, so the duel and the
    /// match end as a draw (a no-result end the client shows), counted once.
    pub(super) fn abandon(&mut self) {
        if self.over { return }
        self.engine = None;
        self.clocks = None;
        self.end_screens(None, 0);
        self.report(None);
    }

    /// The table broke (a panic) or the server stops: a draw.
    pub fn abort(&mut self) {
        self.abandon();
        self.flush();
    }

    /// The match is over, won by team `won` (none: a draw): each person's result screen on their front connection, what
    /// counts of it, and the hub's match.
    fn report(&mut self, won: Option<usize>) {
        if self.over { return }
        self.over = true;
        if let Some(v) = &self.voices { v.end(); }
        {
            let mut hub = self.hub.locked();
            if self.rules.tag_result { self.report_tag(&mut hub, won) } else { self.report_duelists(&mut hub, won) }
            if self.rules.matched { hub.end_match(self.duel_id, won.filter(|_| !self.rules.tag_result).and_then(|t| self.plan.seats[t * 2].player())); }
        }
        // After the duel's end they were sent.
        self.tell_spectators(&command(cmd::MATCH_END, [result_of(won, 0), 0, 0, 0]));
    }

    fn report_tag(&self, hub: &mut Hub, won: Option<usize>) {
        for s in (0..4).filter(|&s| self.here(s)) {
            if let Some(id) = self.plan.seats[s].player() { hub.finish_tag_duel(&self.plan, id, result_of(won, team(s)), true); }
        }
    }

    /// The two duelists across from each other, counted against each other.
    fn report_duelists(&self, hub: &mut Hub, won: Option<usize>) {
        // A debug duel whose commands were used counts for nothing unless the host says it does (#104).
        let debug = self.dev.iter().any(crate::devduel::Runner::used) && !self.world.settings.now().debug_duels_count;
        let replay = self.replay(hub);
        for s in [0, 2] {
            let Some(player_id) = self.plan.seats[s].player() else { continue };
            let (opponent, npc) = match self.plan.seats[2 - s] {
                TagSeat::Player { id, .. } => (id, false),
                TagSeat::Computer { npc, .. } => (npc, true),
                TagSeat::Nobody => (0, false),
            };
            let mut stats = self.earlier[s].clone();
            if let Some(t) = &self.seats[s].view { stats.merge(t.stats()); }
            let ended = Ended {
                player_id,
                opponent,
                npc,
                duel_id: self.duel_id,
                match_type: if self.best_of > 1 { MATCH_MODE } else { SINGLE_MODE },
                result: result_of(won, team(s)),
                replay: replay.clone(),
                stats: Some(stats),
                start_lp: self.lp,
            };
            hub.finish_duel_unless(&ended, debug.then_some(crate::front::DEBUG_DUEL));
        }
    }

    /// The last duel as a replay (`duellog::Replay`, #12): from the side of whoever went first, with that side first and
    /// every card shown. None for a duel the engine didn't play. The client fetches it through the connection DLL, which
    /// lets DuelResult (0x512070) take its dlogURL step for a duel against a character too (`tools/mod/npc-duel-log.h`).
    fn replay(&self, hub: &Hub) -> Option<crate::duellog::Replay> {
        if self.history.is_empty() || !self.ordered { return None }
        let teams = [self.first, 1 - self.first];
        // The decks in play as the duel started: a pair going second starts with its partner's.
        let decks = teams.map(|t| &self.seats[t * 2 + self.in_play_at_start(t)].dealt);
        let mut sides = teams.map(|t| {
            // Against a character the player's record is always the first kind.
            let kind = if self.rules.character { t } else { usize::from(t != self.first) };
            let person = self.plan.seats[t * 2].player().or(self.plan.seats[2 - t * 2].player()).unwrap_or(0);
            hub.side(person, &self.seats[t * 2 + self.in_play_at_start(t)].dealt, kind as u32)
        });
        for (side, t) in sides.iter_mut().zip(teams) {
            let TagSeat::Computer { npc, name } = &self.plan.seats[t * 2] else { continue };
            (side.player_id, side.name) = (*npc, name.clone());
            (side.level, side.title, side.record, side.avatar, side.speeches) = (0, 0, [0; 3], vec![], vec![]);
            // A character plays with the default card backs. Its flag is the NPC mark (duellog::NPC_MARK): the client's
            // replay never says which side is an NPC, and the connection DLL makes this one an NPC by it (its faces and
            // cut-ins).
            (side.protector, side.country) = (0, crate::duellog::NPC_MARK.into());
            // A tag duel's partners, the player's and the NPC's, in the NPC's record (its wins and losses, 0 otherwise):
            // the DLL makes their cut-in models with the duel's, as in the duel itself (a model made later never finishes a
            // motion).
            if self.plan.is_tag() {
                let id = |s: usize| match self.plan.seats[s] { TagSeat::Computer { npc, .. } => npc, _ => 0 };
                side.record = [id((1 - t) * 2 + 1), id(t * 2 + 1), 0];
            }
        }
        let tag = self.plan.is_tag().then(|| {
            let waiting = |t: usize| &self.seats[t * 2 + 1 - self.in_play_at_start(t)].dealt;
            let name = |s: usize| self.plan.seats[s].name().to_string();
            ReplayTag {
                partners: teams.map(|t| (waiting(t).main.clone(), waiting(t).extra.clone())),
                faces: Some(teams.map(|t| (name(t * 2), name(t * 2 + 1), self.face(t * 2 + 1)))),
            }
        });
        let janken = lead_janken(self.janken, self.first == 0);
        let commands = tag_replay_commands(&self.world, decks, tag.as_ref(), janken, self.lp, &self.history);
        Some(crate::duellog::Replay { sides, commands })
    }

    /// Each team's role in play as the duel started.
    fn in_play_at_start(&self, t: usize) -> usize {
        usize::from(t != self.first && self.plan.seats[t * 2 + 1] != TagSeat::Nobody)
    }

    /// The hub ended this duel before it began (someone's deck was refused, and everyone was sent back to the map):
    /// nothing is left to do for whoever is still connected.
    pub(super) fn called_off(&mut self) -> bool {
        if self.rules.matched && !self.over && !self.ordered && self.played == 0 && self.hub.locked().ended(self.duel_id) { self.over = true }
        self.over
    }

    /// People whose duel connection never came: the computer sits down for them, or the one waiting is sent back and the
    /// match ends (an event's round goes on with the one who came).
    pub(super) fn no_shows(&mut self, now: Instant) {
        let waited = now.saturating_duration_since(self.opened);
        for s in 0..4 {
            if self.over || self.seats[s].who != Who::Awaited { continue }
            let signed_out = || self.plan.seats[s].player().is_none_or(|id| !self.hub.locked().is_online(id));
            if waited < NO_SHOW && !(self.rules.stand_ins && waited >= SIGNED_OUT && signed_out()) { continue }
            tracing::info!("duel {}: seat {s} never connected", self.duel_id);
            self.gone(s);
        }
    }

    /// A person's duel connection closed.
    pub fn leave(&mut self, seat: usize) {
        if self.called_off() || !self.here(seat) { return }
        let left = self.plan.seats[seat].player();
        self.gone(seat);
        self.flush();
        let Some(id) = left.filter(|_| self.rules.stand_ins) else { return };
        // Leaving a duel under way is a loss without BP, whatever becomes of the duel; and they are in no duel now.
        let mut hub = self.hub.locked();
        if self.ordered { hub.finish_tag_duel(&self.plan, id, result::LOST, false); }
        hub.left_tag_duel(self.duel_id, id);
    }

    /// Nobody plays `seat` any more: the computer does, where it does that and the team still has somebody; else the team
    /// has lost.
    fn gone(&mut self, seat: usize) {
        let t = team(seat);
        let came = self.seats[seat].who == Who::Here;
        let speaking = self.speakers[t] == Some(seat);
        let s = &mut self.seats[seat];
        (s.who, s.outbox) = (if self.rules.stand_ins { Who::Computer } else { Who::Gone }, None);
        if speaking { self.speakers[t] = None }
        if ![t * 2, t * 2 + 1].iter().any(|&s| matches!(self.seats[s].who, Who::Here | Who::Awaited)) { return self.team_gone(t) }
        (self.seats[seat].view, self.seats[seat].check) = (None, None);
        self.stand_in(seat, came, speaking);
    }

    /// A team has nobody left, wherever the match stood: in the janken, the turn order choice, Card Swap, a duel. Only a
    /// duel that began is counted; before that everyone still here goes back to the map, with the records unchanged.
    fn team_gone(&mut self, t: usize) {
        if self.ordered || self.played > 0 {
            self.end_screens(Some(1 - t), DISCONNECTED);
            if self.rules.matched { self.report(Some(1 - t)); }
        } else if self.rules.matched {
            if self.began && !self.rules.stand_ins { self.end_screens(Some(1 - t), DISCONNECTED); }
            let mut hub = self.hub.locked();
            let leaver = self.plan.seats[t * 2].player().unwrap_or(0);
            let stayed: Vec<u32> = (0..4).filter(|&s| matches!(self.seats[s].who, Who::Here | Who::Awaited)).filter_map(|s| self.plan.seats[s].player()).collect();
            for &id in &stayed {
                if self.began { hub.left_at_janken(id, if self.rules.tag_result { id } else { leaver }) } else { hub.cancel_for(id) }
            }
            // Who goes on in an event's round: the one who stayed, if they came.
            let goes_on = self.plan.seats[(1 - t) * 2].player().filter(|_| !self.rules.tag_result && self.here((1 - t) * 2));
            hub.end_match(self.duel_id, goes_on);
        }
        self.over = true;
        if let Some(v) = &self.voices { v.end(); }
    }

    /// The computer takes over from a person, whatever the duel waits on them for.
    fn stand_in(&mut self, seat: usize, came: bool, speaking: bool) {
        let t = team(seat);
        let name = self.plan.seats[seat].name().to_string();
        // Someone who never came may still have picked a deck; else the computer brings one of its own.
        if !came {
            let entry = self.plan.seats[seat].player().and_then(|id| self.hub.locked().duel_entry(id)).filter(|e| e.duel_id == Some(self.duel_id));
            self.seats[seat].deck = entry.map(|e| e.deck).filter(|d| !d.main.is_empty()).or_else(|| self.any_deck()).unwrap_or_default();
            // Their game may still be on its way here: it goes back to the map.
            if let Some(id) = self.plan.seats[seat].player() {
                let mut hub = self.hub.locked();
                hub.cancel_for(id);
                hub.push(id, &chat_note("Server", "The tag duel began without you: the computer plays your deck."));
                hub.left_tag_duel(self.duel_id, id);
            }
        }
        for s in 0..4 { self.tell(s, &chat_note("Server", &format!("{name} left the duel: the computer plays for them."))); }
        if !self.began {
            self.begin();
        } else if !self.ordered && speaking {
            // The partner's screen never opened the janken: the computer finishes it for the team.
            match self.picker {
                Some(p) if p == t => self.order(t, crate::duel::FIRST),
                None if self.hands[t].is_none() => { let hand = self.any_hand(); self.throw(t, hand) }
                _ => {}
            }
        } else if self.waiting() == Some(seat) && let Some((_, prompt)) = self.waiting_on.take() {
            let answer = self.decide(seat, &prompt);
            self.respond(answer);
        }
    }
}
