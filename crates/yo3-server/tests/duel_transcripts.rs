//! Every kind of duel played to its end through the duel connection, by clients that answer at random from a seed: what
//! each game was sent, in order, is the duel's transcript. A change to how duels are run (not to what they send) must
//! leave every transcript as it was: `YO3_TRANSCRIPTS=DIR` writes them, for `diff -r` between two builds'
//! (docs/development.md). Each duel is played twice: a transcript that differs from itself compares nothing. Skipped
//! unless engine/fetch.sh has run.
mod common;

use std::collections::HashMap;
use std::fmt::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::{Client, Server, req_with};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use yo3_proto::{Message, Packet, Value};
use yo3_server::duel::DuelSession;
use yo3_server::duelcheck::selfplay;
use yo3_server::front::{Deck, DuelEntry, REVIVAL_TAG, World};
use yo3_server::wire::{cmd, dialog, flag, menu, request, zone};

const CHAT: u32 = 0x2455;
/// The most requests one duel takes before its first player gives up.
const LONG: usize = 700;

fn int(m: &Message, k: &str) -> u32 {
    m.get(k).and_then(Value::as_u32).unwrap_or(0)
}

fn is(m: &Message, id: u32) -> bool {
    int(m, "duelRequestName") == request::ENGINE_COMMAND && int(m, "id") == id
}

