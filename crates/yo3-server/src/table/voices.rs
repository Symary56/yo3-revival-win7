//! What the computer's characters say in a duel: each one's lines at the duel's moments (`crate::banter`), paced to what
//! the players' screens show. The one whose cards are in play speaks to the people across from it, in their Opponent tab;
//! at the end every character has its word, to its own partner too, in the partners' tab. In a duel against a character
//! a language model may hold the chats as them (#124), lent to the player's front connection through the hub while the
//! duel lasts; among people the characters only say their lines.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value as Json;

use super::{TagPlan, TagSeat, team};
use crate::banter::{self, Banter, Said};
use crate::decision::Track;
use crate::engine::Engine;
use crate::front::{Hub, Outbox, World};
use crate::llm_voice::{Llm, NpcChat, Sight, Stats};
use crate::lock::Locked;

/// The seats in the order they are heard at one moment, a duel's character first; and each one's own dice.
const ORDER: [(usize, u32); 4] = [(LEADER, 17), (3, 29), (PARTNER, 41), (0, 53)];
/// The character a person came to duel, and the person's own partner beside them.
const LEADER: usize = 2;
const PARTNER: usize = 1;

/// One character: its seat, its lines, if it has any, its name in the chat window, and its chat when a model speaks for it.
struct Speaker {
    seat: usize,
    npc: u32,
    name: String,
    banter: Option<Banter>,
    chat: Option<Arc<NpcChat>>,
}

/// What a character brings to a duel against it: the language model that plays or speaks for it, whether the player
/// blinded it (the Millennium Eye), and whether it sees hidden cards.
pub(super) struct Character {
    pub llm: Option<Llm>,
    pub blind: bool,
    pub sees: bool,
}

pub(super) struct Voices {
    hub: Arc<Mutex<Hub>>,
    /// The people at the table, by seat.
    hearers: Vec<(usize, u32)>,
    names: [String; 4],
    speakers: Vec<Speaker>,
    /// Each team's duelist whose cards are in play: 0 its leader, 1 its partner.
    in_play: [usize; 2],
    /// The player the chats are lent to, in a duel against a character.
    lent_to: Option<u32>,
    /// Team 1's engine team.
    team: u64,
    /// What the chats look at (#124): the table as each team sees it, with the duel's own track of events, whether the
    /// NPC's seat reads hidden cards, and the card names.
    sight: Arc<Sight>,
    track: Track,
    sees: bool,
    card_names: Arc<HashMap<u16, String>>,
    /// The language model playing or speaking for the NPC: what its calls came to, for the log line at the end.
    llm: Option<Arc<Stats>>,
    /// The lines of the engine's steps so far, and when the players' games will have played what was sent before them.
    said: Vec<Said>,
    played_by: Instant,
    /// When the next line may go.
    free: Instant,
}

impl Voices {
    /// The voices of a duel against `character`, for the person in seat 0. `team` is team 1's engine team.
    pub fn of_character(world: &Arc<World>, hub: &Arc<Mutex<Hub>>, plan: &TagPlan, character: Character, team: u64, seed: u64) -> Voices {
        let player = plan.seats[0].player().unwrap_or(0);
        let you = plan.seats[0].name();
        let front = hub.locked().front_of(player).map(|(_, outbox)| outbox);
        // Players are told when a model plays or speaks for the NPC (#125).
        if let (Some(llm), Some(outbox)) = (&character.llm, &front) {
            for line in llm.notice() { let _ = outbox.send(banter::line_from("Server", &line)); }
        }
        let mut voices = Voices::cast(world, hub, plan, vec![(0, player)], team, seed);
        voices.lent_to = Some(player);
        voices.sees = character.sees;
        voices.llm = character.llm.as_ref().map(|l| l.stats.clone());
        let settings = world.settings.now();
        for s in &mut voices.speakers {
            // The model's voice (#123) over the lines file, for the NPCs the host named; and what the player types in the
            // duel's chat window is theirs to answer (#124).
            let model = if s.seat == LEADER { character.llm.clone().filter(|l| l.speaks) } else { Llm::of(&settings, world.llm_provider.as_ref(), &s.name) };
            let own_side = s.seat == PARTNER;
            let side = if own_side { 1 - team } else { team };
            s.chat = model.clone().zip(front.clone()).map(|(llm, outbox): (Llm, Outbox)| {
                let id = if s.seat == LEADER { player } else { s.npc };
                let chat = NpcChat::new(llm, id, you, outbox);
                Arc::new(if own_side { chat.as_partner() } else { chat }.seeing(voices.sight.clone(), side as usize))
            });
            s.banter = s.banter.take().map(|b| {
                let b = if character.blind && !own_side { b.blind() } else { b };
                match model.filter(|_| !own_side) { Some(llm) => b.llm(llm), None => b }
            });
        }
        let mut hub = hub.locked();
        for s in &voices.speakers {
            match (&s.chat, s.seat) {
                (Some(chat), LEADER) => hub.lend_npc_chat(player, chat.clone()),
                (Some(chat), PARTNER) => hub.lend_partner_chat(player, chat.clone()),
                _ => {}
            }
        }
        drop(hub);
        voices
    }

