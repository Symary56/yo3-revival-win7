//! A duel's table: one for every kind of duel. Four seats, two teams of two ([`TagPlan`]), each held by a person, by the
//! computer or by nobody; one rules engine; and for each person their own view of the duel ([`Translator`]), in which they
//! are player 0 and see only what is theirs to see. The kinds of duel differ in who sits and in a few settings
//! ([`Rules`]), nowhere else:
//!
//! * a duel between two players: a person on each side, both partners' seats empty;
//! * a duel against the computer: a person and a character, which plays with its own powers and speaks (`voices.rs`),
//!   with a partner each in the Tag Duel Hall;
//! * a tag duel among up to four people: the computer holds the seats nobody took, and those of whoever leaves.
//!
//! The way of a duel: everyone sits, the janken (`janken.rs`), the opening (`opening.rs`), then [`Table::advance`] until
//! it ends (`ending.rs`): the engine goes on until someone must choose, everyone is shown what happened, and the one asked
//! answers, a person through their client and the computer through its [`Brain`]. What each game is sent collects in `out`
//! and leaves in [`Table::flush`], always under the table's lock: whatever connection made the table do something, every
//! game gets it in the one order it happened.
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde_json::Value as Json;
use yo3_proto::Message;

use crate::clock::Clocks;
use crate::duel::ClientRequest;
use crate::engine::{Answer, Engine};
use crate::front::{Deck, DuelEntry, Hub, Outbox, World};
use crate::mind::Brain;
use crate::ocg::message::Ask;
use crate::ocg::msg;
use crate::translate::{Prompt, Repeats, Translator};

mod debug;
mod ending;
mod janken;
mod npc;
mod opening;
mod plan;
mod voices;
mod watch;

pub use plan::{TagPlan, TagSeat};

/// How long a match's players are waited for before their side has lost, or the computer sits down for them (the client
/// closed or crashed after Select Deck). Select Deck's own timer is 30 s and a cold Wine client takes about 20 s to open
/// the duel, so this leaves room for a slow one.
pub const NO_SHOW: Duration = Duration::from_secs(90);

/// The janken's and the turn order's countdown between players (clock slot 4 on both screens), after which the server
/// picks for whoever hasn't: an opponent away, or a game frozen on a crash dialog with its connection open, held the
/// other on a screen with no way back. **Guess**: the original's length is unknown; Select Deck's own timer is 30 s.
pub const JANKEN_TIME: Duration = Duration::from_secs(30);

/// Card Swap's countdown between a match's duels, at whose 0 the client ends the swap by itself. **Guess** as above.
pub const SWAP_TIME: Duration = Duration::from_secs(90);

/// How long after a countdown's 0 the server decides (the client's 0 comes first; a pick sent at the last moment wins).
const DECIDE_GRACE: Duration = Duration::from_secs(3);
/// The same for Card Swap, whose end at 0 sends the deck to the front first (0x1F4F, then 0xE).
const SWAP_GRACE: Duration = Duration::from_secs(15);

/// How long a person who signed out before their duel connection came is waited for (a game that starts again may be back).
const SIGNED_OUT: Duration = Duration::from_secs(10);

/// How long the server waits for the client's answer to a pause marker (`translate::PAUSE`) before the empty chance
/// passes anyway: the connection DLL answers within 5 s of reaching the marker, which can come after a long batch (the
/// duel's opening took 19 s live), so this only keeps a duel going if it never answers.
const PAUSE_TIMEOUT: Duration = Duration::from_secs(60);

/// The most prompts the server answers by itself between two of a client's choices (a duel needs far fewer).
const MAX_ANSWERS: u32 = 10_000;

/// The duel-end reasons "has ran out of time" and "has disconnected" (text 1999 + 11, + 14).
const TIME_OUT: u32 = 11;
pub(crate) const DISCONNECTED: u32 = 14;

/// The face number of a person (`tools/mod/tag-duel.h`): the game's plain avatar picture, as no client can draw another
/// player's avatar but the opponent's it was matched with. A character's is `0x10000 | tag::face`.
pub const PLAYER_FACE: u32 = 0x1_0FFE;