/// The requests one choice of a player sends: duelRequestName and fields.
type Choice = Vec<(u32, Vec<(&'static str, u32)>)>;

/// One game: its duel connection, its front connection, and what its screen offers now.
struct Game {
    player: u32,
    duel: Option<DuelSession>,
    inbox: UnboundedReceiver<Message>,
    front: Client,
    map: Vec<(u32, u32)>,
    phases: Vec<u32>,
    /// The command map as it was sent last.
    data: Vec<u8>,
    /// The dialog that is open: its kind (a card list: None) and how many entries it lists.
    dialog: Option<(Option<u32>, u32)>,
    listed: u32,
    /// What to answer at once (the connection DLL's part): settle and pause markers.
    markers: Vec<(u32, u32)>,
    offers: bool,
    /// When it was last asked something, by the transcript's length: whoever was asked last is the one to act.
    asked: usize,
    ends: Vec<u32>,
    /// Card Swap is open between a match's duels.
    swapping: bool,
    watching: bool,
}

struct Play {
    server: Server,
    games: Vec<Game>,
    rng: u64,
    log: String,
    identity: Option<yo3_server::auth::Identity>,
}

impl Play {
    fn new(world: World, seed: u64) -> Play {
        Play { server: Server::with_world(world), games: vec![], rng: seed | 1, log: String::new(), identity: None }
    }

    fn roll(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % n.max(1) as u64) as usize
    }

    /// A game on the map; its duel connection comes with [`connect`](Self::connect).
    fn join(&mut self, player: u32) {
        let front = self.server.join(player, &format!("Duelist {player}"));
        self.games.push(Game { player, duel: None, inbox: unbounded_channel().1, front, map: vec![], phases: vec![], data: vec![], dialog: None, listed: 0,
            markers: vec![], offers: false, asked: 0, ends: vec![], swapping: false, watching: false });
    }

    fn enter(&mut self, player: u32, entry: DuelEntry) {
        self.server.hub.lock().unwrap().enter_duel(player, entry);
    }

    fn connect(&mut self, g: usize, seed: u64, auto_set: u32) {
        let (tx, rx) = unbounded_channel();
        let player = self.games[g].player;
        self.games[g].inbox = rx;
        let duel = DuelSession::new(self.server.world.clone(), self.server.hub.clone(), seed).with_outbox(tx);
        self.games[g].duel = Some(match self.identity { Some(who) => duel.with_identity(who), None => duel });
        self.packet(g, &req_with(0x200A, &[("player_id", Value::U32(player)), ("autoSet", Value::U32(auto_set))]));
    }

    /// Someone comes to watch duel `id`.
    fn watch(&mut self, g: usize, id: u32) {
        let (tx, rx) = unbounded_channel();
        self.games[g].inbox = rx;
        self.games[g].watching = true;
        self.games[g].duel = Some(DuelSession::new(self.server.world.clone(), self.server.hub.clone(), 1).with_outbox(tx));
        self.packet(g, &req_with(0x1838, &[("duel_id", Value::U32(id))]));
    }

    /// A packet from game `g`, and everything any game is sent for it, in the order its connection sends it: what was
    /// pushed while it was handled, then the replies. Whether anything came of it.
    fn packet(&mut self, g: usize, p: &Packet) -> bool {
        let _ = writeln!(self.log, "{g} > {p:?}");
        let Some(duel) = self.games[g].duel.as_mut() else { return false };
        let replies = duel.handle(p);
        self.collect(Some(g), replies)
    }

    fn collect(&mut self, from: Option<usize>, mut replies: Vec<Message>) -> bool {
        let mut any = false;
        for g in 0..self.games.len() {
            let mut got: Vec<Message> = std::iter::from_fn(|| self.games[g].inbox.try_recv().ok()).collect();
            if from == Some(g) { got.append(&mut replies) }
            for m in &got {
                any |= self.games[g].news(m);
                let _ = writeln!(self.log, "{g} < {}", shown(m));
                self.games[g].see(m);
                if self.games[g].news(m) && (is(m, cmd::DIALOG) || is(m, cmd::CARD_LIST)) || int(m, "duelRequestName") == request::COMMAND_DATA { self.games[g].asked = self.log.len() }
            }
            // The words said in the duel come at their own times (`banter`), and are not here.
            for m in self.games[g].front.pushed().iter().filter(|m| m.request() != Some(CHAT)) {
                let _ = writeln!(self.log, "{g} front < {}", shown(m));
            }
        }
        any
    }

    fn send(&mut self, g: usize, name: u32, fields: &[(&str, u32)]) -> bool {
        let m = Message::reply(0x200C).with("duelRequestName", Value::U32(name));
        self.packet(g, &Packet::Message(fields.iter().fold(m, |m, (k, v)| m.with(k, Value::U32(*v)))))
    }

    /// Everyone throws and picks until the duel opens; whoever has Card Swap open swaps a card first.
    fn open(&mut self) {
        for g in 0..self.games.len() {
            if !std::mem::take(&mut self.games[g].swapping) { continue }
            let player = self.games[g].player;
            // The front's 0x1F4F first gives the entry the swapped deck.
            let mut entry = self.server.hub.lock().unwrap().duel_entry(player).expect("the match's entry");
            if let (Some(m), Some(s)) = (entry.deck.main.first_mut(), entry.deck.side.first_mut()) { std::mem::swap(m, s); }
            self.enter(player, entry);
            self.send(g, request::SWAPPED, &[]);
        }
        for round in 0..60 {
            if self.games.iter().any(|g| g.offers || !g.ends.is_empty()) { return }
            for g in (0..self.games.len()).filter(|&g| !self.games[g].watching).collect::<Vec<_>>() {
                let hand = self.roll(3) as u32;
                self.send(g, request::SELECT_HAND, &[("selectHand", hand)]);
                self.send(g, request::SELECT_FIRST, &[("choice", 1 + round % 2)]);
                self.markers();
            }
        }
        panic!("the duel never opens:\n{}", self.tail());
    }

    /// Answers the markers only the connection DLL answers.
    fn markers(&mut self) {
        while let Some(g) = self.games.iter().position(|g| !g.markers.is_empty()) {
            let (name, seq) = self.games[g].markers.remove(0);
            self.send(g, name, &[("seq", seq)]);
        }
    }

    /// Every request the screen of game `g` could send now, in a random order; then the ones that close anything.
    fn choices(&mut self, g: usize) -> Vec<Choice> {
        let mut all = vec![];
        let command = |place: u32, bit: u32| {
            // A slot of the field is a zone of its own, 0 to 9; the other zones are lists.
            let (zone, index) = (place >> 8 & 0xFF, place >> 16);
            let (zone, index) = if zone < zone::FIELD_SPELL { (zone + index, 0) } else { (zone, index) };
            vec![(request::CARD_COMMAND, vec![("CommandID", bit), ("player", place & 0xFF), ("position", zone), ("index", index)])]
        };
        for &(place, bits) in &self.games[g].map {
            for bit in (0..14).filter(|b| bits >> b & 1 == 1 && ![menu::DETAILS, menu::SURRENDER].contains(b)) { all.push(command(place, bit)) }
        }
        for &p in &self.games[g].phases { all.push(vec![(request::PHASE_BUTTON, vec![("phase", p)])]) }
        if let Some((_, n)) = self.games[g].dialog {
            for k in 0..n.min(12) { all.push(vec![(request::PICK, vec![("index", k)]), (request::DIALOG_RESULT, vec![("DLGResult", 1)])]) }
            for r in 0..n.clamp(2, 8) { all.push(vec![(request::DIALOG_RESULT, vec![("DLGResult", r)])]) }
        }
        for i in (1..all.len()).rev() { let j = self.roll(i + 1); all.swap(i, j) }
        // Several picks at once, for a list that needs them; and what closes a window or ends a phase.
        for n in 2..=5 {
            let mut picks: Vec<_> = (0..n).map(|k| (request::PICK, vec![("index", k)])).collect();
            picks.push((request::DIALOG_RESULT, vec![("DLGResult", n)]));
            all.push(picks);
        }
        for r in [1, 0, 2, 3, 4, 8, 16, 32] { all.push(vec![(request::DIALOG_RESULT, vec![("DLGResult", r)])]) }
        all.push(vec![(request::RIGHT_CLICK, vec![])]);
        for p in [flag::BUTTON_EP, flag::BUTTON_M2, flag::BUTTON_BP] { all.push(vec![(request::PHASE_BUTTON, vec![("phase", u32::from(p))])]) }
        all
    }

    /// One player's choice: the first the server takes. Whether there was one.
    fn step(&mut self) -> bool {
        self.markers();
        if self.over() || self.between() { return true }
        let mut order: Vec<usize> = (0..self.games.len()).collect();
        order.sort_by_key(|&g| std::cmp::Reverse(self.games[g].asked));
        for g in order {
            if self.games[g].duel.is_none() || self.games[g].watching || !self.games[g].ends.is_empty() { continue }
            for choice in self.choices(g) {
                let mut taken = false;
                for (name, fields) in choice { taken |= self.send(g, name, &fields); }
                if taken { return true }
            }
        }
        false
    }

    fn over(&self) -> bool {
        self.games.iter().any(|g| !g.ends.is_empty())
    }

    /// The match goes on with another duel.
    fn between(&self) -> bool {
        self.games.iter().all(|g| g.watching || !g.offers)
    }

    /// Plays on until the duel ends, `steps` choices at most.
    fn play(&mut self, steps: usize) {
        for _ in 0..steps {
            if self.over() || self.between() { return }
            assert!(self.step(), "nobody can answer:\n{}", self.tail());
        }
    }

    /// Plays to the end, every duel of a match; one that goes on for too long is given up by whoever may.
    fn finish(mut self) -> String {
        for _ in 0..8 {
            if self.over() { return self.log }
            self.open();
            self.play(LONG);
            for _ in 0..40 {
                if self.over() || self.between() { break }
                for g in 0..self.games.len() { self.surrender(g) }
                if !self.over() && !self.between() { self.step(); }
            }
        }
        panic!("the duel never ends:\n{}", self.tail());
    }

    fn done(self) -> String {
        assert!(self.over(), "the duel isn't over:\n{}", self.tail());
        self.log
    }

    /// The deck menu's Surrender and its Yes.
    fn surrender(&mut self, g: usize) {
        if self.send(g, request::CARD_COMMAND, &[("CommandID", menu::SURRENDER), ("player", 0), ("position", zone::DECK), ("index", 0)]) {
            self.send(g, request::DIALOG_RESULT, &[("DLGResult", 1)]);
        }
    }

    fn leave(&mut self, g: usize) {
        let _ = writeln!(self.log, "{g} leaves");
        self.games[g].duel = None;
        self.collect(None, vec![]);
    }

    /// The server's clock check as it would run `secs` seconds from now.
    fn tick(&mut self, secs: u64) {
        let _ = writeln!(self.log, "+{secs} s");
        yo3_server::duel::tick_tables(&self.server.hub, Instant::now() + Duration::from_secs(secs));
        self.collect(None, vec![]);
    }

    fn tail(&self) -> String {
        let lines: Vec<&str> = self.log.lines().collect();
        lines[lines.len().saturating_sub(60)..].iter().map(|l| l.chars().take(300).collect::<String>()).collect::<Vec<_>>().join("\n")
    }
}

impl Game {
    /// Whether `m` tells more than that the game still waits, which answers what the server didn't take.
    fn news(&self, m: &Message) -> bool {
        let same_map = int(m, "duelRequestName") == request::COMMAND_DATA && m.get("COMIDDATA").and_then(Value::as_bytes) == Some(&self.data[..]);
        !is(m, cmd::INPUT) && !same_map
    }

    /// What the screen shows after `m`.
    fn see(&mut self, m: &Message) {
        if int(m, "duelRequestName") == request::COMMAND_DATA {
            let data = m.get("COMIDDATA").and_then(Value::as_bytes).unwrap_or_default();
            let cards = int(m, "comIDsize") as usize * 8;
            self.data = data.to_vec();
            let word = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            self.map = data[..cards].chunks(8).map(|c| (word(c), word(&c[4..]))).collect();
            self.phases = data[cards..].chunks(2).filter(|f| f[1] != 0 && f[0] < 6).map(|f| u32::from(f[0])).collect();
            self.dialog = None;
            self.offers = true;
        }
        if is(m, cmd::DIALOG) {
            let kind = int(m, "param1");
            self.dialog = Some((Some(kind), if kind == dialog::SELECT { self.listed } else { 2 }));
            self.offers = true;
            (self.map, self.phases) = (vec![], vec![]);
        }
        if is(m, 0x37) {
            self.dialog = Some((None, self.listed.max(1)));
            self.offers = true;
            (self.map, self.phases) = (vec![], vec![]);
        }
        if is(m, 0x3EF) { self.listed = 0 }
        if is(m, 0x3F0) { self.listed += 1 }
        if is(m, yo3_server::clock::SETTLE) { self.markers.push((yo3_server::clock::SETTLED, int(m, "param1"))) }
        if is(m, yo3_server::translate::PAUSE) { self.markers.push((request::REVIVAL_CAUGHT_UP, int(m, "param1"))) }
        if is(m, cmd::DUEL_END) { self.ends.push(int(m, "param1")) }
        // The next duel of a match.
        if is(m, cmd::JANKEN_BEGIN) || is(m, cmd::SWAP_BETWEEN_DUELS) {
            self.ends.clear();
            (self.offers, self.dialog, self.swapping) = (false, None, is(m, cmd::SWAP_BETWEEN_DUELS));
            (self.map, self.phases) = (vec![], vec![]);
        }
    }
}

/// A message as it is compared: the clocks' seconds left out, which follow the real time.
fn shown(m: &Message) -> String {
    if int(m, "duelRequestName") == 0x14 { return "clocks".into() }
    // The duel check's checkpoint names the duel by its number in this process.
    if is(m, 0x5F0) { return format!("checkpoint {} {}", int(m, "param3"), int(m, "param4")) }
    format!("{m:?}")
}

fn engine_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../engine");
    if !dir.join("vendor/cardinfo.json").is_file() {
        eprintln!("engine not fetched; skipping");
        return None;
    }
    Some(dir)
}

