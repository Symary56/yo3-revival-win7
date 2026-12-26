//! A duel's opening: the decks dealt, the rules engine started with the duel's settings and hidden powers, each person's
//! view set up, then the engine up to its first question.
//!
//! The engine's team 0 is the team going first. EDOPro swaps its team 1 at that team's first turn, so a pair going second
//! starts with its partner's cards in play and its leader plays turn 2: both leaders play first, as in Tag Force. A duelist
//! alone has no partner's cards, so the engine never swaps their team.
use std::sync::Arc;

use yo3_proto::Message;

use super::{PLAYER_FACE, TagSeat, Table, Who, team};
use crate::clock::Clocks;
use crate::duel::{CLIENT, CPU, next, piles, setup, shuffle};
use crate::engine::Engine;
use crate::lock::Locked;
use crate::translate::Translator;

/// A deck as the engine takes it: (main, extra) as Konami ids.
type Dealt = (Vec<u16>, Vec<u16>);

impl Table {
    pub(super) fn open(&mut self, first: usize) {
        self.first = first;
        self.in_play = [0, 1].map(|t| usize::from(t != first && self.seats[t * 2 + 1].who != Who::Nobody));
        self.history.clear();
        // The settings at this duel's start (#24): a hosted duel's starting LP and clocks (Create Duel's lp_start,
        // time_turn and time_total), else the settings', unless a test set every duel's.
        let settings = self.world.settings.now();
        let hosted = self.seats.iter().find_map(|s| s.entry.lp);
        self.lp = self.world.test_lp.or(hosted).unwrap_or(settings.start_lp);
        for s in &mut self.seats { s.dealt = s.deck.clone(); }
        let field = self.lay_out_field();
        let (playing, waiting) = self.deal();
        let engine = self.start_engine();
        let seed = next(&mut self.rng);
        let destiny = self.destiny_cards();
        let mut skills = self.character_enters(seed);
        // Debug duels (#104): each person's team gets the hidden power; only an admin's chat commands reach it.
        let debug = settings.debug_duels && self.rules.testing;
        let people: Vec<u32> = [0, 1].into_iter().filter(|&t| debug && (0..4).any(|s| team(s) == t && self.here(s))).map(|t| self.engine_team(t)).collect();
        self.dev = people.iter().map(|&t| crate::devduel::Runner::new(u64::from(t))).collect();
        skills.extend(people.into_iter().map(|t| (t, "dev".to_string())));
        for (s, cards) in destiny.iter().enumerate() {
            let waits = self.in_play[team(s)] != s % 2;
            if let Some(skill) = cards.as_ref().and_then(|c| crate::duel::destiny_skill(c, waits)) { skills.push((self.engine_team(team(s)), skill)); }
        }
        // The True Name's echo comes with Destiny Draw: a person's chat names their top card in a riddle, and the computer,
        // which hears its Deck plainly, names its own right.
        if destiny.iter().any(Option::is_some) { skills.extend([0, 1].map(|t| (t, crate::duel::TRUE_NAME_ECHO.to_string()))); }

        for (s, cards) in destiny.iter().enumerate() {
            if self.here(s) { self.open_view(s, cards.as_deref().map(crate::duel::destiny_note)); }
        }
        self.open_for_spectators();
        // Without the engine (no folder, or its program won't start) the duel ends at once as a draw, as the startup error
        // says: nothing else would ever come after the turn order.
        let Some(mut engine) = engine else { return self.abandon() };
        if !field.is_empty() { engine.spawn_at_start(field); }
        if self.plan.is_tag() { engine.tag_partners(waiting); }
        self.record(&mut engine);
        let answer = match self.replayed() {
            Some(r) => {
                engine.replay(r.answers.clone());
                engine.new_duel_replayed(&r, &self.world.card_names)
            }
            None => {
                let lps = [first, 1 - first].map(|t| self.plan.lp(t, self.lp));
                let [(m0, e0), (m1, e1)] = &playing;
                engine.new_duel_each(seed, lps, [(m0, e0), (m1, e1)], &self.world.card_names, &skills)
            }
        };
        self.engine = Some(engine);
        // The turn clock is each turn's; a pair's total is twice a duelist's, whose turns come half as often. No clock for
        // one person against computers: nobody waits.
        let hosted = self.seats.iter().find_map(|s| s.entry.times);
        let (turn, total) = self.world.test_times.or(hosted).unwrap_or((settings.turn_seconds, settings.total_seconds));
        let people = self.plan.players().len();
        self.clocks = if people < 2 { None } else { Clocks::new(turn, if self.plan.is_tag() { total * 2 } else { total }) };
        if let Some(v) = self.voices.as_mut() { v.greet(self.in_play[1] == 1); }
        self.advance(answer);
    }

