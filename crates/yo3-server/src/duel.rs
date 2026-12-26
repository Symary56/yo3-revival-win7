//! Duel server: the connection DuelManager (0x50F690) opens at the address in the 0x22C4 push.
//!
//! Both directions are key/value messages carrying a duelRequestName; see "Duel connection" in
//! `docs/protocol.md`. The server drives the duel with engine commands, which the client's scenes
//! pop one at a time. This file is the connection: who it is, the table it sits at or watches, and the words
//! both ends speak. Every duel itself, whoever plays, runs at a table (`table/`).
use crate::lock::Locked;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use yo3_proto::{Message, Packet, Value};

use crate::front::{Deck, DuelEntry, Hub, Outbox, World};
use crate::table::{DISCONNECTED, Shared, Table};
use crate::translate::Translator;
use crate::wire::{cmd, request, result, zone};

/// Request id of the server's duel messages. A guess: the pump (0x5233A0) reads only
/// duelRequestName, and treats a negative id as a lost connection.
pub const SERVER_DUEL: u32 = 0x200D;
/// The client's first message on the duel connection, {player_id, autoSet} (0x50FAD1).
const ENTER: u32 = 0x200A;
/// A spectator's first message on the duel connection (DuelManager's watching state 0x50F320), instead of ENTER.
const WATCH: u32 = 0x1838;
/// Every later client message (0x49F990), told apart by duelRequestName.
const CLIENT_DUEL: u32 = 0x200C;


/// Turn order as the janken commands give it: 1 first, 2 second.
pub(crate) const FIRST: u32 = 1;
pub(crate) const SECOND: u32 = 2;

/// Engine players: the client is player 0 (setup PlayerNum), the CPU player 1.
pub(crate) const CLIENT: u32 = 0;
pub(crate) const CPU: u32 = 1;

/// The server's clock check for every duel (once a second, and in tests at any `now`). A table that is busy (its lock is
/// held, say by an engine call or a language model's answer) is skipped until the next second; one that panicked, under
/// its lock or in this very check, ends its duel as a draw and goes, so one bad table never stops the others' clocks.
pub fn tick_tables(hub: &Arc<Mutex<Hub>>, now: Instant) {
    // Collected first: a table locks the hub.
    let tables = hub.locked().every_table();
    for (id, table) in tables { tick_table(hub, id, &table, now) }
}

/// One table's part of [`tick_tables`]. The server gives each table a thread of its own, so a computer that takes its
/// time in here (after a player's pause ran out, say) holds up nobody else's clock.
pub fn tick_table(hub: &Arc<Mutex<Hub>>, id: Option<u32>, table: &crate::table::Shared, now: Instant) {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::TryLockError;
    let fine = match table.try_lock() {
        Ok(mut t) => catch_unwind(AssertUnwindSafe(|| t.tick(now))).is_ok(),
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Poisoned(_)) => false,
    };
    if fine { return }
    tracing::error!("duel {id:?}: its table panicked; the duel ends as a draw");
    let _ = catch_unwind(AssertUnwindSafe(|| table.locked().abort()));
    if let Some(id) = id { hub.locked().end_match(id, None); }
}

/// The duel prompt ids that name the server's texts: `TEXT_IDS + slot`, slots used in turn. The client's table
/// (data manager +8, vector at +0x84) is a few hundred texts long; the DLL answers only ids past its end, and the
/// Select dialog keeps 14 bits of a label's id (0x4C592E), so they sit at the top of that range.
pub const TEXT_IDS: u32 = 0x3F00;
pub const TEXT_SLOTS: u32 = 0x100;
/// The most UTF-16 units of one text: a message is built in a 1024-unit buffer (0x519870).
const TEXT_MAX: usize = 400;