fn deck(seed: u64) -> Deck {
    let (main, extra) = selfplay::deck(seed);
    Deck { main, extra, ..Deck::default() }
}

/// A world of the duel check's cards (rows are Konami ids), with four characters who play by the bot's rules alone: its
/// look-ahead thinks for a time, not a number of steps, so its moves are not the same twice.
fn world(seed: u64) -> Option<World> {
    let dir = engine_dir()?;
    let decks: Vec<(Vec<u16>, Vec<u16>)> = (0..12).map(|k| selfplay::deck(seed * 100 + k)).collect();
    let (mut cards, mut token_rows) = (HashMap::new(), HashMap::new());
    for pair in decks.chunks(2) {
        let (c, t) = selfplay::plain_cards(&dir, &[(&pair[0].0, &pair[0].1), (&pair[1].0, &pair[1].1)]);
        cards.extend(c);
        token_rows.extend(t);
    }
    let npcs = [120, 123, 126, 129];
    let names = ["Seto Kaiba", "Joey Wheeler", "Mokuba Kaiba", "Bakura"];
    Some(World {
        cards,
        token_rows,
        engine_dir: Some(dir),
        duel_check: true,
        test_lp: Some(4000),
        test_times: Some((0, 0)),
        npcs: npcs.to_vec(),
        npc_decks: npcs.iter().enumerate().map(|(k, &id)| (id, deck(seed * 100 + 8 + k as u64))).collect(),
        npc_names: npcs.iter().zip(names).map(|(&id, n)| (id, n.to_string())).collect(),
        npc_styles: npcs.iter().map(|&id| (id, serde_json::json!({ "brain": "rules" }))).collect(),
        ..World::new((1..=20).collect())
    })
}