/// What a kind of duel does its own way. Everything else is the same at every table.
struct Rules {
    /// The kind of duel in its recording: "pvp", "npc" or "tag".
    recorded: &'static str,
    /// The hub matched the players: the match ends there with the duel.
    matched: bool,
    /// The janken and the turn order count down, and the server decides for whoever is late: someone else waits.
    countdowns: bool,
    /// The computer plays on for a person who left or never came, while their team has somebody; else their side has lost.
    stand_ins: bool,
    /// The computer's seats are the character the person came to duel: its own powers and its words.
    character: bool,
    /// The result is a tag duel's: BP, but no record against anyone.
    tag_result: bool,
    /// The testing aids work here: `--duel-field` and debug duels' `!dev` commands.
    testing: bool,
}

const TWO_PLAYERS: Rules =
    Rules { recorded: "pvp", matched: true, countdowns: true, stand_ins: false, character: false, tag_result: false, testing: true };
const AGAINST_A_CHARACTER: Rules =
    Rules { recorded: "npc", matched: false, countdowns: false, stand_ins: false, character: true, tag_result: false, testing: true };
const TAG_AMONG_PEOPLE: Rules =
    Rules { recorded: "tag", matched: true, countdowns: true, stand_ins: true, character: false, tag_result: true, testing: false };

/// Whether a seat's person is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    /// A person whose duel connection hasn't come yet.
    Awaited,
    Here,
    /// A person who left, in a duel where the computer doesn't play on for them.
    Gone,
    /// The computer, from the start or for someone who left.
    Computer,
    /// The empty seat beside a duelist who plays alone.
    Nobody,
}

/// A table as the connections and the hub hold it, and one that somebody else keeps.
pub type Shared = Arc<Mutex<Table>>;
pub type Lent = Weak<Mutex<Table>>;

struct Seat {
    who: Who,
    /// The deck they duel with, and as dealt in this duel (with `--duel-field`'s cards).
    deck: Deck,
    dealt: Deck,
    entry: DuelEntry,
    outbox: Option<Outbox>,
    /// Which of the table's brains plays this seat when the computer does.
    brain: usize,
    /// They surrendered, which waits for a partner still here to do the same.
    gives_up: bool,
    /// Their game shows whether they surrender too, as their partner wants: their next dialog result answers it.
    asked_to_surrender: bool,
    /// Their game shows a list of the partner's Extra Deck (`look`): the next dialog's end is that list's.
    looking: bool,
    /// This person's view of the duel, once it opened, and the duel check's model of their client (`--duel-check`).
    view: Option<Translator>,
    check: Option<crate::duelcheck::ClientModel>,
}

pub struct Table {
    world: Arc<World>,
    hub: Arc<Mutex<Hub>>,
    duel_id: u32,
    rules: Rules,
    plan: TagPlan,
    seats: [Seat; 4],
    /// How the computer plays: by seat, or one for all of a character's duel.
    brains: Vec<Box<dyn Brain>>,
    /// What the computer's characters say (`voices.rs`).
    voices: Option<voices::Voices>,
    /// What each seat's game is to be sent (`flush`), and where the part the engine added last begins.
    out: [Vec<Message>; 4],
    batch: [usize; 4],

    /// Who picks each team's hand and turn order: its first person, none for a team of computers or once they left.
    speakers: [Option<usize>; 2],
    /// The janken's round by team, and its winning team, who picks the turn order.
    hands: [Option<u32>; 2],
    picker: Option<usize>,
    /// Team 0's last janken {result, team 1's hand, team 0's hand}, which the partners', spectators' and replays' screens
    /// play.
    janken: [u32; 3],
    began: bool,
    /// The turn order was taken for the duel to come (once per janken).
    ordered: bool,
    /// Seats in Card Swap between a match's duels, until they are done (0xE).
    swapping: [bool; 4],
    /// When the janken's, the turn order's or Card Swap's countdown has run out (with a grace): `decide_late`.
    janken_by: Option<Instant>,
    order_by: Option<Instant>,
    swap_by: Option<Instant>,

    engine: Option<Engine>,
    /// The team of the engine's first player, and each team's role in play now (0 its leader, 1 its partner).
    first: usize,
    in_play: [usize; 2],
    lp: u32,
    clocks: Option<Clocks>,
    /// The prompt the engine waits on, and the seat it asks.
    waiting_on: Option<(usize, Json)>,
    /// The pause marker waited on, and when its chance passes without the client's answer ([`PAUSE_TIMEOUT`]).
    pause: Option<(u32, Instant)>,
    /// Every engine message since the duel opened: for spectators who come later, and the replay.
    history: Vec<Json>,
    /// The two duelists across from each other as the replay shows them, by team, as they were when the duel opened.
    kept: [crate::duellog::Side; 2],
    /// Each seat's person's `avatar1`, as the duel opened.
    avatars: [Vec<u8>; 4],
    spectators: Vec<watch::Spectator>,
    /// Debug duels (#104, `debug-duels` on when the duel opened): each engine team's `!dev` power, which only an admin's
    /// commands use (the front connection's chat checks).
    dev: Vec<crate::devduel::Runner>,