/// A text for the duel prompt id `TEXT_IDS + slot`, sent before the dialog that names it. The client's dialogs show
/// HTML (Flash htmlText), so markup characters are escaped; `@n…@0` colours as in the client's own texts.
pub fn text_message(slot: u32, text: &str) -> Message {
    let (mut escaped, mut units) = (String::new(), 0);
    for c in text.chars().filter(|&c| c != '\0') {
        let mut one = [0; 4];
        let piece = match c {
            '<' => "&lt;",
            '>' => "&gt;",
            '&' => "&amp;",
            c => &*c.encode_utf8(&mut one),
        };
        units += piece.encode_utf16().count();
        if units > TEXT_MAX {
            break;
        }
        escaped.push_str(piece);
    }
    Message::reply(SERVER_DUEL)
        .with("duelRequestName", Value::U32(request::REVIVAL_TEXT))
        .with("slot", Value::U32(slot))
        .with("text", Value::text(&escaped))
}

/// An engine command, as pump case 0x11 reads it.
pub fn command(id: u32, params: [u32; 4]) -> Message {
    let m = Message::reply(SERVER_DUEL).with("duelRequestName", Value::U32(request::ENGINE_COMMAND)).with("id", Value::U32(id));
    params.iter().zip(["param1", "param2", "param3", "param4"]).fold(m, |m, (v, k)| m.with(k, Value::U32(*v)))
}

/// The commands each card offers, as {place, command bits} (pump case 0x12), then the other flags as {key,
/// value} bytes (the phase panel reads key = button 0 DP .. 5 EP, value != 0 = enabled; 0x501C00). Places are
/// `player | zone << 8 | index << 16`; bit n is the menu entry n (see [`CardCommand`]).
pub fn command_data(cards: &[(u32, u32)], flags: &[(u8, u8)]) -> Message {
    let mut data: Vec<u8> = cards.iter().flat_map(|(place, bits)| place.to_be_bytes().into_iter().chain(bits.to_be_bytes())).collect();
    data.extend(flags.iter().flat_map(|(k, v)| [*k, *v]));
    Message::reply(SERVER_DUEL)
        .with("duelRequestName", Value::U32(request::COMMAND_DATA))
        .with("comIDsize", Value::U32(cards.len() as u32))
        .with("helpIDsize", Value::U32(0))
        .with("otherFlagSize", Value::U32(flags.len() as u32))
        .with("COMIDDATA", Value::Bin(data))
}

/// A command the player chose from a card's menu (client duelRequestName 2). `command` is the bit
/// number: 0 Attack, 1 See Details, 2 Special Summon, 3 Activate Effect, 4 Summon, 5 Flip Summon,
/// 6 and 7 Set, 8 to Attack Position, 9 to Defence Position, 10 Surrender, 11 Confirm, 12 Draw,
/// 13 Shuffle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardCommand {
    pub command: u32,
    pub player: u32,
    pub zone: u32,
    pub index: u32,
}

impl CardCommand {
    pub fn from_message(m: &Message) -> Option<CardCommand> {
        let int = |k| m.get(k).and_then(Value::as_u32);
        if m.request() != Some(CLIENT_DUEL) || int("duelRequestName") != Some(request::CARD_COMMAND) {
            return None;
        }
        Some(CardCommand { command: int("CommandID")?, player: int("player")?, zone: int("position")?, index: int("index")? })
    }
}

/// A client message on the duel connection (request 0x200C), by its duelRequestName ([`request`]). Read here once;
/// the table acts on it, and [`Translator::request`] answers the ones that are answers to the engine's prompts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClientRequest {
    /// A card menu entry (2).
    Command(CardCommand),
    /// A phase button {phase} (3): 0 DP .. 5 EP.
    Phase(u32),
    /// A closing dialog's result {DLGResult} (4): its button, or a card list's number of picks.
    DialogResult(u32),
    /// The field's right-click (5), while the command map's other flag 6 is set.
    RightClick,
    /// A card list's pick {index: its list position} (7); the first pick's own message (6) is not read.
    Pick(u32),
    /// The janken hand {selectHand} (0xC): 0 rock, 1 scissors, 2 paper.
    Hand(u32),
    /// First or second {choice} (0xD): [`FIRST`] or [`SECOND`].
    Order(u32),
    /// Card Swap is done (0xE).
    Swapped,
    /// The duel options {autoSet} (0xF): auto card placing.
    Options { auto_place: bool },
    /// The connection DLL's settle answer {seq} (`clock::SETTLED`).
    Settled(u32),
    /// The connection DLL's stop request (`request::REVIVAL_STOP`): the next chain chance asks, whatever it holds.
    Stop,
    /// The connection DLL's answer to pause marker {seq} (`request::REVIVAL_CAUGHT_UP`): the client has caught up.
    CaughtUp(u32),
}