    /// The voices of a tag duel among the people of `hearers`, by seat; none when no character with something to say plays.
    /// They play without their powers there, so nobody says they see a hidden card.
    pub fn among_people(world: &Arc<World>, hub: &Arc<Mutex<Hub>>, plan: &TagPlan, hearers: Vec<(usize, u32)>, team: u64, seed: u64) -> Option<Voices> {
        let mut voices = Voices::cast(world, hub, plan, hearers, team, seed);
        for s in &mut voices.speakers { s.banter = s.banter.take().map(Banter::without_sight); }
        voices.speakers.iter().any(|s| s.banter.is_some()).then_some(voices)
    }

    fn cast(world: &World, hub: &Arc<Mutex<Hub>>, plan: &TagPlan, hearers: Vec<(usize, u32)>, engine_team: u64, seed: u64) -> Voices {
        let names = plan.seats.each_ref().map(|s| s.name().to_string());
        let speakers = ORDER.iter().filter_map(|&(seat, turn)| {
            let TagSeat::Computer { npc, name } = &plan.seats[seat] else { return None };
            let side = if team(seat) == 1 { engine_team } else { 1 - engine_team };
            Some(Speaker { seat, npc: *npc, name: name.clone(), banter: Banter::of(name, side, "", seed.rotate_left(turn)), chat: None })
        }).collect();
        let now = Instant::now();
        let mut voices = Voices {
            hub: hub.clone(), hearers, names, speakers, in_play: [0; 2], lent_to: None, team: engine_team, sight: Arc::default(),
            track: Track::default(), sees: false, card_names: Arc::new(world.card_names.clone()), llm: None, said: vec![], played_by: now, free: now,
        };
        voices.address();
        voices
    }

    /// The people `speaker`'s words are for: those across from it.
    fn across(&self, speaker: usize) -> impl Iterator<Item = &(usize, u32)> {
        let side = team(self.speakers[speaker].seat);
        self.hearers.iter().filter(move |(seat, _)| team(*seat) != side)
    }

    /// Each character speaks to the person playing against it now, else to the other one, else to its own partner.
    fn address(&mut self) {
        for i in 0..self.speakers.len() {
            let seat = self.speakers[i].seat;
            let other = 1 - team(seat);
            let playing = other * 2 + self.in_play[other];
            let to = [playing, playing ^ 1, seat ^ 1].into_iter().find(|s| self.hearers.iter().any(|(h, _)| h == s));
            if let (Some(to), Some(b)) = (to, self.speakers[i].banter.as_mut()) { b.address(&self.names[to]); }
        }
    }

    /// Someone left the table: they hear nothing more.
    pub fn leaves(&mut self, seat: usize) {
        self.hearers.retain(|(s, _)| *s != seat);
        self.address();
    }

    fn banters(&mut self) -> impl Iterator<Item = &mut Banter> {
        self.speakers.iter_mut().filter_map(|s| s.banter.as_mut())
    }

    /// The characters playing first greet the people across from them.
    pub fn greet(&mut self, in_play: [usize; 2]) {
        self.turn_to(in_play);
        self.said.clear();
        for t in [1, 0] {
            let Some(i) = self.speaking(t).filter(|&i| self.across(i).next().is_some()) else { continue };
            let lines = self.speakers[i].banter.as_mut().map(Banter::greet).unwrap_or_default();
            self.said.extend(banter::heard(lines, true, i as u8));
        }
        self.played_by = Instant::now();
        self.speak();
    }

    /// The engine's steps after a choice begin: their lines count from now.
    pub fn begin(&mut self) {
        self.banters().for_each(Banter::begin);
        self.played_by = Instant::now();
    }

    /// The steps so far are sent before the rest: their lines go, and the next ones count from when the players' games will
    /// have played these.
    pub fn next_piece(&mut self) {
        let base = self.played_by.max(Instant::now());
        // Everyone's clock is the same: they watch the same steps.
        let played = self.banters().next().map_or(0.0, |b| b.clock());
        self.banters().for_each(Banter::restart);
        self.speak_from(base);
        self.played_by = base + Duration::from_secs_f64(played * banter::PACE);
    }

    /// A step of the duel: the chats see the table as it is at a `prompt`, and everyone's voice watches; the ones playing
    /// are heard, and at the end all of them.
    pub fn hear(&mut self, engine: &mut Engine, world: &World, messages: &[Json], prompt: bool, in_play: [usize; 2]) {
        self.look(engine, messages, prompt);
        self.turn_to(in_play);
        let speaking = [0, 1].map(|t| self.speaking(t));
        for i in 0..self.speakers.len() {
            let speaks = speaking.contains(&Some(i)) && self.across(i).next().is_some();
            let Some(b) = self.speakers[i].banter.as_mut() else { continue };
            let lines = b.observe(messages, &mut banter::Live { engine: &mut *engine, world });
            self.said.extend(banter::heard(lines, speaks, i as u8));
        }
    }

