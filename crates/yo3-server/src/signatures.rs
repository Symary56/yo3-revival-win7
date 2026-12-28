//! Events shared by NPC dialogue and the paired luck benchmark. Only the declared name and the
//! cards shown by the resolving effect are public. Never look at a hand or at the next card.
use crate::ocg::{hint, message::Event};
use std::collections::BTreeMap;

// Konami ids, shared by printed and anime scripts.
pub const TRUE_NAME: u16 = 12239;
pub const MIRACLE_DRAW: u16 = 13306;
pub const SHOOTING_STAR: u16 = 9117;
pub const GRACEFUL_DICE: u16 = 4815;
pub const SKULL_DICE: u16 = 4816;
pub const HERO_DICE: u16 = 7507;

#[derive(Debug, PartialEq)]
pub enum Play<'a> {
    Activated(u16),
    Declared(u16, u16),
    Excavated(bool),
    Coins { heads: bool, count: usize, correct: Option<bool> },
    Dice(u16, &'a [u64]),
    Tuners(usize),
}

#[derive(Default)]
struct Link {
    team: u64,
    card: u16,
    name: Option<u16>,
    heads: Option<bool>,
}

/// A declaration or roll can happen during targeting (anime Graceful Dice) or resolution
/// (printed Graceful Dice). Follow the active link through both, across engine answers and
/// in reverse order on resolution. Never borrow the other side's call.
#[derive(Default)]
pub struct Tracker {
    links: Vec<Link>,
    active: Option<usize>,
}

impl Tracker {
    pub fn observe<'a>(&mut self, e: &'a Event, tuner: impl Fn(u16) -> bool) -> Option<(u64, Play<'a>)> {
        match e {
            Event::Chaining(c) => {
                let index = usize::try_from(c.chain_size.checked_sub(1)?).ok()?;
                let card = c.loc.cid.unwrap_or(0) as u16;
                self.links.truncate(index);
                self.links.push(Link { team: c.loc.controller, card, ..Link::default() });
                self.active = Some(index);
                Some((c.loc.controller, Play::Activated(card)))
            }
            Event::ChainSolving(c) => {
                self.active = (c.chain_size as usize).checked_sub(1);
                None
            }
            Event::ChainSolved(_) => { self.active = None; None }
            Event::ChainEnd | Event::NewTurn(_) => { self.links.clear(); self.active = None; None }
            Event::Hint(h) => {
                let link = self.links.get_mut(self.active?)?;
                if h.player != link.team { return None }
                if h.hint_type == hint::CODE && matches!(link.card, TRUE_NAME | MIRACLE_DRAW) {
                    let name = h.hint_cid.filter(|&cid| cid != 0)?;
                    link.name = Some(name);
                    return Some((link.team, Play::Declared(link.card, name)));
                }
                // The core's AnnounceCoin uses options 60 and 61 (libduel.cpp).
                if h.hint_type == hint::OPSELECTED && matches!(h.hint, 60 | 61) {
                    link.heads = Some(h.hint == 60);
                }
                None
            }
            Event::TossCoin(t) => {
                let heads = *t.results.first()?;
                let link = self.links.get(self.active?).filter(|l| l.team == t.player)?;
                let correct = link.heads.filter(|_| t.results.len() == 1).map(|call| call == heads);
                Some((t.player, Play::Coins { heads, count: t.results.len(), correct }))
            }
            Event::TossDice(t) => {
                let link = self.links.get(self.active?).filter(|l| l.team == t.player)?;
                Some((t.player, Play::Dice(link.card, &t.results)))
            }
            Event::ConfirmDecktop(c) => {
                let link = self.links.get(self.active?)?;
                if link.team != c.player { return None }
                match link.card {
                    SHOOTING_STAR if c.cards.len() == 5 => {
                        let n = c.cards.iter().filter(|c| c.cid.is_some_and(|id| tuner(id as u16))).count();
                        Some((link.team, Play::Tuners(n)))
                    }
                    TRUE_NAME => Some((link.team, Play::Excavated(link.name? == c.cards.first()?.cid? as u16))),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

/// Observations, not assumed wins. An activation may still be negated and a high roll does
/// not always help. The benchmark reports the actual coin calls separately from other tosses.
#[derive(Debug, Default)]
pub struct Counts {
    pub activations: BTreeMap<u16, u32>,
    pub coins: u32,
    pub calls: u32,
    pub right: u32,
    pub rolls: u32,
    pub sixes: u32,
    pub names: u32,
    pub hits: u32,
    pub reveals: u32,
    pub tuners: u32,
    pub fives: u32,
}

impl Counts {
    pub fn record(&mut self, play: Play<'_>) {
        match play {
            Play::Activated(card) => *self.activations.entry(card).or_default() += 1,
            Play::Coins { count, correct, .. } => {
                self.coins += count as u32;
                if let Some(hit) = correct {
                    self.calls += 1;
                    self.right += u32::from(hit);
                }
            }
            Play::Dice(_, faces) => {
                self.rolls += faces.len() as u32;
                self.sixes += faces.iter().filter(|&&face| face == 6).count() as u32;
            }
            Play::Excavated(hit) => { self.names += 1; self.hits += u32::from(hit); }
            Play::Tuners(n) => {
                self.reveals += 1;
                self.tuners += n as u32;
                self.fives += u32::from(n == 5);
            }
            Play::Declared(..) => {}
        }
    }
}
