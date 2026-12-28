//! What an NPC level's deck is called follows the deck it plays: with any of the card switches the title is that deck's,
//! it names no card the deck doesn't hold then, and every place that says it (the Hall's roster and deck view, the
//! texts the launcher writes) says the same.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use yo3_data::added::Switches;
use yo3_server::front::World;

fn world() -> Option<(World, yo3_data::GameData)> {
    let game = std::env::var_os("YO3_GAME_DIR").map(std::path::PathBuf::from).unwrap_or_else(yo3_data::default_game_dir);
    let engine = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine");
    if !game.join("package/data002.ypk").is_file() || !engine.join("added-cards.json").is_file() { return None }
    let added = yo3_data::added::Added::load(&engine).unwrap();
    let mut data = yo3_data::GameData::load(&game).unwrap();
    data.cards.add(&added).unwrap();
    let mut world = World { added: Arc::new(added), ..World::new(vec![]) };
    yo3_server::add_game_npcs(&mut world, &data);
    yo3_server::add_custom_npcs(&mut world, &data);
    Some((world, data))
}

fn combinations() -> impl Iterator<Item = Switches> {
    (0..16).map(|n| Switches { legacy_boosters: n & 1 != 0, future_boosters: n & 2 != 0, legacy_episodes: n & 4 != 0,
        future_episodes: n & 8 != 0, anime_effects: n & 12 != 0 })
}

/// The words of a text that can name a card: five letters or more, without a plural or possessive ending.
fn words(text: &str) -> HashSet<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(|w| w.trim_end_matches('s').to_string()).filter(|w| w.chars().count() >= 5).collect()
}

/// Kaiba's third level was "The Reign of Obelisk" whatever it played: a deck of Blue-Eyes, in all but the preset's name.
#[test]
fn a_title_follows_the_deck_the_settings_deal() {
    let Some((world, _)) = world() else { return };
    let title = |id, s: &Switches| world.npc_title_for(id, s).unwrap();
    assert_eq!(title(125, &Switches::PRINTED), "Legacy of the White Dragon");
    assert_eq!(title(125, &Switches::NONE), "White Dragon Onslaught");
    assert_eq!(title(124, &Switches::ALL), "The Ultimate Dragon", "still the preset's deck, but for the banlist");
    assert_eq!(title(121, &Switches::NONE), "Miracle Magic");
    assert_eq!(title(121, &Switches::ALL), "The Pharaoh's Magicians");
    // The setting, live: the roster and the Hall's deck view.
    for (cards, expected) in [("on", "Legacy of the White Dragon"), ("off", "White Dragon Onslaught")] {
        world.settings.set("more-cards", cards).unwrap();
        assert_eq!(world.npc_title(125).as_deref(), Some(expected));
        assert!(yo3_server::tag::decks(&world, 1).contains(&format!("deck|2|{expected}\n")));
    }
}

/// The served list names each level's deck of the moment, and leaves a game NPC's preset to the client's own texts.
#[test]
fn the_launchers_list_has_the_titles_of_the_decks_in_play() {
    let Some((world, _)) = world() else { return };
    for switches in combinations() {
        let served = yo3_data::added::Added::parse(&world.added_render(&switches)).unwrap();
        for (id, level) in served.game_npcs.iter().flat_map(|n| n.ids().into_iter().zip(&n.levels)) {
            let title = world.npc_title_for(id, &switches).unwrap();
            assert_eq!(level.title.as_ref().unwrap_or(&world.npc_preset_titles[&id]), &title, "{id} {switches:?}");
            assert_eq!((&level.anime_title, &level.classic_title), (&None, &None));
        }
        for (id, level) in served.npcs.iter().flat_map(|n| n.ids().into_iter().zip(&n.levels)) {
            assert_eq!(Some(&level.title), world.npc_title_for(id, &switches).as_ref(), "{id} {switches:?}");
        }
    }
}

/// Words of titles that are the character's world, not the cards that happen to share them.
const THEIR_WORLD: [(&str, &str); 10] = [("Dartz", "soldier"), ("Nightshroud", "spotlight"), ("Odion", "sealed"), ("Primo", "carrier"),
    ("Roman Goodwin", "bound"), ("Roman Goodwin", "deity"), ("Tetsu Trudge", "security"), ("Tetsu Trudge", "barricade"),
    ("Yami Bakura", "spirit"), ("Zigfried von Schroeder", "nibelung")];

