//! A duel against one of the game's characters: who sits, and what the character brings: its hidden powers, its brain
//! (the duel bot, or a language model the host turned on for it) and its words.
use std::sync::{Arc, Mutex};

use serde_json::Value as Json;

use super::{AGAINST_A_CHARACTER, TagPlan, TagSeat, Table, voices::{Character, Voices}};
use crate::front::{Deck, DuelEntry, Hub, World};
use crate::llm_voice::Llm;
use crate::lock::Locked;
use crate::mind::{self, Brain};
use crate::recordings::Recorded;

/// The computer's seat across from the player, whose team it is.
const LEADER: usize = 2;

/// Where a duel's tag partners come from.
#[derive(Debug, PartialEq)]
enum Partners { Hall, Test, None }

/// The Tag Duel Hall's choice (`hall`, when the duel is against its leader), else the testing aid `--duel-tag`. A replayed
/// duel (`--duel-replay`) takes neither: it plays the recording's duel, which had none.
fn partners(hall: bool, replaying: bool, test_tag: bool) -> Partners {
    if replaying { Partners::None } else if hall { Partners::Hall } else if test_tag { Partners::Test } else { Partners::None }
}

impl Table {
    /// A duel of `player_id`, who brought `entry`, against its NPC; none without a deck for that NPC. In the Tag Duel Hall
    /// (`tag.rs`), when it is against the leader chosen there at its level, each has a partner, with their decks at the
    /// levels chosen.
    pub fn against_character(world: Arc<World>, hub: Arc<Mutex<Hub>>, player_id: u32, entry: &DuelEntry, seed: u64) -> Option<Table> {
        let npc = entry.npc_id?;
        let deck_of = |id: u32| world.npc_deck(id).map(|d| world.place_deck(&d));
        let leader_deck = deck_of(npc)?;
        let computer = |id: u32| TagSeat::Computer { npc: id, name: world.npc_names.get(&id).cloned().unwrap_or_else(|| "the computer".into()) };
        let you = hub.locked().front_of(player_id).map(|(name, _)| name).unwrap_or_default();
        let mut plan = TagPlan::one_against_one(TagSeat::Player { id: player_id, name: you }, computer(npc));
        let hall = entry.identity.and_then(|i| world.tag_choices.locked().get(i.user_id)).filter(|c| c.leader == npc);
        let replaying = replay_team(&world, npc).is_some();
        let pair = match partners(hall.is_some(), replaying, world.test_tag.is_some()) {
            Partners::Hall => hall.and_then(|c| Some([(c.partner, deck_of(c.partner)?), (c.leader_partner, deck_of(c.leader_partner)?)])),
            // The player's partner plays --duel-tag's rows as Joey, the NPC's a copy of its deck as Mai.
            Partners::Test => {
                let named = |name: &str| world.npc_names.iter().find(|(_, n)| n.as_str() == name).map_or(0, |(id, _)| *id);
                let rows = world.test_tag.iter().flatten().copied();
                let count = rows.clone().count();
                let mine = Deck { main: rows.cycle().take(if count == 0 { 0 } else { 40 }).collect(), ..Deck::default() };
                Some([(named("Joey Wheeler"), mine), (named("Mai Valentine"), Deck { main: leader_deck.main.clone(), ..Deck::default() })])
            }
            Partners::None => None,
        };
        let mut decks = [Deck::default(), Deck::default(), leader_deck, Deck::default()];
        if let Some([mine, theirs]) = pair {
            (plan.seats[1], decks[1]) = (computer(mine.0), mine.1);
            (plan.seats[3], decks[3]) = (computer(theirs.0), theirs.1);
            plan.partner_cards = hub.locked().tag_partner_cards(player_id);
        }
        let mut table = Table::new(world, hub, entry.cpu_match.unwrap_or(0), AGAINST_A_CHARACTER, plan, seed);
        for (seat, deck) in table.seats.iter_mut().zip(decks) {
            // One brain for the character's side and the player's partner: it follows the whole duel once.
            (seat.deck, seat.brain) = (deck, 0);
        }
        Some(table)
    }

    /// The recording this duel replays (`--duel-replay`), against the computer only and when it says which side was the
    /// player's.
    pub(super) fn replayed(&self) -> Option<Arc<Recorded>> {
        self.replay_first()?;
        self.world.test_replay.clone()
    }

    /// The team going first in the duel `--duel-replay` replays.
    pub(super) fn replay_first(&self) -> Option<usize> {
        if !self.rules.character { return None }
        let TagSeat::Computer { npc, .. } = self.plan.seats[LEADER] else { return None };
        replay_team(&self.world, npc).map(|team| team as usize)
    }

