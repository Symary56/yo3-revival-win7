//! A server with several clients online, for contract tests that need more than one player.
#![allow(dead_code, reason = "Each integration-test binary uses a different subset of the shared protocol helpers.")]
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use yo3_proto::{Message, Packet, Value};
use yo3_server::accounts::Directory;
use yo3_server::duel::DuelSession;
use yo3_server::front::{Account, FrontSession, Hub, Player, World};

pub fn req(id: u32) -> Packet {
    Packet::Message(Message::reply(id))
}

pub fn req_with(id: u32, fields: &[(&str, Value)]) -> Packet {
    Packet::Message(fields.iter().fold(Message::reply(id), |m, (k, v)| m.with(k, v.clone())))
}

pub fn one(replies: Vec<Message>) -> Message {
    assert_eq!(replies.len(), 1, "expected one reply, got {replies:?}");
    replies.into_iter().next().unwrap()
}

pub struct Client {
    pub session: FrontSession,
    pub inbox: UnboundedReceiver<Message>,
}

impl Client {
    pub fn send(&mut self, p: Packet) -> Vec<Message> {
        self.session.handle(&p)
    }

    pub fn pushed(&mut self) -> Vec<Message> {
        std::iter::from_fn(|| self.inbox.try_recv().ok()).collect()
    }
}

pub struct Server {
    pub world: Arc<World>,
    pub hub: Arc<Mutex<Hub>>,
}

impl Server {
    pub fn new() -> Server {
        Server::with_world(World::new((1..=20).collect()))
    }

    pub fn with_world(world: World) -> Server {
        let mut hub = Hub::default();
        hub.set_flags(yo3_server::tag::Flags::of(&world));
        Server { world: Arc::new(world), hub: Arc::new(Mutex::new(hub)) }
    }

    /// The clock's pass once everyone in Auto Duel has waited long enough to be matched (`tag_rooms::SETTLE`).
    pub fn settled(&self) {
        self.hub.lock().unwrap().match_waiting(std::time::Instant::now() + std::time::Duration::from_secs(3));
    }

    /// A client that logged in and selected `player_id`.
    pub fn join(&self, player_id: u32, name: &str) -> Client {
        self.join_as(Player::new(player_id, name))
    }

    /// A client of an account with `dpoint` BOOSTERPASS Points.
    pub fn join_with_bp(&self, player_id: u32, name: &str, dpoint: u32) -> Client {
        self.join_account(Account { players: vec![Player::new(player_id, name)], dpoint, ..Account::test() })
    }

    /// A client of `player`, in an account with `dpoint` BOOSTERPASS Points.
    pub fn join_as_with_bp(&self, player: Player, dpoint: u32) -> Client {
        self.join_account(Account { players: vec![player], dpoint, ..Account::test() })
    }

    pub fn join_as(&self, player: Player) -> Client {
        self.join_account(Account { players: vec![player], ..Account::test() })
    }

    /// A client of the account at `addr` in `directory` (made on first contact), as the server's front makes them,
    /// logged in as its first player.
    pub fn join_from(&self, directory: &Arc<Mutex<Directory>>, addr: std::net::IpAddr) -> Client {
        let account = directory.lock().unwrap().account_for(addr);
        self.join_with(account, Some(directory.clone()))
    }

    /// As [`Server::join_from`], with the connection coming from `addr` too (what the server knows of where a player is).
    pub fn join_at(&self, directory: &Arc<Mutex<Directory>>, addr: std::net::IpAddr) -> Client {
        let mut c = self.join_from(directory, addr);
        c.session.set_peer(addr);
        c
    }

    /// An existing account, including one found by key only (as /join and add-account create).
    pub fn join_saved(&self, directory: &Arc<Mutex<Directory>>, user_id: u32) -> Client {
        let account = directory.lock().unwrap().account_of(user_id).expect("saved account");
        self.join_with(account, Some(directory.clone()))
    }

    fn join_account(&self, account: Account) -> Client {
        self.join_with(account, None)
    }

    fn join_with(&self, account: Account, directory: Option<Arc<Mutex<Directory>>>) -> Client {
        let player_id = account.players[0].player_id;
        let (tx, inbox) = unbounded_channel();
        let mut session = FrontSession::new(account, self.world.clone(), self.hub.clone(), tx);
        if let Some(d) = directory {
            session.set_directory(d);
        }
        let mut c = Client { session, inbox };
        c.send(Packet::Version("2010.03.23 skelton".into()));
        c.send(req_with(0x1F4C, &[("player_id", Value::U32(player_id))]));
        c.send(req_with(0x1FA4, &[("player_id", Value::U32(player_id))]));
        c
    }
}

/// A player's or a spectator's duel connection, and what its table sent it.
pub struct Seat {
    pub session: DuelSession,
    pub world: Arc<World>,
    inbox: UnboundedReceiver<Message>,
    /// What it got before its own last request, which `pushed` still has to give.
    before: Vec<Message>,
}

impl Seat {
    pub fn new(world: &Arc<World>, hub: &Arc<Mutex<Hub>>, seed: u64) -> Seat {
        let (tx, inbox) = unbounded_channel();
        Seat { session: DuelSession::new(world.clone(), hub.clone(), seed).with_outbox(tx), world: world.clone(), inbox, before: vec![] }
    }

    fn got(&mut self) -> Vec<Message> {
        std::iter::from_fn(|| self.inbox.try_recv().ok()).collect()
    }

    /// Sends a packet: what this client gets for it.
    pub fn says(&mut self, packet: &Packet) -> Vec<Message> {
        let before = self.got();
        self.before.extend(before);
        let refused = self.session.handle(packet);
        let mut out = self.got();
        out.extend(refused);
        out
    }

    /// A duel request (0x200C) by its duelRequestName.
    pub fn send(&mut self, name: u32, fields: &[(&str, u32)]) -> Vec<Message> {
        self.says(&duel_request(name, fields))
    }

    /// The connection's first message (0x200A).
    pub fn enter(&mut self, player_id: u32) -> Vec<Message> {
        self.says(&req_with(0x200A, &[("player_id", Value::U32(player_id)), ("autoSet", Value::U32(1))]))
    }

    /// Everything else it got since: the other side's doing.
    pub fn pushed(&mut self) -> Vec<Message> {
        let mut out = std::mem::take(&mut self.before);
        out.extend(self.got());
        out
    }
}

pub fn duel_request(name: u32, fields: &[(&str, u32)]) -> Packet {
    let m = Message::reply(0x200C).with("duelRequestName", Value::U32(name));
    Packet::Message(fields.iter().fold(m, |m, (k, v)| m.with(k, Value::U32(*v))))
}

/// The hand that beats the computer's first one in a session of `seed`, whose first random number is that hand
/// (`duel::next`: xorshift64*).
pub fn winning_hand(seed: u64) -> u32 {
    let mut x = seed | 1;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    let theirs = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) % 3) as u32;
    // Each hand beats the next one: rock 0 > scissors 1 > paper 2 > rock.
    (theirs + 2) % 3
}

/// Wins the janken against the computer in a session of `seed`.
pub fn win_janken(s: &mut DuelSession, seed: u64) {
    let out = s.handle(&duel_request(0xC, &[("selectHand", winning_hand(seed))]));
    let asked = |m: &Message| m.get("id") == Some(&Value::U32(1502)) && m.get("param1") == Some(&Value::U32(1));
    assert!(out.iter().any(asked), "the janken's winner picks the turn order: {out:?}");
}