/// A title that names cards of the deck it was written for ("Blackwing", "Orichalcos") names them only while the deck
/// holds them: with some cards out of play it plays stand-ins.
#[test]
fn a_title_names_no_card_its_deck_lacks_with_any_settings() {
    let Some((world, data)) = world() else { return };
    let named = |rows: &mut dyn Iterator<Item = u16>| -> HashSet<String> { rows.filter_map(|r| data.cards.by_row(r)).flat_map(|c| words(&c.name)).collect() };
    let mut wrong: HashMap<String, usize> = HashMap::new();
    for &id in &world.npcs {
        let all = [&world.npc_decks, &world.npc_anime_decks, &world.npc_classic_decks, &world.npc_presets];
        for switches in combinations() {
            let Some(deck) = world.npc_deck_for(id, &switches) else { continue };
            let ever = named(&mut all.iter().filter_map(|d| d.get(&id)).filter(|d| d.name == deck.name).flat_map(|d| d.main.iter().chain(&d.extra).copied()));
            let now = named(&mut deck.main.iter().chain(&deck.extra).copied());
            for word in words(&deck.name).intersection(&ever).filter(|w| !now.contains(*w)) {
                let name = &world.npc_names[&id];
                if THEIR_WORLD.contains(&(name.as_str(), word.as_str())) { continue }
                *wrong.entry(format!("{name} level {}: {:?} without a {word:?}", (id - 120) % 3 + 1, deck.name)).or_default() += 1;
            }
        }
    }
    let mut wrong: Vec<_> = wrong.into_iter().map(|(w, n)| format!("{w} ({n} of 16 settings)")).collect();
    wrong.sort();
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// A deck of another theme than the one its title was written for (under half its cards) has a title of its own.
#[test]
fn a_deck_of_other_cards_has_its_own_title() {
    let Some((world, data)) = world() else { return };
    let shared = |a: &[u16], b: &[u16]| {
        let mut b = b.to_vec();
        a.iter().filter(|r| b.iter().position(|x| x == *r).map(|i| b.swap_remove(i)).is_some()).count() as f64 / a.len().max(1) as f64
    };
    let mut wrong = vec![];
    for (id, level) in world.added.game_npcs.iter().flat_map(|n| n.ids().into_iter().zip(&n.levels)) {
        let preset = &data.npc_deck(id).unwrap().main;
        let own = level.title.is_some();
        let base = if own { &world.npc_decks[&id].main } else { preset };
        let decks = [(world.npc_decks.get(&id), own), (world.npc_anime_decks.get(&id), level.anime_title.is_some()), (world.npc_classic_decks.get(&id), level.classic_title.is_some())];
        wrong.extend(decks.into_iter().filter_map(|(d, titled)| Some((d?, titled))).filter(|(d, titled)| !titled && shared(&d.main, base) < 0.5).map(|(d, _)| format!("{id}: {:?}", d.name)));
    }
    for (id, level) in world.added.npcs.iter().flat_map(|n| n.ids().into_iter().zip(&n.levels)) {
        let decks = [(world.npc_anime_decks.get(&id), level.anime_title.is_some()), (world.npc_classic_decks.get(&id), level.classic_title.is_some())];
        wrong.extend(decks.into_iter().filter_map(|(d, titled)| Some((d?, titled))).filter(|(d, titled)| !titled && shared(&d.main, &world.npc_decks[&id].main) < 0.5).map(|(d, _)| format!("{id}: {:?}", d.name)));
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[test]
fn signature_plays_follow_the_level_and_the_card_pool() {
    let Some((world, data)) = world() else { return };
    let check = |id, switches: &Switches, cards: &[&str]| {
        let d = world.npc_deck_for(id, switches).unwrap();
        let names: Vec<_> = d.main.iter().chain(&d.extra).map(|r| data.cards.by_row(*r).unwrap().name.as_str()).collect();
        assert_eq!(d.main.len(), 40, "{id}: {}", d.name);
        for card in cards {
            assert!(names.contains(card), "{id}: {} missing {card}", d.name);
        }
    };
    for mode in [Switches::PRINTED, Switches::ALL] {
        check(122, &mode, &["The True Name", "Slifer the Sky Dragon", "Berserker Soul", "Dark Magician"]);
        check(146, &mode, &["Reversal Quiz", "Magic Cylinder", "Silent Magician LV8", "Berserkion the Electromagna Warrior"]);
        check(149, &mode, &["Elemental Hero Neos", "A Hero Emerges", "Miracle Fusion"]);
        check(173, &mode, &["Effect Veiler", "Boost Warrior", "One for One", "Stardust Trail", "Stardust Illumination",
            "Quickdraw Synchron", "Junk Speeder", "Accel Synchro Stardust Dragon", "Formula Synchron", "Stardust Dragon", "Shooting Star Dragon"]);
        check(128, &mode, &["Red-Eyes B. Dragon", "Time Wizard", "Graceful Dice", "Skull Dice"]);
    }
    check(147, &Switches::ALL, &["Heart of the Underdog", "Elemental Hero Avian"]);
    check(148, &Switches::ALL, &["Hero Dice"]);
    check(149, &Switches::ALL, &["Miracle Draw", "Hero Dice"]);
    check(128, &Switches::NONE, &["Time Wizard", "Graceful Dice", "Skull Dice"]);
    let original = data.npc_deck(122).unwrap();
    assert_eq!(world.npc_deck_for(122, &Switches::NONE).unwrap().main, original.main);
    for id in [122, 128, 146, 149, 173] {
        assert_ne!(world.npc_title_for(id, &Switches::ALL), world.npc_title_for(id, &Switches::PRINTED), "{id}");
    }
}