    /// Duels won so far in the match by team, how many it takes, and how many ended (drawn ones too).
    wins: [u32; 2],
    best_of: u32,
    played: u32,
    /// What each seat did in the match's earlier duels: for titles.
    earlier: [crate::titles::DuelStats; 4],
    over: bool,
    rng: u64,
    /// When the table was made, for [`NO_SHOW`].
    opened: Instant,
    /// What the duel check found wrong (tests).
    pub problems: Vec<String>,
    slow: Option<Duration>,
}

fn team(seat: usize) -> usize {
    seat / 2
}

impl Table {
    /// A duel between the two players who connect for `duel_id`.
    pub fn two_players(world: Arc<World>, hub: Arc<Mutex<Hub>>, duel_id: u32, seed: u64) -> Table {
        Table::new(world, hub, duel_id, TWO_PLAYERS, TagPlan::whoever_comes(), seed)
    }

    /// A tag duel among people (#97): an empty seat is the computer's, who also plays on for whoever leaves.
    pub fn tag(world: Arc<World>, hub: Arc<Mutex<Hub>>, duel_id: u32, plan: TagPlan, seed: u64) -> Table {
        let mut table = Table::new(world, hub, duel_id, TAG_AMONG_PEOPLE, plan, seed);
        for s in 0..4 {
            let TagSeat::Computer { npc, .. } = table.plan.seats[s] else { continue };
            let own = table.world.npc_deck(npc).map(|d| table.world.place_deck(&d)).filter(|d| !d.main.is_empty());
            // The seat of someone who left before the table was made, or a character without a deck now.
            table.seats[s].deck = own.or_else(|| table.any_deck()).unwrap_or_default();
        }
        table
    }

    fn new(world: Arc<World>, hub: Arc<Mutex<Hub>>, duel_id: u32, rules: Rules, plan: TagPlan, seed: u64) -> Table {
        let brains = plan.seats.iter().map(|s| match s {
            // A character's way to play without its hidden powers (Pegasus' sight, the heroes' skills), which are for
            // duels against it alone.
            TagSeat::Computer { npc, .. } => crate::mind::brain(&crate::npc::without_powers(world.npc_styles.get(npc))),
            _ => crate::mind::brain(&Json::Null),
        }).collect();
        let seats = std::array::from_fn(|i| {
            let who = match &plan.seats[i] {
                TagSeat::Player { .. } => Who::Awaited,
                TagSeat::Computer { .. } => Who::Computer,
                TagSeat::Nobody => Who::Nobody,
            };
            Seat { who, deck: Deck::default(), dealt: Deck::default(), entry: DuelEntry::default(), outbox: None, brain: i, gives_up: false, asked_to_surrender: false, looking: false, view: None, check: None }
        });
        Table {
            world, hub, duel_id, rules, plan, seats, brains,
            voices: None,
            out: Default::default(),
            batch: [0; 4],
            speakers: [None; 2],
            hands: [None; 2],
            picker: None,
            janken: [0; 3],
            began: false,
            ordered: false,
            swapping: [false; 4],
            janken_by: None,
            order_by: None,
            swap_by: None,
            engine: None,
            first: 0,
            in_play: [0; 2],
            lp: 0,
            clocks: None,
            waiting_on: None,
            pause: None,
            history: vec![],
            kept: Default::default(),
            avatars: Default::default(),
            spectators: vec![],
            dev: vec![],
            wins: [0; 2],
            best_of: 1,
            played: 0,
            earlier: Default::default(),
            over: false,
            rng: seed | 1,
            opened: Instant::now(),
            problems: vec![],
            slow: None,
        }
    }

    fn here(&self, seat: usize) -> bool {
        self.seats[seat].who == Who::Here
    }

    fn awaits_someone(&self) -> bool {
        self.seats.iter().any(|s| s.who == Who::Awaited)
    }

