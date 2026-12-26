//! What the characters say in a duel against one of them: the NPC's lines at the duel's moments (`crate::banter`), its
//! partner's while it plays and the player's own partner's at the end in the Tag Duel Hall (#97), each paced to what the
//! player's screen shows; and the chats a language model holds as them (#124), lent to the player's front connection
//! through the hub while the duel lasts.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value as Json;

use super::{TagPlan, TagSeat};
use crate::banter::{self, Banter, Said};
use crate::decision::Track;
use crate::engine::Engine;
use crate::front::{Hub, Outbox, World};
use crate::llm_voice::{Llm, NpcChat, Sight, Stats};
use crate::lock::Locked;

/// Who speaks, in the order they are heard: `Said::who`.
const LEADER: usize = 0;
const PARTNER: usize = 1;
/// The player's own partner, in the partners' tab.
const MINE: usize = 2;
/// Their seats at the table.
const SEATS: [usize; 3] = [2, 3, 1];

/// One character: its lines, if it has any, its name in the chat window, and its chat when a model speaks for it.
#[derive(Default)]
struct Speaker {
    npc: u32,
    name: String,
    banter: Option<Banter>,
    chat: Option<Arc<NpcChat>>,
}

pub(super) struct Voices {
    hub: Arc<Mutex<Hub>>,
    /// The player who hears them.
    player: u32,
    speakers: [Speaker; 3],
    /// The NPC leader's partner plays now, and speaks for its side.
    partner_plays: bool,
    /// The NPC's engine team.
    team: u64,
    /// What the chats look at (#124): the table as each team sees it, with the duel's own track of events, whether the
    /// NPC's seat reads hidden cards, and the card names.
    sight: Arc<Sight>,
    track: Track,
    sees: bool,
    names: Arc<HashMap<u16, String>>,
    /// The language model playing or speaking for the NPC: what its calls came to, for the log line at the end.
    llm: Option<Arc<Stats>>,
    /// The lines of the engine's steps so far, and when the player's game will have played what was sent before them.
    said: Vec<Said>,
    played_by: Instant,
    /// When the next line may go.
    free: Instant,
}

impl Voices {
    #[expect(clippy::too_many_arguments, reason = "Everything a character's voice knows of its duel, given once.")]
    pub fn new(world: &Arc<World>, hub: &Arc<Mutex<Hub>>, plan: &TagPlan, llm: Option<Llm>, team: u64, blind: bool, sees: bool, seed: u64) -> Voices {
        let player = plan.seats[0].player().unwrap_or(0);
        let front = hub.locked().front_of(player).map(|(_, outbox)| outbox);
        let you = plan.seats[0].name();
        let sight = Arc::new(Sight::default());
        let stats = llm.as_ref().map(|l| l.stats.clone());
        // Players are told when a model plays or speaks for the NPC (#125).
        if let (Some(llm), Some(outbox)) = (&llm, &front) {
            for line in llm.notice() { let _ = outbox.send(banter::line_from("Server", &line)); }
        }
        let settings = world.settings.now();
        let speakers = [LEADER, PARTNER, MINE].map(|who| {
            let TagSeat::Computer { npc, name } = &plan.seats[SEATS[who]] else { return Speaker::default() };
            let (npc, own_side) = (*npc, who == MINE);
            let team = if own_side { 1 - team } else { team };
            // The model's voice (#123) over the lines file, for the NPCs the host named; and what the player types in the
            // duel's chat window is theirs to answer (#124).
            let model = if who == LEADER { llm.clone().filter(|l| l.speaks) } else { Llm::of(&settings, world.llm_provider.as_ref(), name) };
            let chat = model.clone().zip(front.clone()).map(|(llm, outbox): (Llm, Outbox)| {
                let id = if who == LEADER { player } else { npc };
                let chat = NpcChat::new(llm, id, you, outbox);
                Arc::new(if own_side { chat.as_partner() } else { chat }.seeing(sight.clone(), team as usize))
            });
            let banter = Banter::of(name, team, you, seed.rotate_left([17, 29, 41][who])).map(|b| {
                let b = if blind && !own_side { b.blind() } else { b };
                match model.filter(|_| !own_side) { Some(llm) => b.llm(llm), None => b }
            });
            Speaker { npc, name: name.clone(), banter, chat }
        });
        {
            let mut hub = hub.locked();
            if let Some(chat) = &speakers[LEADER].chat { hub.lend_npc_chat(player, chat.clone()); }
            if let Some(chat) = &speakers[MINE].chat { hub.lend_partner_chat(player, chat.clone()); }
        }
        let now = Instant::now();
        Voices {
            hub: hub.clone(), player, speakers, partner_plays: false, team, sight,
            track: Track::default(), sees, names: Arc::new(world.card_names.clone()), llm: stats, said: vec![], played_by: now, free: now,
        }
    }

    fn banters(&mut self) -> impl Iterator<Item = &mut Banter> {
        self.speakers.iter_mut().filter_map(|s| s.banter.as_mut())
    }