    /// The character enters the duel: its brain and voices are made for this player and this duel's `seed`. Returns its
    /// hidden powers (crate::npc), for its engine team.
    pub(super) fn character_enters(&mut self, seed: u64) -> Vec<(u32, String)> {
        let (TagSeat::Computer { npc, name }, true) = (self.plan.seats[LEADER].clone(), self.rules.character) else { return vec![] };
        let team = self.engine_team(1);
        let settings = self.world.settings.now();
        let avatar = self.plan.seats[0].player().and_then(|id| self.hub.locked().avatar_of(id)).unwrap_or_default();
        let base = self.world.npc_styles.get(&npc).cloned().unwrap_or_default();
        let style = crate::npc::against(&base, &avatar);
        let blind = base["sees"] == true && style["sees"] == false;
        // The language model for this NPC (#121, #123), if the host turned one on for it: it plays its moves (the bot under
        // it, and answering whenever the model can't), and speaks for it, by the settings and the saved provider.
        let llm = Llm::for_duel(&settings, self.world.llm_provider.as_ref(), &name);
        self.brains = vec![self.character_brain(llm.as_ref(), &style, team)];
        let character = Character { llm, blind, sees: style["sees"] == true };
        self.voices = Some(Voices::of_character(&self.world, &self.hub, &self.plan, character, u64::from(team), seed));
        // The leader's existing powers belong to its team. Luck follows the active NPC, even when that
        // character is a human player's partner. Record the initial seat along with the skill for replays.
        let mut skills = vec![];
        for (seat, who) in self.plan.seats.iter().enumerate() {
            let TagSeat::Computer { npc, .. } = who else { continue };
            let Some(profile) = self.world.npc_styles.get(npc) else { continue };
            let side = seat / 2;
            let waits = self.in_play[side] != seat % 2;
            for skill in profile["skills"].as_array().into_iter().flatten().filter_map(Json::as_str) {
                let luck = matches!(skill, "perfect_luck" | "joey_luck");
                if (luck && settings.npc_luck) || (!luck && seat == LEADER) {
                    let name = if luck && waits { format!("{skill}_partner") } else { skill.to_string() };
                    skills.push((self.engine_team(side), name));
                }
            }
        }
        skills
    }

    fn character_brain(&self, llm: Option<&Llm>, style: &Json, team: u32) -> Box<dyn Brain> {
        use crate::settings::LlmPlay;
        let brain = match llm.filter(|l| l.plays != LlmPlay::Off) {
            Some(l) => {
                let model = crate::llm_brain::LlmBrain::new(l.clone(), style.clone(), Arc::new(self.world.card_names.clone()), team as usize);
                Box::new(if l.plays == LlmPlay::Own { model.knowing(self.what_it_knows()) } else { model })
            }
            None => mind::brain(style),
        };
        match self.slow {
            Some(delay) => Box::new(mind::SlowBrain { inner: brain, delay }),
            None => brain,
        }
    }

    /// What a model playing on its own judgement (#129) reads: the cards' texts as this duel plays them (the anime
    /// versions' when the server plays those), and its deck.
    fn what_it_knows(&self) -> crate::llm_brain::Know {
        let mut texts = self.world.card_texts.clone();
        if let Some(view) = self.world.profiles.selected(self.world.settings.now().cards.anime_effects) {
            let mut t = (*texts).clone();
            for target in view.profile.targets.values() {
                if let (Some(text), Some(name)) = (&target.text, self.world.card_names.get(&target.cid)) { t.insert(name.clone(), text.clone()); }
            }
            texts = Arc::new(t);
        }
        // The cards its side starts with.
        let deck = &self.seats[LEADER + self.in_play[1]].dealt;
        crate::llm_brain::Know { texts, main: self.world.cids(&deck.main), extra: self.world.cids(&deck.extra) }
    }
}

/// The player's engine team in the duel `--duel-replay` replays against `npc` (None: no replay, or the recording can't
/// say).
fn replay_team(world: &World, npc: u32) -> Option<u32> {
    let r = world.test_replay.as_ref()?;
    let deck = world.npc_deck(npc).map(|d| world.place_deck(&d)).unwrap_or_default();
    let team = r.player_team(&[world.cids(&deck.main), world.cids(&deck.extra)].concat());
    if team.is_none() { tracing::warn!("--duel-replay {}: which side was the player's? (a recording before v0.1.44 of a mirror match)", r.id) }
    team
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replayed_duel_takes_no_tag_partners() {
        assert_eq!(partners(true, false, true), Partners::Hall, "the Tag Duel Hall's choice before --duel-tag");
        assert_eq!(partners(false, false, true), Partners::Test);
        assert_eq!(partners(false, false, false), Partners::None);
        // --duel-replay replays a duel without partners: neither the Hall's choice nor --duel-tag joins it.
        assert_eq!(partners(true, true, true), Partners::None);
        assert_eq!(partners(false, true, true), Partners::None);
    }
}