    /// A testing aid (`--duel-field`): the cards join their duelist's deck, so every game's card table has them, and the
    /// engine moves them to their places as the duel starts. Its team 0 is the one going first, against the computer the
    /// player. Returns them for the engine, by its teams.
    fn lay_out_field(&mut self) -> Vec<crate::engine::Spawn> {
        let mut spawns = self.world.test_field.clone().filter(|_| self.rules.testing && self.replayed().is_none()).unwrap_or_default();
        for s in &mut spawns {
            let t = if self.rules.character { s.team as usize } else { self.team_of(u64::from(s.team)) };
            s.team = self.engine_team(t);
            let Some(row) = self.world.row_of(s.cid) else { tracing::warn!("--duel-field: no card {}", s.cid); continue };
            let deck = &mut self.seats[t * 2 + self.in_play[t]].dealt;
            if self.world.extra_deck_rows.contains(&row) { deck.extra.push(row) } else { deck.main.insert(0, row) }
        }
        spawns
    }

    /// The decks for the engine, by its teams: those in play at the start, and those that wait. The core deals in the
    /// order the cards were added, so they are shuffled here.
    fn deal(&mut self) -> ([Dealt; 2], [Dealt; 2]) {
        // A replay's are the recording's, in the order they were dealt.
        if let Some(r) = self.replayed() { return (r.decks.clone(), Default::default()) }
        let (order, in_play) = ([self.first, 1 - self.first], self.in_play);
        let mut dealt = |seat: usize| {
            let deck = &self.seats[seat].dealt;
            let mut main = self.world.cids(&deck.main);
            shuffle(&mut self.rng, &mut main);
            (main, self.world.cids(&deck.extra))
        };
        let playing = order.map(|t| dealt(t * 2 + in_play[t]));
        (playing, order.map(|t| dealt(t * 2 + 1 - in_play[t])))
    }

    fn start_engine(&self) -> Option<Engine> {
        let Some(dir) = &self.world.engine_dir else {
            tracing::warn!("duel {}: no rules engine, so the duel ends as a draw", self.duel_id);
            return None;
        };
        let settings = self.world.settings.now();
        match Engine::start_house(dir, settings.cards.anime_data(), crate::engine::House::of(&settings)) {
            Ok(mut engine) => {
                if self.world.duel_check { engine.record(); }
                Some(engine)
            }
            Err(e) => {
                tracing::warn!("duel {}: rules engine not started, so the duel ends as a draw: {e}", self.duel_id);
                None
            }
        }
    }

    /// The duel's recording, with its duelists' names: the one going first, against a character the player; a tag duel's
    /// partners after them.
    fn record(&self, engine: &mut Engine) {
        let teams = if self.rules.character { [0, 1] } else { [self.first, 1 - self.first] };
        let partners = teams.iter().map(|t| t * 2 + 1).filter(|_| self.rules.tag_result);
        let names: Vec<crate::recordings::Seat> = {
            let hub = self.hub.locked();
            teams.iter().map(|t| t * 2).chain(partners).map(|s| match &self.plan.seats[s] {
                TagSeat::Player { id, .. } => hub.recording_seat(*id),
                seat => crate::recordings::Seat { player_id: None, name: seat.name().to_string() },
            }).collect()
        };
        self.world.record_duel(engine, self.rules.recorded, &names, teams.map(|t| self.engine_team(t)));
    }

    /// Destiny Draw (`destiny-draw`, #71): the Destiny cards in each person's own Deck, of which they draw one once a duel
    /// when in danger, at one of their own turns; none for a seat (or a duel: an event's, an Ultimate Match's) without it.
    fn destiny_cards(&self) -> [Option<Vec<u16>>; 4] {
        let casual = if self.rules.character {
            (0..4).filter(|&s| self.here(s)).all(|s| crate::duel::destiny_draw_applies(true, &self.seats[s].entry))
        } else {
            !self.hub.locked().is_event_duel(self.duel_id)
        };
        std::array::from_fn(|s| {
            let id = self.plan.seats[s].player().filter(|_| self.here(s) && casual && self.world.settings.now().destiny_draw)?;
            let tags = self.hub.locked().card_tags.of(id).unwrap_or_default();
            Some(crate::card_tags::destiny_cids(&tags, &self.seats[s].dealt.main, |row| self.world.cards.get(&row).map(|c| c.cid)))
        })
    }

    /// The seats a view shows as this seat's own side and the other: the two whose cards are in play, then the two whose
    /// cards wait.
    fn sides(&self, s: usize) -> ([usize; 2], [usize; 2]) {
        let playing = [team(s), 1 - team(s)].map(|t| t * 2 + self.in_play[t]);
        (playing, playing.map(|p| p ^ 1))
    }