    /// The one playing first greets: in a tag duel the NPC leader's partner when it starts.
    pub fn greet(&mut self, partner_plays: bool) {
        self.turn_to(partner_plays);
        let who = self.speaking();
        let lines = self.speakers[who].banter.as_mut().map(Banter::greet).unwrap_or_default();
        self.said = banter::heard(lines, true, who as u8);
        self.played_by = Instant::now();
        self.speak();
    }

    /// The engine's steps after a choice begin: their lines count from now.
    pub fn begin(&mut self) {
        self.banters().for_each(Banter::begin);
        self.played_by = Instant::now();
    }

    /// The steps so far are sent before the rest: their lines go, and the next ones count from when the player's game will
    /// have played these.
    pub fn next_piece(&mut self) {
        let base = self.played_by.max(Instant::now());
        let played = self.speakers[LEADER].banter.as_ref().map_or(0.0, Banter::clock);
        self.banters().for_each(Banter::restart);
        self.speak_from(base);
        self.played_by = base + Duration::from_secs_f64(played * banter::PACE);
    }

    /// A step of the duel: the chats see the table as it is at a `prompt`, and everyone's voice watches; the one playing
    /// is heard, and at the end all of them.
    pub fn hear(&mut self, engine: &mut Engine, world: &World, messages: &[Json], prompt: bool, partner_plays: bool) {
        self.look(engine, messages, prompt);
        self.turn_to(partner_plays);
        let speaking = self.speaking();
        for (who, s) in self.speakers.iter_mut().enumerate() {
            let Some(b) = s.banter.as_mut() else { continue };
            let lines = b.observe(messages, &mut banter::Live { engine: &mut *engine, world });
            self.said.extend(banter::heard(lines, who == speaking, who as u8));
        }
    }

    /// A line the brain gave with its move (#121), from the one playing.
    pub fn say(&mut self, text: &str) {
        let who = self.speaking();
        let line = self.speakers[who].banter.as_mut().and_then(|b| b.inject(text));
        self.said.extend(line.map(|s| Said { who: who as u8, ..s }));
    }

    /// Who speaks for the NPC's side now.
    fn speaking(&self) -> usize {
        if self.partner_plays { PARTNER } else { LEADER }
    }

    /// The NPC leader's partner starts or stops playing: the Opponent tab's words go to the one playing now (none when its
    /// words aren't a model's).
    fn turn_to(&mut self, partner_plays: bool) {
        if partner_plays == self.partner_plays || self.speakers[PARTNER].banter.is_none() { return }
        self.partner_plays = partner_plays;
        let chat = self.speakers[self.speaking()].chat.clone();
        let mut hub = self.hub.locked();
        match chat {
            Some(chat) => hub.lend_npc_chat(self.player, chat),
            None => { hub.npc_chats.remove(&self.player); }
        }
    }

    /// Keeps what the chats look at current (#124): follows the step's messages and, at each prompt, reads the engine's
    /// state once for both teams' seats. Nothing when no chat speaks with a language model.
    fn look(&mut self, engine: &mut Engine, messages: &[Json], prompt: bool) {
        if self.speakers.iter().all(|s| s.chat.is_none()) { return }
        self.track.observe(messages);
        let Some(state) = prompt.then(|| engine.state().ok()).flatten() else { return };
        let team = self.team as usize;
        self.sight.look(team, &state, self.sees, &self.track, &self.names);
        self.sight.look(1 - team, &state, false, &self.track, &self.names);
    }

    /// The lines of the steps just sent go to the player's chat window, each when their game should be showing its moment.
    pub fn speak(&mut self) {
        self.speak_from(self.played_by.max(Instant::now()));
    }

    fn speak_from(&mut self, now: Instant) {
        let said = std::mem::take(&mut self.said);
        if said.is_empty() { return }
        let Some((_, outbox)) = self.hub.locked().front_of(self.player) else { return };
        let mut lines = vec![];
        for s in said {
            // Some time after the one before.
            let at = (now + Duration::from_secs_f64(s.after * banter::PACE)).max(self.free);
            self.free = at + banter::GAP;
            let speaker = &self.speakers[s.who as usize];
            let tab = if s.who as usize == MINE { banter::PARTNER_CHAT } else { banter::NPC_CHAT };
            lines.push((at, s, speaker.npc, speaker.name.clone(), tab));
        }
        std::thread::spawn(move || {
            for (at, said, npc, name, tab) in lines {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                // The language model's line if it is in, else the file's (`banter::deliver`).
                if outbox.send(banter::chat_line_as(npc, &name, &banter::deliver(&said, at), tab)).is_err() { break }
            }
        });
    }

    /// The duel ended: no more replies in the chats, which the hub forgets (unless a newer duel's), and the one log line of
    /// the model's calls (#125).
    pub fn end(&self) {
        if let Some(stats) = &self.llm { stats.log_once(&self.speakers[LEADER].name); }
        let mut hub = self.hub.locked();
        for chat in self.speakers.iter().filter_map(|s| s.chat.as_ref()) {
            chat.end();
            if hub.npc_chats.get(&self.player).is_some_and(|c| Arc::ptr_eq(c, chat)) { hub.npc_chats.remove(&self.player); }
            if hub.npc_partner_chats.get(&self.player).is_some_and(|c| Arc::ptr_eq(c, chat)) { hub.npc_partner_chats.remove(&self.player); }
        }
    }
}