    /// Seats a player whose duel connection came: their seat, None when there is none for them (any more). Once nobody is
    /// awaited, the janken begins.
    pub fn sit(&mut self, player_id: u32, entry: DuelEntry, outbox: Outbox) -> Option<usize> {
        if self.called_off() { return None }
        let seat = self.plan.seat_for(player_id).filter(|&s| self.seats[s].who == Who::Awaited)?;
        if let TagSeat::Player { id, .. } = &mut self.plan.seats[seat] { *id = player_id }
        self.best_of = self.best_of.max(entry.best_of);
        let s = &mut self.seats[seat];
        s.who = Who::Here;
        s.deck = entry.deck.clone();
        s.entry = entry;
        s.outbox = Some(outbox);
        self.begin();
        self.flush();
        Some(seat)
    }

    /// Whether this player sits here now.
    pub fn seated(&self, player_id: u32) -> bool {
        self.plan.seat_of(player_id).is_some_and(|s| self.here(s))
    }

    /// Every decision of the character's waits `delay` and counts as slow (`YO3_SLOW_NPC`, tests).
    pub(crate) fn slow_decisions(&mut self, delay: Duration) {
        self.slow = Some(delay);
    }

    /// Whatever a seat's client says on its duel connection.
    pub fn handle(&mut self, seat: usize, request: ClientRequest) {
        match request {
            ClientRequest::Hand(hand) => self.hand(seat, hand),
            ClientRequest::Order(order) => self.choose(seat, order),
            ClientRequest::Swapped => self.swapped(seat),
            ClientRequest::Options { auto_place } => self.auto_place(seat, auto_place),
            ClientRequest::Settled(seq) => self.settled(seat, seq, Instant::now()),
            ClientRequest::Look(place) => self.look(seat, place),
            answer => self.answer(seat, answer),
        }
        self.flush();
    }

    /// The seat asked by an engine message: the duelist of its team whose cards are in play. None when it asks nobody.
    fn asked(&self, m: &Json) -> Option<usize> {
        let Ok(Some(ask)) = Ask::lenient(m) else { return None };
        let t = self.team_of(ask.player());
        Some(t * 2 + self.in_play[t])
    }

    /// The table's team of an engine team.
    fn team_of(&self, engine_team: u64) -> usize {
        if engine_team == 0 { self.first } else { 1 - self.first }
    }

    /// The engine's team of a table's team.
    fn engine_team(&self, t: usize) -> u32 {
        u32::from(t != self.first)
    }

    /// Runs the engine from `answer`: everyone is shown what happened, and each prompt goes to the one it asks, a person's
    /// client or the computer's brain, until a person must choose or the duel ends. The clocks follow: a new turn fills
    /// its player's turn clock, and the one waited on has theirs run.
    fn advance(&mut self, mut answer: std::io::Result<Answer>) {
        let now = Instant::now();
        let mut failed = false;
        let (mut repeats, mut answered) = (Repeats::default(), 0);
        self.waiting_on = None;
        self.batch = std::array::from_fn(|s| self.out[s].len());
        if let Some(v) = self.voices.as_mut() { v.begin(); }
        loop {
            answered += 1;
            let mut a = match answer {
                Ok(a) => a,
                Err(e) => {
                    tracing::warn!("rules engine: {e}");
                    failed = true;
                    break;
                }
            };
            for e in &a.errors { tracing::warn!("rules engine: {e}"); }
            self.show(&mut a, now);
            let (true, Some(last)) = (a.status == "await", a.messages.last()) else { break };
            // A debug duel's hidden power answers first (#104).
            let response = if let Some(response) = self.dev.iter_mut().find_map(|d| d.answer(last)) {
                response
            } else {
                let Some(s) = self.asked(last) else { break };
                let response = match self.seats[s].view.as_mut().map(|t| t.prompt(last)) {
                    Some(Prompt::Client(messages)) => {
                        if let Some(recorded) = self.engine.as_ref().and_then(Engine::replay_next) {
                            tracing::info!("duel replay: the recording answered {recorded} to {last}");
                        }
                        self.out[s].extend(messages);
                        self.show_attackers(s, last, false);
                        self.waiting_on = Some((s, last.clone()));
                        break;
                    }
                    // A question this client has no window for.
                    Some(Prompt::Answer(response)) => response,
                    None => {
                        self.show_attackers(s, last, true);
                        self.decide(s, last)
                    }
                };
                if repeats.stuck(last) || answered >= MAX_ANSWERS {
                    tracing::warn!("rules engine: the same prompt again and again ({last}); giving the duel up");
                    failed = true;
                    break;
                }
                response
            };
            let Some(engine) = self.engine.as_mut() else { break };
            answer = engine.respond(response);
        }
        for s in 0..4 { self.latest(s, |part| crate::translate::settle_positions(part)); }
        for w in &mut self.spectators { crate::translate::settle_positions(&mut w.out); }
        if failed { return self.abandon() }
        self.after(now);
    }