impl ClientRequest {
    pub fn of(m: &Message) -> Option<ClientRequest> {
        let int = |k| m.get(k).and_then(Value::as_u32);
        if m.request() != Some(CLIENT_DUEL) {
            return None;
        }
        Some(match int("duelRequestName")? {
            request::CARD_COMMAND => ClientRequest::Command(CardCommand::from_message(m)?),
            request::PHASE_BUTTON => ClientRequest::Phase(int("phase")?),
            request::DIALOG_RESULT => ClientRequest::DialogResult(int("DLGResult")?),
            request::RIGHT_CLICK => ClientRequest::RightClick,
            request::PICK => ClientRequest::Pick(int("index")?),
            request::SELECT_HAND => ClientRequest::Hand(int("selectHand").unwrap_or(0) % 3),
            request::SELECT_FIRST => ClientRequest::Order(if int("choice") == Some(SECOND) { SECOND } else { FIRST }),
            request::SWAPPED => ClientRequest::Swapped,
            request::DUEL_OPTIONS => ClientRequest::Options { auto_place: int("autoSet") != Some(0) },
            crate::clock::SETTLED => ClientRequest::Settled(int("seq").unwrap_or(0)),
            request::REVIVAL_STOP => ClientRequest::Stop,
            request::REVIVAL_CAUGHT_UP => ClientRequest::CaughtUp(int("seq")?),
            _ => return None,
        })
    }
}

/// The setup message: who goes first, and both decks' sizes.
/// The translator of an NPC duel: `decks` are the player's and the NPC's main decks (CARD_Prop rows), and the NPC's
/// hidden cards (deck, hand, extra deck, face-down) reach the client without their rows, as a player opponent's do.
/// The client shows any card it has a row for, face-down or not (the attack-target window, the card panel).
pub fn npc_translator(first: u32, decks: [&[u16]; 2], cards: HashMap<u16, crate::translate::CardStats>) -> (Translator, Vec<Message>) {
    Translator::against_player(first, decks, cards)
}

pub(crate) fn setup(first: u32, mine: &Deck, theirs: &Deck) -> Message {
    let len = |cards: &Vec<u16>| cards.len() as u32;
    // PlayerType: 0 for the client, 1 for the CPU (meaning unknown, a guess).
    [
        ("FirstPlayer", first),
        ("PlayerNum", CLIENT),
        ("PlayerType001", 0),
        ("PlayerType002", 1),
        ("MainDeckNum001", len(&mine.main)),
        ("MainDeckNum002", len(&theirs.main)),
        ("ExtraDeckNum001", len(&mine.extra)),
        ("ExtraDeckNum002", len(&theirs.extra)),
    ]
    .into_iter()
    .fold(Message::reply(SERVER_DUEL).with("duelRequestName", Value::U32(request::DUEL_SETUP)), |m, (k, v)| m.with(k, Value::U32(v)))
}

/// The deck and extra deck piles of both players, from the setup's counts: after the setup and before any draw.
pub(crate) fn piles() -> [Message; 4] {
    [(CLIENT, zone::DECK), (CPU, zone::DECK), (CLIENT, zone::EXTRA), (CPU, zone::EXTRA)].map(|(player, zone)| command(cmd::DECK_RESET, [player, zone, 0, 0]))
}