const DUEL: u32 = 7;
const YOU: u32 = 1001;

/// A duel against a character.
fn against_npc(seed: u64, change: impl Fn(&mut World), auto_set: u32) -> Option<Play> {
    let mut w = world(seed)?;
    change(&mut w);
    let mut p = Play::new(w, seed);
    p.join(YOU);
    p.enter(YOU, DuelEntry { deck: deck(seed * 100), npc_id: Some(120), hints: true, ..DuelEntry::default() });
    p.connect(0, seed, auto_set);
    p.open();
    Some(p)
}

/// Two players at their table, in a match of `best_of`.
fn two(seed: u64, best_of: u32, side: usize, change: impl Fn(&mut World)) -> Option<Play> {
    let mut w = world(seed)?;
    change(&mut w);
    let mut p = Play::new(w, seed);
    for k in 0..2u32 {
        p.join(YOU + k);
        let mut mine = deck(seed * 100 + u64::from(k));
        mine.side = mine.main.iter().take(side).copied().collect();
        p.enter(YOU + k, DuelEntry { deck: mine, duel_id: Some(DUEL), opponent: Some(YOU + 1 - k), best_of, hints: k == 0, ..DuelEntry::default() });
    }
    p.connect(0, seed, 1);
    p.connect(1, seed + 1, 0);
    Some(p)
}