    /// Everyone sees what the engine did: each person's client in its own view, the spectators, the computer's brains, the
    /// characters' voices, the duel's history and the clocks.
    fn show(&mut self, a: &mut Answer, now: Instant) {
        // A debug duel's power and its questions are no client's to see (`devduel`); what a command makes reaches everyone
        // as cards from nowhere.
        for runner in self.dev.iter_mut() { a.messages = runner.filter(&a.messages); }
        let creating = self.dev.iter().any(crate::devduel::Runner::running);
        for brain in &mut self.brains { brain.observe(&a.messages); }
        for (out, s) in self.out.iter_mut().zip(self.seats.iter_mut()) {
            if let Some(model) = s.check.as_mut() { model.observe_engine(&a.messages); }
            let Some(t) = s.view.as_mut() else { continue };
            if !self.dev.is_empty() { t.creating(creating); }
            out.extend(t.events(&a.messages));
        }
        for w in &mut self.spectators { w.show(&a.messages, creating); }
        self.history.extend(a.messages.iter().cloned());
        for m in &a.messages {
            let t = self.team_of(m["player"].as_u64().unwrap_or(0));
            match m["type"].as_u64() {
                Some(msg::TAG_SWAP) => self.in_play[t] ^= 1,
                Some(msg::NEW_TURN) => if let Some(c) = self.clocks.as_mut() { c.new_turn(t, now) },
                _ => {}
            }
        }
        if let (Some(v), Some(engine)) = (self.voices.as_mut(), self.engine.as_mut()) {
            v.hear(engine, &self.world, &a.messages, a.status == "await", self.in_play);
        }
    }

    /// The computer's answer for seat `s`, whose brain plays it. A brain that says its decision is slow (a language
    /// model's, `Brain::slow`) gets the steps so far sent before it is asked (#122): everyone sees the turn as it is
    /// decided, and who is thinking, not all of it at the end.
    fn decide(&mut self, s: usize, prompt: &Json) -> Json {
        let brain = self.seats[s].brain;
        let slow = self.brains[brain].slow(prompt);
        if slow {
            self.thinking(s, true);
            self.send_piece();
        }
        let decided = self.engine.as_mut().map(|e| self.brains[brain].decide(e, prompt));
        if slow { self.thinking(s, false); }
        let answer = match decided {
            Some(Ok(answer)) => answer,
            other => {
                tracing::warn!("duel {}: {} has no answer ({:?}); it plays by the simple rules", self.duel_id, self.brains[brain].name(), other.and_then(Result::err));
                self.simple_answer(prompt)
            }
        };
        // A line the model gave with its move (#121) goes to the chat where the events so far end.
        if team(s) == 1 && let Some(v) = self.voices.as_mut() && let Some(text) = self.brains[brain].take_say() { v.say(&text); }
        answer
    }

    /// The simplest answer to a prompt that isn't a person's: when a brain has none.
    fn simple_answer(&mut self, prompt: &Json) -> Json {
        let across = self.seats.iter_mut().filter_map(|s| s.view.as_mut()).find(|t| !t.prompted(prompt));
        match across.map(|t| t.prompt(prompt)) {
            Some(Prompt::Answer(answer)) => answer,
            _ => crate::translate::cpu_answer(prompt),
        }
    }

    /// The monsters seat `s` can attack with at this prompt, for everyone else's swords (`translate::ATTACKERS`).
    fn show_attackers(&mut self, s: usize, prompt: &Json, computer: bool) {
        for (other, (out, seat)) in self.out.iter_mut().zip(&self.seats).enumerate() {
            if other != s { out.extend(seat.view.as_ref().and_then(|t| t.attackers(prompt, computer))); }
        }
        for w in &mut self.spectators { w.show_attackers(prompt, computer); }
    }

    /// The thinking marker (`translate::THINKING`) for seat `s` on every screen.
    fn thinking(&mut self, s: usize, on: bool) {
        let engine_team = u64::from(self.engine_team(team(s)));
        for (out, seat) in self.out.iter_mut().zip(&self.seats) {
            if let Some(t) = &seat.view { out.push(t.thinking(engine_team, on)); }
        }
    }