/// A replay's pile counts (`cmd::PILE_COUNT`): with no setup message the piles would be drawn empty (#101).
pub(crate) fn pile_counts(decks: [&Deck; 2]) -> [Message; 4] {
    let len = |cards: &Vec<u16>| cards.len() as u32;
    [(CLIENT, zone::DECK, len(&decks[0].main)), (CPU, zone::DECK, len(&decks[1].main)), (CLIENT, zone::EXTRA, len(&decks[0].extra)), (CPU, zone::EXTRA, len(&decks[1].extra))]
        .map(|(player, zone, count)| command(cmd::PILE_COUNT, [player, zone, count, 0]))
}

/// The janken {result, the opponent's hand, own hand} as the player who went first saw it, given as seat 0's (or the
/// player's) was: `lead_saw_it` when that player is the one who went first.
pub fn lead_janken([result, theirs, mine]: [u32; 3], lead_saw_it: bool) -> [u32; 3] {
    if lead_saw_it { [result, theirs, mine] } else { [[0, 2, 1][result as usize % 3], mine, theirs] }
}

/// The commands of a duel's replay (`duellog.rs`): the duel from the side of the player who went first (the first
/// deck), from the janken through the card table and the duel's events to the match's end, every card with its row
/// (Konami's replays hide no card: no card table entry with row 0 in 227 original logs, so both hands show). `history`
/// is every engine message of the duel.
pub fn replay_commands(world: &World, decks: [&Deck; 2], janken: [u32; 3], lp: u32, history: &[serde_json::Value]) -> Vec<[u32; 6]> {
    tag_replay_commands(world, decks, None, janken, lp, history)
}

/// A tag duel's partners for its replay, by replay seat (the one who went first, then the other): each partner's (main,
/// extra) rows, and each seat's (leader's name, partner's name, partner's face) for the connection DLL's 0x5F2. Seat 1,
/// going second, starts with its partner's cards in play, as the engine played it.
pub struct ReplayTag {
    pub partners: [(Vec<u16>, Vec<u16>); 2],
    pub faces: Option<[(String, String, u32); 2]>,
}

/// [`replay_commands`] for a duel that may be a tag duel: with `tag`, the partners' cards come in at each MSG_TAG_SWAP
/// and the 0x5F2s say who plays, as in the duel (the names' texts are not kept: the DLL names them in a replay).
pub fn tag_replay_commands(world: &World, decks: [&Deck; 2], tag: Option<&ReplayTag>, janken: [u32; 3], lp: u32,
                           history: &[serde_json::Value]) -> Vec<[u32; 6]> {
    let view = world.card_view();
    let (mut translator, table) = Translator::new(CLIENT, [&decks[0].main, &decks[1].main], view.cards.clone());
    translator.tokens(world.token_rows.clone());
    translator.tuners(view.tuners.clone());
    let [result, theirs, mine] = janken;
    let mut messages = vec![
        command(cmd::JANKEN_BEGIN, [0; 4]),
        command(cmd::JANKEN_RESOLVE, [result, theirs, mine, 0]),
        command(cmd::FIRST_BEGIN, [0; 4]),
        command(cmd::FIRST_RESOLVE, [FIRST, 0, 0, 0]),
    ];
    messages.extend(table);
    messages.extend(translator.extra_decks([&decks[0].extra, &decks[1].extra]));
    if let Some(t) = tag {
        translator.partners([(&t.partners[0].0, &t.partners[0].1), (&t.partners[1].0, &t.partners[1].1)]);
        translator.partner_first(1);
        if let Some(faces) = &t.faces {
            translator.tag_faces(faces.clone());
        }
    }
    messages.extend(translator.opening(lp));
    messages.extend(pile_counts(decks));
    messages.extend(piles());
    messages.extend(translator.tag_opening());
    messages.extend(translator.events(history));
    // The match's end for the leading player, which takes a watching client's DuelResult out of the duel.
    messages.push(command(cmd::MATCH_END, [translator.result().unwrap_or(3), 0, 0, 0]));
    crate::duellog::commands(&messages)
}