    /// Seat `s`'s view of the duel from its opening: the setup, the card tables, LP and, in a tag duel, the four names and
    /// faces.
    fn open_view(&mut self, s: usize, destiny: Option<&'static str>) {
        let view = self.world.card_view();
        let (mine, theirs) = (team(s), 1 - team(s));
        let order = if mine == self.first { CLIENT } else { CPU };
        let (playing, waiting) = self.sides(s);
        let [d0, d1] = playing.map(|p| &self.seats[p].dealt);
        let bench = waiting.map(|w| (&self.seats[w].dealt.main[..], &self.seats[w].dealt.extra[..]));
        let tag = self.plan.is_tag();
        // A person's partner among people hides their cards, as an opponent does; a character's duel shows both.
        let decks = [&d0.main[..], &d1.main[..]];
        let (mut t, mut table) = if tag && !self.rules.character {
            Translator::tag_player(order, decks, view.cards.clone(), playing[0] != s)
        } else {
            Translator::against_player(order, decks, view.cards.clone())
        };
        t.tokens(self.world.token_rows.clone());
        t.field_pictures = self.world.field_pictures.clone();
        t.card_names = Arc::new(self.world.card_names.clone());
        let entry = &self.seats[s].entry;
        if let Some(id) = self.plan.seats[s].player() { t.lang = self.hub.locked().lang_of(id).unwrap_or(1); }
        t.set_hints(entry.hints);
        if let Some(note) = destiny { t.note(note); }
        if let Some(user) = entry.identity.filter(|i| self.world.game_is_stale(*i)).map(|i| i.user_id) {
            tracing::info!("user {user}'s game runs another card profile than the server's now");
            t.note(crate::engine::RESTART_NOTE);
        }
        t.tuners(view.tuners.clone());
        t.auto_place(!entry.manual_place);
        // A character's turn plays ahead of the client's animations: the player's empty chances wait for the client, so the
        // chain stop (three quick clicks) lands while that turn is on screen.
        t.pacing(self.rules.character);
        t.allow_surrender(!entry.no_surrender);
        t.card_kinds(view.card_kinds.clone());
        table.extend(t.extra_decks([&d0.extra, &d1.extra]));
        if tag {
            t.partners(bench);
            if self.in_play[theirs] == 1 { t.partner_first(CPU as usize); }
            // `tag_player` knows it of its own side.
            if self.in_play[mine] == 1 && self.rules.character { t.partner_first(CLIENT as usize); }
            let name = |seat: usize| self.plan.seats[seat].name().to_string();
            t.tag_faces([(name(s), name(s ^ 1), self.face(s ^ 1)), (name(theirs * 2), name(theirs * 2 + 1), self.face(theirs * 2 + 1))]);
            for (side, seat) in [(CLIENT, s ^ 1), (CPU, theirs * 2 + 1)] {
                if self.seats[seat].who == Who::Nobody { t.plays_alone(side as usize); }
            }
        }
        let check = self.world.duel_check.then(|| {
            // The hidden cards' rows, from a translator that hides nothing (the same uids in the same order).
            let mut model = crate::duelcheck::ClientModel::new(order, view.cards.clone());
            model.expect_profile(view.expectations());
            let (mut full, mut known) = Translator::new(order, decks, view.cards.clone());
            known.extend(full.extra_decks([&d0.extra, &d1.extra]));
            for m in &known {
                let int = |k: &str| m.get(k).and_then(yo3_proto::Value::as_u32).unwrap_or(0);
                model.know(int("param1") & 0xFF_FFFF, int("param2") as u16);
            }
            if tag { full.partners(bench); }
            for (uid, row) in full.partner_rows() { model.know(uid, row); }
            model
        });
        let mut out: Vec<Message> = vec![setup(order, d0, d1)];
        out.extend(table);
        out.extend(t.opening_each([mine, theirs].map(|t| self.plan.lp(t, self.lp))));
        out.extend(piles());
        out.extend(t.tag_opening());
        self.out[s].extend(out);
        (self.seats[s].view, self.seats[s].check) = (Some(t), check);
    }

    /// The face of a seat's duelist in a tag duel's strips (`tools/mod/tag-duel.h`).
    pub(super) fn face(&self, seat: usize) -> u32 {
        match self.plan.seats[seat] {
            // Also the seat of someone who left before the duel.
            TagSeat::Player { .. } | TagSeat::Computer { npc: 0, .. } | TagSeat::Nobody => PLAYER_FACE,
            TagSeat::Computer { npc, .. } => 0x10000 | crate::tag::face(npc),
        }
    }
}