    /// Sends the steps decided so far. The voices' lines are paced from when the clients will have played the pieces
    /// before.
    fn send_piece(&mut self) {
        for s in 0..4 { self.latest(s, |part| crate::translate::settle_positions(part)); }
        for w in &mut self.spectators { crate::translate::settle_positions(&mut w.out); }
        if let Some(v) = self.voices.as_mut() { v.next_piece(); }
        self.flush();
    }

    /// Works on what the engine added to seat `s`'s messages last, after what was there before it.
    fn latest<R>(&mut self, s: usize, f: impl FnOnce(&mut Vec<Message>) -> R) -> R {
        let from = self.batch[s].min(self.out[s].len());
        let mut part = self.out[s].split_off(from);
        let r = f(&mut part);
        self.out[s].append(&mut part);
        r
    }

    /// The engine stopped: the clocks for whoever it asks, the notes to the chat windows, and the end if this was it.
    fn after(&mut self, now: Instant) {
        let waiting = self.waiting_on.as_ref().map(|(s, _)| *s);
        let result = (0..4).find_map(|s| self.seats[s].view.as_ref().and_then(Translator::result).map(|r| (s, r)));
        if self.clocks.is_some() {
            // The waited-on player's time counts once the client has played what it was just sent, which it says itself
            // (issue #11); nobody's once the duel ended, and the client counts on by itself unless told.
            let held = waiting.map_or(Duration::ZERO, |s| self.latest(s, |part| crate::clock::allowance(part)));
            let settle = self.clocks.as_mut().and_then(|c| {
                if result.is_some() { c.wait_on(None, now) } else { c.wait_after(waiting.map(team), now, held) }
                c.awaiting()
            });
            if let (Some(s), Some((_, seq))) = (waiting, settle) { self.latest(s, |part| crate::clock::mark_settle(part, seq)); }
            self.show_clocks(now);
        }
        self.notes();
        if let Some((s, result)) = result { self.duel_over(ending::winner(team(s), result)); }
        if let Some(v) = self.voices.as_mut() { v.speak(); }
    }

    fn show_clocks(&mut self, now: Instant) {
        let Some(c) = &self.clocks else { return };
        for (s, (out, seat)) in self.out.iter_mut().zip(&self.seats).enumerate() {
            if seat.who == Who::Here { out.push(c.message(team(s), now)); }
        }
        let watched = c.message(self.watched(), now);
        self.tell_spectators(&watched);
    }

    /// `seat`'s client has played the batch with settle marker `seq` (`clock::SETTLED`): the clocks the engine waits on
    /// count from now.
    pub fn settled(&mut self, seat: usize, seq: u32, now: Instant) {
        let asked = self.waiting_on.as_ref().is_some_and(|(s, _)| *s == seat);
        if !self.over && asked && self.clocks.as_mut().is_some_and(|c| c.settled(team(seat), seq, now)) { self.show_clocks(now); }
        self.flush();
    }

    /// A client's answer to its prompt (see [`Translator::request`]): the engine onwards, or more for that client.
    fn answer(&mut self, seat: usize, request: ClientRequest) {
        // Only the duelist asked now may answer: another's client has no window open, whatever it sends. Its stop request
        // is for the next chain chance, whoever is asked now.
        if matches!(request, ClientRequest::DialogResult(_)) && std::mem::take(&mut self.seats[seat].looking) { return }
        if let ClientRequest::DialogResult(button) = request && std::mem::take(&mut self.seats[seat].asked_to_surrender) {
            if !self.over && self.ordered { self.surrender_too(seat, button == 1); }
            return;
        }
        let asked = self.waiting_on.as_ref().is_some_and(|(s, _)| *s == seat);
        if self.over || !(asked || request == ClientRequest::Stop) { return }
        let prompt = self.seats[seat].view.as_mut().and_then(|t| t.request(request));
        self.answered(seat, prompt);
        if !self.over && self.seats[seat].view.as_ref().is_some_and(Translator::conceded) { self.surrender(seat); }
    }