/// Fisher-Yates.
pub(crate) fn shuffle(rng: &mut u64, cards: &mut [u16]) {
    for i in (1..cards.len()).rev() {
        let j = (next(rng) % (i as u64 + 1)) as usize;
        cards.swap(i, j);
    }
}

/// xorshift64*
pub(crate) fn next(rng: &mut u64) -> u64 {
    *rng ^= *rng >> 12;
    *rng ^= *rng << 25;
    *rng ^= *rng >> 27;
    rng.wrapping_mul(0x2545_F491_4F6C_DD1D)
}
/// One client's duel connection: at its seat of a table, or watching one.
pub struct DuelSession {
    world: Arc<World>,
    hub: Arc<Mutex<Hub>>,
    identity: Option<crate::auth::Identity>,
    /// The address this connection comes from, which must be the one of the front connection that brought the deck.
    peer: Option<std::net::IpAddr>,
    /// What a table made for this connection starts its random numbers with.
    rng: u64,
    /// The connection's outbox. Without one (tests) [`DuelSession::handle`] returns what the table sent.
    outbox: Outbox,
    inbox: Option<tokio::sync::mpsc::UnboundedReceiver<Message>>,
    /// The player, from 0x200A, and their seat.
    player_id: Option<u32>,
    table: Option<(Shared, usize)>,
    /// Nothing it sends matters any more: it watches a duel, or its duel was refused or over before it sat.
    closed: bool,
    slow_decisions: Option<Duration>,
}

impl Drop for DuelSession {
    fn drop(&mut self) {
        let Some((table, seat)) = self.table.take() else { return };
        table.locked().leave(seat);
        if let Some(id) = self.player_id { self.hub.locked().left_table(id, &table); }
    }
}

impl DuelSession {
    /// A session whose table, if it is the one to make it, follows `seed`.
    pub fn new(world: Arc<World>, hub: Arc<Mutex<Hub>>, seed: u64) -> DuelSession {
        let (outbox, inbox) = tokio::sync::mpsc::unbounded_channel();
        DuelSession {
            world, hub, outbox,
            inbox: Some(inbox),
            identity: None,
            peer: None,
            rng: seed | 1,
            player_id: None,
            table: None,
            closed: false,
            slow_decisions: crate::mind::slow_from_env(),
        }
    }

    /// The address this connection comes from: a duel entry brought by a front connection from another address is not
    /// claimed by it (0x200A names the player, and anyone can name anyone).
    pub fn with_peer(mut self, peer: std::net::IpAddr) -> DuelSession {
        self.peer = Some(peer);
        self
    }

    pub fn with_identity(mut self, identity: crate::auth::Identity) -> DuelSession {
        self.identity = Some(identity);
        self
    }

    /// Every NPC decision of this duel waits `delay` and counts as slow, so its turn is sent in pieces (#122).
    pub fn with_slow_decisions(mut self, delay: Duration) -> DuelSession {
        self.slow_decisions = Some(delay);
        self
    }

    /// The connection's outbox, through which its table reaches this client.
    pub fn with_outbox(mut self, outbox: Outbox) -> DuelSession {
        (self.outbox, self.inbox) = (outbox, None);
        self
    }

    /// Handles one client packet. What its table sends goes through the outbox, in the order the duel happened; only a
    /// refusal is returned.
    pub fn handle(&mut self, packet: &Packet) -> Vec<Message> {
        let mut out = self.respond_to(packet);
        if let Some(inbox) = self.inbox.as_mut() { out.extend(std::iter::from_fn(|| inbox.try_recv().ok())); }
        out
    }