/// A tag duel from the lobby, a letter a seat: a person, a computer or nobody ("pcp-"). Its people are connected.
fn tag(seed: u64, seats: &str, change: impl Fn(&mut World)) -> Option<Play> {
    let mut w = world(seed)?;
    change(&mut w);
    let mut p = Play::new(w, seed);
    let ask = |p: &mut Play, g: usize, words: &str| {
        let mut said = p.games[g].front.send(req_with(REVIVAL_TAG, &[("tag", Value::text(words))]));
        said.extend(p.games[g].front.pushed());
        said.iter().filter_map(|m| m.get("tag")?.as_str()).collect::<Vec<_>>()
    };
    let people: Vec<usize> = seats.char_indices().filter(|(_, c)| *c == 'p').map(|(s, _)| s).collect();
    for (g, seat) in people.iter().enumerate() {
        p.join(YOU + g as u32);
        if g == 0 {
            ask(&mut p, 0, "new|1");
        } else {
            let room = ask(&mut p, 0, "hello").iter().rev().find_map(|t| Some(t.strip_prefix("room|")?.split('|').next()?.to_string())).expect("a lobby");
            ask(&mut p, g, &format!("join|{room}"));
        }
        ask(&mut p, g, &format!("sit|{seat}"));
    }
    for (seat, npc) in seats.char_indices().filter(|(_, c)| *c == 'c').map(|(s, _)| s).zip([123, 126, 129]) { ask(&mut p, 0, &format!("npc|{seat}|{npc}")); }
    for g in 1..people.len() { ask(&mut p, g, "ready|1|Deck"); }
    let said = ask(&mut p, 0, "start|Deck");
    for g in 0..people.len() { ask(&mut p, g, "arrived"); }
    let id = (1..9).find(|d| p.server.hub.lock().unwrap().tag_plan(*d).is_some()).unwrap_or_else(|| panic!("no tag duel {seats}: {said:?}"));
    for g in 0..people.len() {
        p.games[g].front.pushed();
        p.enter(YOU + g as u32, DuelEntry { deck: deck(seed * 100 + g as u64), duel_id: Some(id), hints: g == 0, ..DuelEntry::default() });
    }
    for g in 0..people.len() { p.connect(g, seed + g as u64, 1 - g as u32 % 2); }
    // Whoever plays on for someone who left looks ahead for as long as it has time, which a busy machine changes.
    let table = p.server.hub.lock().unwrap().table(id).expect("the table");
    table.lock().unwrap().play_style(&serde_json::json!({ "brain": "rules" }));
    Some(p)
}