    /// A click on the partner's Extra Deck while they play: its list, which the client shows after what it was sent and
    /// before anything later, so its closing comes before any other answer (`Seat::looking`). Never over a question of
    /// the client's own.
    fn look(&mut self, seat: usize, place: u32) {
        let busy = self.waiting_on.as_ref().is_some_and(|(s, _)| *s == seat) || self.seats[seat].looking || self.seats[seat].asked_to_surrender;
        if self.over || busy { return }
        let Some(list) = self.seats[seat].view.as_mut().and_then(|t| t.partners_extra(place)) else { return };
        self.seats[seat].looking = true;
        self.out[seat].extend(list);
    }

    /// A view's answer to its client: the engine onwards, or the next window of the same choice.
    fn answered(&mut self, seat: usize, prompt: Option<Prompt>) {
        match prompt {
            Some(Prompt::Answer(response)) => self.respond(response),
            Some(Prompt::Client(messages)) => {
                self.notes();
                self.out[seat].extend(messages);
            }
            None => {}
        }
    }

    fn respond(&mut self, response: Json) {
        let Some(engine) = self.engine.as_mut() else { return };
        let answer = engine.respond(response);
        self.advance(answer);
    }

    /// A seat's DUEL OPTIONS auto card placing changed (or was told on entering the field): kept for the next duel of the
    /// match and given to the seat's view.
    fn auto_place(&mut self, seat: usize, on: bool) {
        self.seats[seat].entry.manual_place = !on;
        if let Some(t) = self.seats[seat].view.as_mut() { t.auto_place(on); }
    }

    /// What the duel windows can't say (an option list's texts), to each person's chat window now.
    fn notes(&mut self) {
        for s in 0..4 {
            let notes = self.seats[s].view.as_mut().map(Translator::take_notes).unwrap_or_default();
            for note in notes { self.tell(s, &crate::banter::note_line(&note)); }
        }
    }

    /// Once a second: people who never came, the countdowns before the duel, the duel's clocks, a pause nobody answers.
    pub fn tick(&mut self, now: Instant) {
        if self.called_off() { return }
        if !self.began {
            self.no_shows(now);
        } else if !self.decide_late(now) {
            self.pass_silent_pause(now);
            // The animations' allowance has passed: the clocks run from here.
            if self.clocks.as_mut().is_some_and(|c| c.starting(now)) { self.show_clocks(now); }
            if let Some(t) = self.clocks.as_ref().and_then(|c| c.expired(now)) { self.lose(t, TIME_OUT); }
        }
        self.flush();
    }

    /// The server's own timeout for a pause marker: if the client never answers it, the empty chance passes and the duel
    /// goes on.
    fn pass_silent_pause(&mut self, now: Instant) {
        let (Some((seq, by)), Some((s, _))) = (self.pause, self.waiting_on.as_ref()) else { return };
        if now < by { return }
        let s = *s;
        let Some(prompt) = self.seats[s].view.as_mut().and_then(|t| t.resume(seq)) else { return };
        tracing::warn!("duel {}: no answer to pause marker {seq} in {PAUSE_TIMEOUT:?}; the chance passes", self.duel_id);
        self.answered(s, Some(prompt));
    }

    /// Sends every game what it is to be sent. Always under the table's lock: what the connections make the table do
    /// reaches every game in the one order it happened.
    fn flush(&mut self) {
        if self.out.iter().any(|out| !out.is_empty()) { self.check(); }
        for (seat, out) in self.seats.iter().zip(&mut self.out) {
            let messages = std::mem::take(out);
            let Some(outbox) = &seat.outbox else { continue };
            for m in messages { let _ = outbox.send(m); }
        }
        self.batch = [0; 4];
        self.spectators.retain_mut(watch::Spectator::flush);
        // A pause the client is to answer gets the server's own timeout, once.
        let paused = self.waiting_on.as_ref().and_then(|(s, _)| self.seats[*s].view.as_ref()?.pause());
        if self.pause.map(|(seq, _)| seq) != paused { self.pause = paused.map(|seq| (seq, Instant::now() + PAUSE_TIMEOUT)); }
        // The final moves and LP were checked: the engine's process may go, between a match's duels too.
        if self.over || !self.ordered {
            self.engine = None;
            for s in &mut self.seats { s.check = None; }
        }
    }