    fn respond_to(&mut self, packet: &Packet) -> Vec<Message> {
        let Packet::Message(msg) = packet else { return vec![] };
        if self.closed { return vec![] }
        match msg.request() {
            Some(WATCH) => self.watch(msg),
            Some(ENTER) => return self.enter(msg),
            _ => if let (Some((table, seat)), Some(request)) = (&self.table, ClientRequest::of(msg)) { table.locked().handle(*seat, request) },
        }
        vec![]
    }

    /// A spectator: the table's catch-up, then every event of the duel. Only a duel its host opened to watchers (the
    /// front's 0x1838 asks the same).
    fn watch(&mut self, msg: &Message) {
        let table = msg.get("duel_id").and_then(Value::as_u32).and_then(|id| self.hub.locked().watchable_table(id));
        let Some(table) = table.filter(|_| self.table.is_none()) else { return };
        self.closed = true;
        table.locked().watch(self.outbox.clone());
    }

    /// The player sits down for the duel they brought a deck for on their front connection.
    fn enter(&mut self, msg: &Message) -> Vec<Message> {
        let int = |k| msg.get(k).and_then(Value::as_u32);
        // Once per duel connection (0x50F690): a second ENTER would sit the same player again.
        if self.player_id.is_some() {
            tracing::warn!("a second duel entry on one duel connection (player {:?}); ignored", int("player_id"));
            return vec![];
        }
        let Some(player_id) = int("player_id") else { return vec![] };
        let entry = self.hub.locked().duel_entry(player_id);
        if entry.as_ref().is_some_and(|e| e.identity != self.identity) || (self.identity.is_some() && entry.is_none()) {
            tracing::warn!("duel entry does not belong to the authenticated launcher session; closed");
            self.closed = true;
            return vec![];
        }
        if let (Some(e), Some(peer)) = (&entry, self.peer) && e.peer.is_some_and(|brought_by| brought_by != peer) {
            tracing::warn!("duel connection from {peer} named player {player_id}, whose deck came from {:?}; closed", e.peer);
            self.closed = true;
            return vec![];
        }
        self.player_id = Some(player_id);
        let sat = entry.is_some_and(|mut entry| {
            entry.manual_place = int("autoSet") == Some(0);
            if let Some(rows) = &self.world.test_deck { entry.deck.main = rows.iter().copied().cycle().take(40).collect(); }
            if let Some(rows) = &self.world.test_extra { entry.deck.extra = rows.clone(); }
            self.sit(player_id, entry)
        });
        if sat { return vec![] }
        // Nothing to open after the janken: no duel entry, no deck for that NPC (a server without the game's data), the
        // match is over (the other player left before this one connected), or the computer plays the seat. Told and sent
        // back now, rather than a janken and turn order with no duel after.
        tracing::warn!("duel connection of player {player_id}: no duel to sit down for; cancelled");
        self.hub.locked().cancel_for(player_id);
        self.closed = true;
        vec![command(cmd::DUEL_END, [result::WON, DISCONNECTED, 0, 0])]
    }

    /// Sits the player at the duel's table, made by whoever connects first; false when there is no seat for them.
    fn sit(&mut self, player_id: u32, entry: DuelEntry) -> bool {
        let Some(table) = self.table_for(player_id, &entry) else { return false };
        let duel_id = entry.duel_id;
        let mut t = table.locked();
        if let Some(delay) = self.slow_decisions { t.slow_decisions(delay); }
        let Some(seat) = t.sit(player_id, entry, self.outbox.clone()) else {
            // A second connection of somebody who sits here already is none of the duel's business.
            let known = t.seated(player_id);
            if known { self.closed = true }
            return known;
        };
        drop(t);
        self.hub.locked().sat_down(player_id, duel_id, &table, seat, self.world.settings.now().debug_duels);
        self.table = Some((table, seat));
        true
    }