/// Plays `duel` for each seed, twice: the same transcript both times, kept under `name` where `YO3_TRANSCRIPTS` says.
fn record(name: &str, seeds: std::ops::Range<u64>, duel: impl Fn(u64) -> Option<String> + Sync) {
    // `YO3_TRANSCRIPT=npc-3`: that duel alone.
    let only = std::env::var("YO3_TRANSCRIPT").ok();
    std::thread::scope(|scope| {
        for seed in seeds.filter(|seed| only.as_ref().is_none_or(|o| *o == format!("{name}-{seed}"))) {
            let duel = &duel;
            scope.spawn(move || {
                let Some(first) = duel(seed) else { return };
                let again = duel(seed).unwrap();
                if let Some(dir) = std::env::var_os("YO3_TRANSCRIPTS").map(PathBuf::from) {
                    std::fs::create_dir_all(&dir).unwrap();
                    std::fs::write(dir.join(format!("{name}-{seed}.txt")), &first).unwrap();
                }
                if let Some((n, (a, b))) = first.lines().zip(again.lines()).enumerate().find(|(_, (a, b))| a != b) {
                    panic!("{name} {seed} isn't the same twice, line {n}:\n{a}\n{b}");
                }
                assert_eq!(first.len(), again.len(), "{name} {seed} is longer one time");
            });
        }
    });
}

fn as_usual(_: &mut World) {}

#[test]
fn against_a_character() {
    record("npc", 1..9, |seed| Some(against_npc(seed, as_usual, (seed % 2) as u32)?.finish()));
}