    /// A line the brain gave with its move (#121), from the character playing.
    pub fn say(&mut self, text: &str) {
        let Some(i) = self.speaking(1) else { return };
        let line = self.speakers[i].banter.as_mut().and_then(|b| b.inject(text));
        self.said.extend(line.map(|s| Said { who: i as u8, ..s }));
    }

    /// Who speaks for team `t` now: the character playing, its leader when that one has no lines; nobody while a person plays.
    fn speaking(&self, t: usize) -> Option<usize> {
        let at = |seat: usize| self.speakers.iter().position(|s| s.seat == seat);
        let with_lines = |i: &usize| self.speakers[*i].banter.is_some();
        at(t * 2 + self.in_play[t]).and_then(|i| Some(i).filter(with_lines).or_else(|| at(t * 2).filter(with_lines)))
    }

    /// Whose cards are in play changed: the characters speak to who plays now, and the Opponent tab's words go to the
    /// character playing (none when its words aren't a model's).
    fn turn_to(&mut self, in_play: [usize; 2]) {
        if in_play == self.in_play { return }
        let before = self.speaking(1);
        self.in_play = in_play;
        self.address();
        let now = self.speaking(1);
        let (Some(player), Some(i)) = (self.lent_to, now.filter(|_| now != before)) else { return };
        let chat = self.speakers[i].chat.clone();
        let mut hub = self.hub.locked();
        match chat {
            Some(chat) => hub.lend_npc_chat(player, chat),
            None => { hub.npc_chats.remove(&player); }
        }
    }

    /// Keeps what the chats look at current (#124): follows the step's messages and, at each prompt, reads the engine's
    /// state once for both teams' seats. Nothing when no chat speaks with a language model.
    fn look(&mut self, engine: &mut Engine, messages: &[Json], prompt: bool) {
        if self.speakers.iter().all(|s| s.chat.is_none()) { return }
        self.track.observe(messages);
        let Some(state) = prompt.then(|| engine.state().ok()).flatten() else { return };
        let team = self.team as usize;
        self.sight.look(team, &state, self.sees, &self.track, &self.card_names);
        self.sight.look(1 - team, &state, false, &self.track, &self.card_names);
    }

    /// The lines of the steps just sent go to the chat windows, each when the games should be showing its moment.
    pub fn speak(&mut self) {
        self.speak_from(self.played_by.max(Instant::now()));
    }

    fn speak_from(&mut self, now: Instant) {
        let said = std::mem::take(&mut self.said);
        if said.is_empty() { return }
        let mut lines = vec![];
        for s in said {
            let speaker = &self.speakers[s.who as usize];
            // An end line is for its own partner too, in the partners' tab.
            let partner = self.hearers.iter().filter(|(seat, _)| s.ending && *seat == speaker.seat ^ 1).map(|h| (h, banter::PARTNER_CHAT));
            let to: Vec<(Outbox, u32)> = {
                let hub = self.hub.locked();
                self.across(s.who as usize).map(|h| (h, banter::NPC_CHAT)).chain(partner)
                    .filter_map(|((_, player), tab)| hub.front_of(*player).map(|(_, outbox)| (outbox, tab))).collect()
            };
            if to.is_empty() { continue }
            // Some time after the one before.
            let at = (now + Duration::from_secs_f64(s.after * banter::PACE)).max(self.free);
            self.free = at + banter::GAP;
            lines.push((at, s, speaker.npc, speaker.name.clone(), to));
        }
        if lines.is_empty() { return }
        std::thread::spawn(move || {
            for (at, said, npc, name, to) in lines {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                // The language model's line if it is in, else the file's (`banter::deliver`).
                let text = banter::deliver(&said, at);
                for (outbox, tab) in to { let _ = outbox.send(banter::chat_line_as(npc, &name, &text, tab)); }
            }
        });
    }

    /// The duel ended: no more replies in the chats, which the hub forgets (unless a newer duel's), and the one log line of
    /// the model's calls (#125).
    pub fn end(&self) {
        if let Some(stats) = &self.llm { stats.log_once(&self.names[LEADER]); }
        let Some(player) = self.lent_to else { return };
        let mut hub = self.hub.locked();
        for chat in self.speakers.iter().filter_map(|s| s.chat.as_ref()) {
            chat.end();
            if hub.npc_chats.get(&player).is_some_and(|c| Arc::ptr_eq(c, chat)) { hub.npc_chats.remove(&player); }
            if hub.npc_partner_chats.get(&player).is_some_and(|c| Arc::ptr_eq(c, chat)) { hub.npc_partner_chats.remove(&player); }
        }
    }
}