    fn table_for(&mut self, player_id: u32, entry: &DuelEntry) -> Option<Shared> {
        let (world, hub) = (self.world.clone(), self.hub.clone());
        let shared = |table| Arc::new(Mutex::new(table));
        let Some(duel_id) = entry.duel_id else { return Table::against_character(world, hub, player_id, entry, self.rng).map(shared) };
        let seed = next(&mut self.rng);
        let (known, plan) = { let hub = self.hub.locked(); (hub.tables.get(&duel_id).cloned(), hub.tag_plan(duel_id)) };
        known.or_else(|| {
            // Made outside the hub's lock (a tag duel's seats bring their decks); two connections at once keep the first.
            let new = shared(match plan {
                Some(plan) => Table::tag(world, hub, duel_id, plan, seed),
                None => Table::two_players(world, hub, duel_id, seed),
            });
            let mut hub = self.hub.locked();
            // The match is over already: a table made now would stay for good.
            (!hub.ended(duel_id)).then(|| hub.tables.entry(duel_id).or_insert(new).clone())
        })
    }
}

/// Whether the player's duel against the computer has Destiny Draw (#71): the host's `destiny-draw` is on and the duel is a casual one against
/// the computer (an NPC duel), not a duel between players (they never start through `engine_opening`), an official
/// or user event's match (it has a duel id) or an Ultimate Match's computer match.
pub fn destiny_draw_applies(on: bool, entry: &DuelEntry) -> bool {
    on && entry.npc_id.is_some() && entry.cpu_match.is_none() && entry.duel_id.is_none() && entry.opponent.is_none()
}

/// The engine's Destiny Draw skill for a player whose Deck holds the Destiny cards `destiny` (Konami ids,
/// `card_tags::destiny_cids`), against the computer or another player alike; none without any. `waits`: a tag duelist whose
/// cards are their team's partner's as the engine starts (`Engine::tag_partners`).
pub fn destiny_skill(destiny: &[u16], waits: bool) -> Option<String> {
    let cids = destiny.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    (!destiny.is_empty()).then(|| format!("destiny_draw{}:{cids}", if waits { "_partner" } else { "" }))
}

/// The engine's skill for The True Name's echo (Destiny Draw's): the player's card name declaration for The True Name
/// carries the Konami id of the top card of their Deck (`echo`), which the chat gives as a riddle
/// (`translate::echo_line`) and the bot names.
pub const TRUE_NAME_ECHO: &str = "true_name_echo";