    /// With the duel check on, each client's model follows its part and is compared with the engine: an ERROR names where
    /// they differ, once a duel, as every later step would repeat the same difference.
    fn check(&mut self) {
        let Some(engine) = self.engine.as_mut().filter(|_| self.seats.iter().any(|s| s.check.is_some())) else { return };
        for (seat, out) in self.seats.iter_mut().zip(&mut self.out) {
            let Some(model) = seat.check.as_mut() else { continue };
            model.apply_all(out.iter());
            model.checkpoint_into(out);
        }
        let state = match engine.state() {
            Ok(state) => state,
            Err(e) => return tracing::error!("duel check: no engine state: {e}"),
        };
        for (s, seat) in self.seats.iter_mut().enumerate() {
            let problems = seat.check.as_mut().map(|model| model.check(&state)).unwrap_or_default();
            if problems.is_empty() { continue }
            tracing::error!("duel check ({} duel {}, seat {s}): {}", self.rules.recorded, self.duel_id, problems.join(" | "));
            self.problems.push(format!("seat {s}: {}", problems.join(" | ")));
            seat.check = None;
        }
    }

    fn any_deck(&mut self) -> Option<Deck> {
        let npcs: Vec<u32> = self.world.npcs.iter().copied().filter(|id| self.world.npc_deck(*id).is_some()).collect();
        let at = crate::duel::next(&mut self.rng) as usize % npcs.len().max(1);
        npcs.get(at).and_then(|id| self.world.npc_deck(*id)).map(|d| self.world.place_deck(&d))
    }
}

/// What tests look at, and the bot in a person's place.
impl Table {
    /// The seat whose choice the engine waits on.
    pub fn waiting(&self) -> Option<usize> {
        self.waiting_on.as_ref().map(|(s, _)| *s)
    }

    pub fn is_over(&self) -> bool {
        self.over
    }

    /// Every seat the computer plays, plays in `style` from now on (a quick one).
    pub fn play_style(&mut self, style: &Json) {
        for b in &mut self.brains { *b = crate::mind::brain(style) }
    }

    /// The bot answers for the person asked now, whose view stays (the duel check's self-play).
    pub fn play_for_them(&mut self) {
        let Some((s, prompt)) = self.waiting_on.take() else { return };
        let answer = self.decide(s, &prompt);
        self.respond(answer);
        self.flush();
    }

    /// The duel check's model of a seat's client.
    pub fn model(&self, seat: usize) -> Option<&crate::duelcheck::ClientModel> {
        self.seats[seat].check.as_ref()
    }

    /// Whether a seat's own cards are in play now, rather than its partner's.
    pub fn plays(&self, seat: usize) -> bool {
        self.in_play[team(seat)] == seat % 2
    }

    /// Whether a seat picks its zones itself (auto card placing off).
    pub fn manual_place(&self, seat: usize) -> bool {
        self.seats[seat].entry.manual_place
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Every duel is played here: a second loop beside this one, as there once was for each kind of duel, would drift from
    /// it again. What starts a rules engine or answers one is this folder, the engine's own file and the duel check's
    /// self-play.
    #[test]
    fn no_other_code_runs_a_duel() {
        fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() { sources(&path, out) } else if path.extension().is_some_and(|e| e == "rs") { out.push(path) }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        sources(&src, &mut files);
        assert!(files.len() > 40, "the server's sources: {}", files.len());
        for file in files {
            let name = file.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            if ["table/", "duelcheck", "engine.rs"].iter().any(|own| name.starts_with(own)) { continue }
            let text = std::fs::read_to_string(&file).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap_or_default();
            for call in ["Engine::start_house(", ".new_duel_each(", ".new_duel_replayed(", ".respond("] {
                assert!(!code.contains(call), "{name} runs a duel of its own ({call}): give the table a rule instead");
            }
        }
    }

    #[test]
    fn a_match_keeps_its_final_model_until_the_last_batch_is_checked() {
        let hub = Arc::new(Mutex::new(Hub::default()));
        let mut table = Table::two_players(Arc::new(World::new(vec![])), hub, 1, 1);
        for player in [1, 2] {
            let (outbox, _) = tokio::sync::mpsc::unbounded_channel();
            table.sit(player, DuelEntry { best_of: 3, ..DuelEntry::default() }, outbox).expect("a seat");
        }
        for s in [0, 2] { table.seats[s].check = Some(crate::duelcheck::ClientModel::new(0, Default::default())); }
        table.ordered = true;
        table.duel_over(Some(0));
        assert!([0, 2].iter().all(|&s| table.seats[s].check.is_some()), "the final LP and moves still need checking");
        table.flush();
        assert!(!table.over && table.seats.iter().all(|s| s.check.is_none()), "and then the next duel has its own");
    }
}