#[test]
fn the_table_records_only_the_luck_enabled_for_its_character() {
    use yo3_server::recordings::{Recorded, Recordings};
    let dir = std::env::temp_dir().join(format!("yo3-npc-luck-recording-{}", std::process::id()));
    let recordings = std::sync::Arc::new(Recordings::at(&dir));
    for (name, setting, expected) in [
        ("Yusei Fudo", "off", vec!["heart_of_the_cards"]),
        ("Yusei Fudo", "on", vec!["heart_of_the_cards", "perfect_luck"]),
        ("Joey Wheeler", "on", vec!["joey_luck"]),
        ("Joey Wheeler", "off", vec![]),
    ] {
        let Some(play) = against_npc(1, |w| {
            w.recordings = Some(recordings.clone());
            w.settings.set("npc-luck", setting).unwrap();
            w.npc_names.insert(120, name.into());
            w.npc_styles.insert(120, yo3_server::npc::style(name));
        }, 1) else { return };
        let path = recordings.find(&recordings.latest(YOU).unwrap().id).unwrap();
        let game = Recorded::load(&path).unwrap();
        let npc = 1 - game.player_team.unwrap();
        let skills: Vec<_> = expected.iter().map(|skill| serde_json::json!({ "player": npc, "skill": skill })).collect();
        assert_eq!(game.skills, serde_json::json!(skills), "{name}, npc-luck {setting}");
        drop(play);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn against_a_character_from_a_set_up_field() {
    record("npc-field", 1..3, |seed| Some(against_npc(seed, field, 1)?.finish()));
}

#[test]
fn against_a_character_the_player_gives_up_or_leaves() {
    record("npc-surrender", 1..4, |seed| {
        let mut p = against_npc(seed, as_usual, 1)?;
        p.play(6);
        for _ in 0..80 {
            if p.over() { break }
            p.surrender(0);
            if !p.over() { p.step(); }
        }
        Some(p.done())
    });
    record("npc-leaves", 1..3, |seed| {
        let mut p = against_npc(seed, as_usual, 1)?;
        p.play(8);
        p.leave(0);
        Some(p.log)
    });
}

#[test]
fn with_a_character_against_two() {
    record("npc-tag", 1..5, |seed| Some(against_npc(seed, |w| w.test_tag = Some(selfplay::deck(seed * 100 + 1).0), 1)?.finish()));
    record("npc-hall", 1..5, |seed| {
        let mut w = world(seed)?;
        w.npc_styles.get_mut(&120).unwrap()["skills"] = serde_json::json!(["heart_of_the_cards"]);
        let mut p = Play::new(w, seed);
        p.server.world.tag_choices.lock().unwrap().set(5, yo3_server::tag::Choice { leader: 120, leader_partner: 123, partner: 126 });
        p.join(YOU);
        p.identity = Some(yo3_server::auth::Identity { user_id: 5, session_id: 1 });
        p.enter(YOU, DuelEntry { deck: deck(seed * 100), npc_id: Some(120), identity: p.identity, ..DuelEntry::default() });
        p.connect(0, seed, 1);
        p.open();
        Some(p.finish())
    });
}

/// Every place `--duel-field` fills, for both sides.
fn field(w: &mut World) {
    use yo3_server::duelcheck::selfplay::pool;
    let cards = pool();
    let list = ["hand", "mzone", "mzone-def", "grave", "banished", "deck"].iter().enumerate()
        .flat_map(|(k, place)| [0, 1].map(|team| format!("{team}:{place}:{}", cards[k * 2 + team])))
        .collect::<Vec<_>>().join(",");
    w.test_field = Some(yo3_server::engine::Spawn::parse_list(&list).unwrap());
}

#[test]
fn between_two_players() {
    record("two", 1..9, |seed| Some(two(seed, 1, 0, as_usual)?.finish()));
    record("two-field", 1..3, |seed| Some(two(seed, 1, 0, field)?.finish()));
}

#[test]
fn a_match_between_two_players() {
    record("match", 1..5, |seed| Some(two(seed, 3, if seed % 2 == 0 { 5 } else { 0 }, |w| w.test_lp = Some(1000))?.finish()));
}

#[test]
fn a_watched_duel_between_two_players() {
    record("watched", 1..5, |seed| {
        let mut p = two(seed, if seed % 2 == 0 { 3 } else { 1 }, 0, |w| w.test_lp = Some(1000))?;
        p.join(YOU + 5);
        p.join(YOU + 6);
        p.watch(2, DUEL);
        p.open();
        p.play(12);
        p.watch(3, DUEL);
        Some(p.finish())
    });
}

#[test]
fn two_players_who_run_out_of_time_or_leave() {
    record("two-no-show", 1..2, |seed| {
        let mut p = two(seed, 1, 0, as_usual)?;
        p.leave(1);
        Some(p.log)
    });
    record("two-slow-janken", 1..4, |seed| {
        let mut p = two(seed, 1, 0, as_usual)?;
        for k in 1..20 { p.tick(k * 40); }
        Some(p.finish())
    });
    record("two-slow", 1..4, |seed| {
        let mut p = two(seed, 1, 0, |w| w.test_times = Some((60, if seed == 3 { 100 } else { 1000 })))?;
        p.open();
        p.play(10);
        p.markers();
        for k in 1..30 { if !p.over() { p.tick(k * 50); } }
        Some(p.log)
    });
    record("two-leaves", 1..4, |seed| {
        let mut p = two(seed, 3, 0, as_usual)?;
        if seed > 1 { p.open(); p.play(7); }
        p.leave(seed as usize % 2);
        Some(p.log)
    });
    record("two-surrender", 1..3, |seed| {
        let mut p = two(seed, 1, 0, as_usual)?;
        p.open();
        for _ in 0..80 {
            if p.over() { break }
            p.surrender(seed as usize % 2);
            if !p.over() { p.step(); }
        }
        Some(p.done())
    });
}

#[test]
fn a_tag_duel_among_people() {
    record("tag-four", 1..5, |seed| Some(tag(seed, "pppp", as_usual)?.finish()));
    record("tag-field", 1..3, |seed| Some(tag(seed, "pppp", field)?.finish()));
}

#[test]
fn a_tag_duel_with_computers_or_nobody_in_a_seat() {
    for (name, seats) in [("tag-ppcc", "ppcc"), ("tag-pcpc", "pcpc"), ("tag-pccc", "pccc"), ("tag-p-pp", "p-pp"), ("tag-p-cc", "p-cc"), ("tag-ppp-", "ppp-")] {
        record(name, 1..3, |seed| Some(tag(seed, seats, as_usual)?.finish()));
    }
}

#[test]
fn a_tag_duel_people_leave_or_give_up() {
    record("tag-leaves", 1..5, |seed| {
        let mut p = tag(seed, "pppp", as_usual)?;
        if seed > 1 { p.open(); p.play(9); }
        p.leave(seed as usize % 4);
        Some(p.finish())
    });
    record("tag-team-leaves", 1..3, |seed| {
        let mut p = tag(seed, "pppp", as_usual)?;
        p.open();
        p.play(9);
        p.leave(2);
        p.play(4);
        if !p.over() { p.leave(3); }
        Some(p.done())
    });
    record("tag-slow", 1..4, |seed| {
        let mut p = tag(seed, "pppp", |w| w.test_times = Some((60, if seed == 3 { 100 } else { 1000 })))?;
        for k in 1..8 { p.tick(k * 40); }
        p.open();
        p.play(10);
        p.markers();
        for k in 1..60 { if !p.over() { p.tick(400 + k * 50); } }
        Some(p.log)
    });
}