/// What the duel's chat window tells that player at the start.
pub fn destiny_note(destiny: &[u16]) -> &'static str {
    if destiny.is_empty() { crate::engine::DESTINY_NO_CARDS_NOTE } else { crate::engine::DESTINY_NOTE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    #[test]
    fn destiny_draw_comes_only_from_destiny_cards_and_says_so_without_any() {
        assert_eq!(destiny_skill(&[4041, 5526], false).as_deref(), Some("destiny_draw:4041,5526"));
        assert_eq!(destiny_skill(&[4041], true).as_deref(), Some("destiny_draw_partner:4041"), "a tag duelist whose cards wait");
        assert_eq!(destiny_skill(&[], false), None);
        assert_eq!(destiny_note(&[4041]), crate::engine::DESTINY_NOTE);
        assert_eq!(destiny_note(&[]), crate::engine::DESTINY_NO_CARDS_NOTE);
    }

    #[test]
    fn destiny_draw_is_for_casual_duels_against_the_computer_only() {
        let npc = DuelEntry { npc_id: Some(3), ..DuelEntry::default() };
        assert!(destiny_draw_applies(true, &npc));
        assert!(!destiny_draw_applies(false, &npc), "off by default");
        assert!(!destiny_draw_applies(true, &DuelEntry { cpu_match: Some(9), ..npc.clone() }), "an Ultimate Match's computer");
        assert!(!destiny_draw_applies(true, &DuelEntry { duel_id: Some(9), ..npc.clone() }), "an event's duel");
        assert!(!destiny_draw_applies(true, &DuelEntry { opponent: Some(2), ..DuelEntry::default() }), "a duel between players");
        assert!(!destiny_draw_applies(true, &DuelEntry::default()), "Auto Duel");
    }

    fn message(id: u32, fields: &[(&str, u32)]) -> Packet {
        Packet::Message(fields.iter().fold(Message::reply(id), |m, (k, v)| m.with(k, Value::U32(*v))))
    }

    /// 1001 and 1002 seated at the table of duel 7, with what each was pushed.
    type Seat = (DuelSession, tokio::sync::mpsc::UnboundedReceiver<Message>);

    fn seated() -> (Arc<Mutex<Hub>>, [Seat; 2]) {
        let world = Arc::new(World::new((1..=20).collect()));
        let hub = Arc::new(Mutex::new(Hub::default()));
        let seats = [(1001, 1002), (1002, 1001)].map(|(me, them)| {
            let entry = DuelEntry { duel_id: Some(7), opponent: Some(them), best_of: 1, ..DuelEntry::default() };
            hub.locked().enter_duel(me, entry);
            let (tx, rx) = unbounded_channel();
            let mut session = DuelSession::new(world.clone(), hub.clone(), 3).with_outbox(tx);
            session.handle(&message(ENTER, &[("player_id", me), ("autoSet", 1)]));
            (session, rx)
        });
        (hub, seats)
    }

    fn ended_as_draw(rx: &mut tokio::sync::mpsc::UnboundedReceiver<Message>) -> bool {
        std::iter::from_fn(|| rx.try_recv().ok())
            .any(|m| m.get("id") == Some(&Value::U32(cmd::DUEL_END)) && m.get("param1") == Some(&Value::U32(result::DRAW)))
    }

    #[test]
    fn a_seats_auto_card_placing_follows_its_duel_options() {
        // ENTER's autoSet (seated() sends 1: on), then the duel options 0xF {player, autoSet} as the player changes it.
        let (hub, [(mut a, _ra), (_b, _rb)]) = seated();
        let table = hub.locked().tables.get(&7).cloned().expect("the table");
        assert!(!table.locked().manual_place(0));
        let options = |on| message(CLIENT_DUEL, &[("duelRequestName", request::DUEL_OPTIONS), ("player", 0), ("autoSet", on)]);
        a.handle(&options(0));
        assert!(table.locked().manual_place(0));
        a.handle(&options(1));
        assert!(!table.locked().manual_place(0));
    }

    #[test]
    fn a_poisoned_hub_does_not_stop_the_clock() {
        let (hub, _seats) = seated();
        let h = hub.clone();
        let _ = std::thread::spawn(move || {
            let _held = h.lock().unwrap();
            panic!("a bug under the hub lock");
        })
        .join();
        assert!(hub.is_poisoned());
        tick_tables(&hub, std::time::Instant::now());
        tick_tables(&hub, std::time::Instant::now());
    }

    #[test]
    fn a_table_that_panicked_ends_its_duel_and_the_others_keep_running() {
        let (hub, [(_a, mut rx_a), (_b, mut rx_b)]) = seated();
        let table = hub.locked().tables.get(&7).cloned().expect("the table");
        let t = table.clone();
        let _ = std::thread::spawn(move || {
            let _held = t.lock().unwrap();
            panic!("a bug under the table lock");
        })
        .join();
        assert!(table.is_poisoned());
        tick_tables(&hub, std::time::Instant::now());
        assert!(hub.locked().tables.is_empty(), "the broken table is dropped");
        assert!(ended_as_draw(&mut rx_a) && ended_as_draw(&mut rx_b), "both seats are told");
        // The clock task goes on.
        tick_tables(&hub, std::time::Instant::now());
    }

    #[test]
    fn a_table_that_is_busy_is_skipped_not_waited_for() {
        let (hub, _seats) = seated();
        let table = hub.locked().tables.get(&7).cloned().expect("the table");
        let _busy = table.lock().unwrap();
        // Would block forever on a plain lock (this thread holds it).
        tick_tables(&hub, std::time::Instant::now());
        assert!(hub.locked().tables.contains_key(&7));
    }
}
