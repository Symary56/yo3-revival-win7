//! Hidden luck through the real core. A scenario follows the commands at both clients after each answer.
use yo3_server::duelcheck::scenario::{Action::*, Scenario, card, engine_dir};
use yo3_server::engine::{Engine, Spawn, SpawnPlace::{self, *}};
use yo3_server::ocg::{Response, idle, msg};
use yo3_server::{npc, settings::Live};

fn at(team: u32, place: SpawnPlace, name: &str) -> Spawn { Spawn { team, place, cid: card(name) } }

fn duel(skill: &str, bottom: &[u16], field: &[Spawn]) -> Option<Scenario> {
    let dir = engine_dir()?;
    let mut mine = vec![card("Feral Imp"); 40];
    mine[..bottom.len()].copy_from_slice(bottom);
    let skills = [(0, skill.to_string())];
    Some(Scenario::start_skills_field(&dir, 7, 8000, [(&mine, &[]), (&[card("Feral Imp"); 40], &[])], &skills, field).unwrap())
}

fn clean(s: &Scenario) {
    assert!(s.problems.is_empty(), "{:#?}\n{}", s.problems, s.context());
}

#[test]
fn a_host_can_switch_luck_off_independently_of_destiny_draw() {
    let live = Live::open(None, vec![]).unwrap();
    let now = live.now();
    assert_eq!(now.value("npc-luck"), "on");
    assert_eq!(live.set("npc-luck", "off").unwrap(), "npc-luck is now off (applies at the next duel)");
    assert_eq!(now.value("npc-luck"), "on", "duels in progress keep their settings");
    assert_eq!(live.now().value("npc-luck"), "off");
    assert!(!live.now().destiny_draw);
    assert!(live.set("npc-luck", "always").is_err());
    for name in ["Yami Yugi", "Yugi Muto", "Jaden Yuki", "Yusei Fudo", "Ishizu Ishtar", "Sartorius", "Z-one", "Joey Wheeler"] {
        let style = npc::style(name);
        let skill = if name == "Joey Wheeler" { "joey_luck" } else { "perfect_luck" };
        assert!(style["skills"].as_array().unwrap().iter().any(|s| s == skill), "{name}");
        assert!(npc::without_powers(Some(&style)).get("skills").is_none());
    }
    assert_eq!(npc::style("Joey Wheeler")["skills"], serde_json::json!(["joey_luck"]));
    assert!(npc::is_luck("foresight") && !npc::is_luck("heart_of_the_cards"), "Carly's glimpse goes off with it");
}

#[test]
fn the_top_card_is_named_without_destiny_draw_or_moving_it() {
    for (name, place) in [("The True Name", Hand), ("Archfiend's Oath", Spell), ("Gishki Diviner", Monster)] {
        let Some(mut s) = duel("perfect_luck", &[], &[at(0, place, name)]) else { return };
        s.declare_card(Some(card(name))); // a blind bot would miss
        s.run(&[Activate(card(name))]).unwrap();
        assert_eq!(s.count(0, "hand", card("Feral Imp")), 7, "{name}: {}", s.context());
        clean(&s);
    }
}

// Follow the individual responses: the reveal can precede a separate chain or idle prompt.
fn activate_until(s: &mut Scenario, cid: u16, kind: u64) -> serde_json::Value {
    let index = s.prompt()["activates"].as_array().unwrap().iter().position(|c| c["cid"] == cid).unwrap();
    s.respond(Response::IdleCmd { action: idle::ACTIVATE, index: Some(index) }.json()).unwrap();
    for _ in 0..10 {
        if let Some(m) = s.messages().iter().find(|m| m["type"] == kind) { return m.clone() }
        if s.prompt()["type"] == msg::SELECT_IDLECMD { break }
        s.pass().unwrap();
    }
    panic!("missing message {kind}: {}", s.context())
}

fn shooting_star(s: &mut Scenario, tuner: u16) -> usize {
    s.run_both([&[EndTurn], &[EndTurn]]).unwrap();
    let reveal = activate_until(s, card("Shooting Star Dragon"), msg::CONFIRM_DECKTOP);
    let five = reveal["cards"].as_array().unwrap();
    assert_eq!(five.len(), 5);
    five.iter().filter(|c| c["cid"] == tuner).count()
}

#[test]
fn shooting_star_excavates_only_the_tuners_that_are_left() {
    for (skill, available, expected) in [("perfect_luck", 6, 5), ("perfect_luck", 2, 2), ("perfect_luck", 0, 0), ("joey_luck", 6, 0)] {
        let tuner = card("Junk Synchron");
        let Some(mut s) = duel(skill, &vec![tuner; available], &[at(0, Monster, "Shooting Star Dragon")]) else { return };
        assert_eq!(shooting_star(&mut s, tuner), expected, "{skill} with {available} Tuners");
        clean(&s);
    }
}

#[test]
fn diamond_dude_finds_a_normal_spell_but_pot_of_greed_draws_normally() {
    let pot = card("Pot of Greed");
    let Some(mut s) = duel("perfect_luck", &[pot], &[at(0, Monster, "Destiny Hero - Diamond Dude"), at(0, Hand, "Pot of Greed")]) else { return };
    s.run(&[Activate(pot)]).unwrap();
    assert_eq!(s.count(0, "hand", card("Feral Imp")), 8);
    s.run(&[Activate(card("Destiny Hero - Diamond Dude"))]).unwrap();
    assert_eq!(s.count(0, "grave", pot), 2, "{}", s.context());
    clean(&s);
}

#[test]
fn reasoning_avoids_the_declared_level_and_monster_gate_finds_a_real_summon() {
    for name in ["Reasoning", "Monster Gate"] {
        let dragon = card("Blue-Eyes White Dragon");
        let Some(mut s) = duel("perfect_luck", &[dragon], &[at(0, Hand, name), at(0, Monster, "Mystical Elf")]) else { return };
        s.declare_number(Some(4));
        s.run(&[Activate(card(name))]).unwrap();
        assert_eq!(s.count(0, "mzone", dragon), 1, "{name}: {}", s.context());
        clean(&s);
    }
}

#[test]
fn the_die_is_high_for_graceful_dice_but_snipe_hunter_needs_two_through_five() {
    let hunter = card("Snipe Hunter");
    let Some(mut s) = duel("perfect_luck", &[], &[at(0, Hand, "Graceful Dice"), at(0, Monster, "Snipe Hunter"),
        at(1, Monster, "Blue-Eyes White Dragon")]) else { return };
    s.run(&[Activate(card("Graceful Dice"))]).unwrap();
    assert_eq!(s.attack_of(0, hunter), Some(2100));
    s.prefer(&[(1, card("Blue-Eyes White Dragon"))]);
    s.run(&[Activate(hunter)]).unwrap();
    assert_eq!(s.count(1, "grave", card("Blue-Eyes White Dragon")), 1);
    clean(&s);
}

// Same hand and field on every seed. Reuse the process to exercise duel reset as well as both callers.
// On a miss, trying the other answer or using the bot's look-ahead must not turn it into a win.
fn wizard(engine: &mut Engine, seed: u64, skill: &str, call: Option<usize>) -> bool {
    let mut mine = [card("Tri-Horned Dragon"); 40];
    let mut theirs = [card("Cosmo Queen"); 40];
    mine[0] = card("Time Wizard");
    theirs[0] = card("Blue-Eyes White Dragon");
    engine.spawn_at_start(vec![at(0, Monster, "Time Wizard"), at(1, Monster, "Blue-Eyes White Dragon")]);
    let mut a = engine.new_duel_with(seed, 8000, [(&mine, &[]), (&theirs, &[])], &Default::default(), &[(0, skill.into())]).unwrap();
    let mut called = 0;
    let mut talk = yo3_server::banter::Banter::of("Joey Wheeler", 0, "Player", seed).unwrap();
    for _ in 0..10 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        let lines = talk.observe(&a.messages, &mut TableTalk);
        if let Some(toss) = a.messages.iter().find(|m| m["type"] == msg::TOSS_COIN) {
            let won = toss["results"][0] == (called == 0);
            let reactions = &yo3_server::banter::table()["Joey Wheeler"][if won { "coin_win" } else { "coin_miss" }];
            assert!(lines.iter().any(|s| reactions.contains(&s.text.as_str())), "seed {seed}: {lines:?}");
            assert!(a.messages.iter().any(|m| m["type"] == msg::MOVE && m["cid"] == if won { theirs[0] } else { mine[0] }));
            return won;
        }
        let p = a.messages.last().unwrap();
        let answer = match p["type"].as_u64().unwrap() {
            msg::SELECT_IDLECMD => {
                if call.is_none() {
                    let choice = engine.think(npc::style("Joey Wheeler")).unwrap();
                    assert_eq!(choice["action"], idle::ACTIVATE, "the bot must risk its miss: {choice}");
                }
                Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json()
            }
            msg::SELECT_CHAIN => Response::Chain(None).json(),
            msg::SELECT_OPTION => {
                called = call.unwrap_or_else(|| engine.think(npc::style("Joey Wheeler")).unwrap()["index"].as_u64().unwrap() as usize);
                Response::Option(called).json()
            }
            _ => panic!("{p}"),
        };
        a = engine.respond(answer).unwrap();
    }
    panic!("no toss")
}

#[test]
fn joey_is_very_lucky_but_cannot_predict_away_his_misses() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    let mut misses = vec![];
    for seed in 1..=100 {
        if !wizard(&mut engine, seed, "joey_luck", Some(0)) { misses.push(seed); }
    }
    assert!((1..=15).contains(&misses.len()), "missed on {misses:?}");
    let miss = misses[0];
    assert!(!wizard(&mut engine, miss, "joey_luck", Some(0)), "replay");
    assert!(!wizard(&mut engine, miss, "joey_luck", None), "bot saw its miss");
    for call in [0, 1] {
        assert!(wizard(&mut engine, miss, "perfect_luck", Some(call)));
    }
}

#[test]
fn underdog_continues_on_normals_and_stops_when_none_remain() {
    let Some(dir) = engine_dir() else { return };
    let normal = card("Feral Imp");
    let dog = card("Heart of the Underdog");
    let mut deck = [card("Mystical Space Typhoon"); 40];
    deck[0] = normal;
    deck[1] = normal;
    deck[2] = normal;
    let mut s = Scenario::start_skills_field(&dir, 7, 8000, [(&deck, &[]), (&[normal; 40], &[])],
        &[(0, "heart_of_the_cards".into()), (0, "perfect_luck".into())], &[at(0, Spell, "Heart of the Underdog")]).unwrap();
    s.run(&[Chain(dog), Chain(dog), Chain(dog)]).unwrap();
    assert_eq!(s.count(0, "hand", normal), 3, "{}", s.context());
    assert_eq!(s.count(0, "hand", deck[3]), 6, "{}", s.context());
    clean(&s);
}

#[test]
fn delinquent_duo_keeps_the_random_hand_message_and_the_opponents_choice() {
    let Some(dir) = engine_dir() else { return };
    let dragon = card("Blue-Eyes White Dragon");
    let deck = [card("Feral Imp"); 40];
    for seed in [1, 3, 7] {
        let mut s = Scenario::start_skills_field(&dir, seed, 8000, [(&deck, &[]), (&deck, &[])], &[(0, "perfect_luck".into())],
            &[at(0, Hand, "Delinquent Duo"), at(1, Hand, "Blue-Eyes White Dragon")]).unwrap();
        s.run_to(&[Activate(card("Delinquent Duo"))], |p| p["type"] == msg::SELECT_CARD && p["player"] == 1).unwrap();
        assert_eq!(s.count(1, "grave", dragon), 1, "{}", s.context());
        assert!(s.messages().iter().any(|m| m["type"] == msg::RANDOM_SELECTED));
        s.run(&[]).unwrap();
        assert_eq!(s.count(1, "grave", card("Feral Imp")), 1);
        clean(&s);
    }
}

#[test]
fn the_anime_shooting_star_and_a_card_the_game_never_had() {
    let Some(dir) = engine_dir() else { return };
    let tuner = card("Junk Synchron");
    let mut mine = [card("Feral Imp"); 40];
    mine[..12].fill(tuner); // Even if the opening hand and both draws take Tuners, five remain.
    let miracle = card("Miracle Draw");
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&mine, &[]), (&[mine[6]; 40], &[])], &[(0, "perfect_luck".into())],
        &[at(0, Monster, "Shooting Star Dragon"), at(0, Spell, "Miracle Draw")]).unwrap();
    s.declare_card(Some(tuner));
    s.run(&[Chain(miracle)]).unwrap();
    assert_eq!((s.lp(0), s.lp(1)), (8000, 7000));
    assert_eq!(shooting_star(&mut s, tuner), 5);
    clean(&s);
}

#[test]
fn a_tag_partner_cannot_give_a_player_its_luck() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    // Same activation on each turn. Only the active human gets a name prompt, including
    // on the team that swaps decks before its first turn. Pass the wrong name every time.
    let mut deck = [card("Feral Imp"); 40];
    deck[0] = card("Archfiend's Oath");
    let partner = vec![card("Feral Imp"); 40];
    engine.tag_partners([(partner.clone(), vec![]), (partner, vec![])]);
    engine.spawn_at_start(vec![at(0, Spell, "Archfiend's Oath"), at(1, Spell, "Archfiend's Oath")]);
    let mut a = engine.new_duel_with(3, 8000, [(&deck, &[]), (&deck, &[])], &Default::default(),
        &[(0, "perfect_luck_partner".into()), (1, "perfect_luck".into())]).unwrap();
    let mut activations = vec![];
    let mut asked = vec![];
    for _ in 0..100 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        let p = a.messages.last().unwrap();
        let player = p["player"].as_u64().unwrap_or_default();
        let answer = match p["type"].as_u64().unwrap() {
            msg::SELECT_IDLECMD if activations.len() == 4 => break,
            msg::SELECT_IDLECMD if activations.last() != Some(&player) => {
                activations.push(player);
                Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json()
            }
            msg::SELECT_IDLECMD => Response::IdleCmd { action: idle::TO_EP, index: None }.json(),
            msg::ANNOUNCE_CARD => {
                asked.push(activations.len());
                Response::CardName(u64::from(card("Archfiend's Oath"))).json()
            }
            _ => yo3_server::translate::bot_answer(p),
        };
        a = engine.respond(answer).unwrap();
    }
    assert_eq!(activations, [0, 1, 0, 1]);
    assert_eq!(asked, [1, 2]);
}

#[test]
fn every_coin_of_barrel_dragon_and_every_die_of_orgoth_counts() {
    let dragon = card("Barrel Dragon");
    let Some(mut s) = duel("perfect_luck", &[], &[at(0, Monster, "Barrel Dragon"), at(1, Monster, "Blue-Eyes White Dragon")]) else { return };
    s.prefer(&[(1, card("Blue-Eyes White Dragon"))]);
    s.run(&[]).unwrap();
    let toss = activate_until(&mut s, dragon, msg::TOSS_COIN);
    assert_eq!(toss["results"], serde_json::json!([true, true, true]));
    s.run(&[]).unwrap();
    assert_eq!(s.count(1, "grave", card("Blue-Eyes White Dragon")), 1);
    clean(&s);
    let orgoth = card("Orgoth the Relentless");
    let mut s = duel("perfect_luck", &[], &[at(0, Monster, "Orgoth the Relentless")]).unwrap();
    s.run(&[Activate(orgoth)]).unwrap();
    assert_eq!(s.attack_of(0, orgoth), Some(4300), "{}", s.context());
    clean(&s);
}

#[test]
fn summon_dice_uses_the_graveyard_when_the_hand_has_no_high_level_monster() {
    let Some(mut s) = duel("perfect_luck", &[], &[at(0, Grave, "Blue-Eyes White Dragon"), at(0, Hand, "Summon Dice")]) else { return };
    s.run(&[Activate(card("Summon Dice"))]).unwrap();
    assert_eq!(s.count(0, "mzone", card("Blue-Eyes White Dragon")), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn arcana_spread_needs_tails_when_only_the_graveyard_has_a_summon() {
    let Some(mut s) = duel("perfect_luck", &[], &[at(0, Grave, "Time Wizard"), at(0, Hand, "Arcana Spread")]) else { return };
    s.run(&[Activate(card("Arcana Spread"))]).unwrap();
    assert_eq!(s.count(0, "mzone", card("Time Wizard")), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn star_blaster_rolls_the_difference_between_the_monsters_levels() {
    let Some(dir) = engine_dir() else { return };
    let deck = [card("Feral Imp"); 40];
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&deck, &[]), (&deck, &[])], &[(0, "perfect_luck".into())],
        &[at(0, Monster, "Mystical Elf"), at(0, Hand, "Star Blaster"), at(0, Hand, "Blue-Eyes White Dragon")]).unwrap();
    s.run(&[Activate(card("Star Blaster"))]).unwrap();
    assert_eq!(s.count(0, "mzone", card("Blue-Eyes White Dragon")), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn joey_rolls_high_but_still_gets_some_ordinary_dice() {
    let Some(dir) = engine_dir() else { return };
    // The anime card rolls while choosing its target. The printed card rolls when resolving.
    for anime in [false, true] {
        let mut engine = Engine::start_with(&dir, anime).unwrap();
        let mut deck = [card("Kuriboh"); 40];
        deck[0] = card("Graceful Dice");
        let mut sixes = 0;
        for seed in 1..=100 {
            let mut talk = yo3_server::banter::Banter::of("Joey Wheeler", 0, "Player", seed).unwrap();
            engine.spawn_at_start(vec![at(0, Hand, "Graceful Dice"), at(0, Monster, "Kuriboh")]);
            let mut a = engine.new_duel_with(seed, 8000, [(&deck, &[]), (&[deck[1]; 40], &[])], &Default::default(), &[(0, "joey_luck".into())]).unwrap();
            for step in 0..12 {
                assert!(a.errors.is_empty(), "{:?}", a.errors);
                let lines = talk.observe(&a.messages, &mut TableTalk);
                if let Some(m) = a.messages.iter().find(|m| m["type"] == msg::TOSS_DICE) {
                    let face = m["results"][0].as_u64().unwrap();
                    assert!((1..=6).contains(&face));
                    for (number, kind) in [(6, "six"), (1, "one")] {
                        let reactions = &yo3_server::banter::table()["Joey Wheeler"][kind];
                        assert_eq!(lines.iter().any(|s| reactions.contains(&s.text.as_str())), face == number, "anime {anime}, seed {seed}, roll {face}");
                    }
                    if face == 6 { sixes += 1; }
                    break;
                }
                assert!(step < 11, "no roll");
                let p = a.messages.last().unwrap();
                let answer = if p["type"] == msg::SELECT_IDLECMD {
                    Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json()
                } else { yo3_server::translate::bot_answer(p) };
                a = engine.respond(answer).unwrap();
            }
        }
        assert!((80..100).contains(&sixes), "rolled {sixes} sixes in 100 duels");
    }
}

#[test]
fn duality_offers_an_available_dragon_and_leaves_the_selection_to_the_player() {
    let dragon = card("Blue-Eyes White Dragon");
    let Some(mut s) = duel("perfect_luck", &[dragon], &[at(0, Hand, "Pot of Duality")]) else { return };
    s.prefer(&[(0, dragon)]);
    s.run(&[Activate(card("Pot of Duality"))]).unwrap();
    assert_eq!(s.count(0, "hand", dragon), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn a_type_guess_and_a_name_guess_remain_unassisted_for_joey() {
    let quiz = card("Reversal Quiz");
    let oath = card("Archfiend's Oath");
    for (skill, lp) in [("perfect_luck", (8000, 7500)), ("joey_luck", (7500, 8000))] {
        let Some(mut s) = duel(skill, &[], &[at(0, Spell, "Archfiend's Oath"), at(0, Hand, "Reversal Quiz")]) else { return };
        s.declare_card(Some(oath));
        s.choose_options(&[2]); // Trap. The top card is a Normal Monster.
        s.run(&[Activate(oath)]).unwrap();
        assert_eq!(s.count(0, "hand", card("Feral Imp")), if skill == "joey_luck" { 6 } else { 7 });
        s.run(&[Activate(quiz)]).unwrap();
        assert_eq!((s.lp(0), s.lp(1)), lp, "{}", s.context());
        clean(&s);
    }
}

#[test]
fn sartorius_gets_a_summon_from_selection_of_fate_even_when_the_opponent_picks() {
    let Some(dir) = engine_dir() else { return };
    let deck = [card("Dian Keto the Cure Master"); 40];
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&deck, &[]), (&deck, &[])], &[(0, "perfect_luck".into())],
        &[at(0, Hand, "Selection of Fate"), at(0, Hand, "Blue-Eyes White Dragon")]).unwrap();
    s.run(&[Activate(card("Selection of Fate"))]).unwrap();
    assert_eq!(s.count(0, "mzone", card("Blue-Eyes White Dragon")), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn ace_of_wand_helps_the_controller_of_the_luck_skill() {
    let Some(dir) = engine_dir() else { return };
    let deck = [card("Feral Imp"); 40];
    for (side, lp) in [(0, (11000, 8000)), (1, (8000, 5000))] {
        let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&deck, &[]), (&deck, &[])], &[(0, "perfect_luck".into())],
            &[at(0, SpellSet, "Ace of Wand"), at(0, Hand, "Dark Hole"), at(side, Monster, "Blue-Eyes White Dragon")]).unwrap();
        s.prefer(&[(0, card("Feral Imp"))]);
        s.run(&[EndTurn, Activate(card("Dark Hole")), Chain(card("Ace of Wand"))]).unwrap();
        assert_eq!((s.lp(0), s.lp(1)), lp, "{}", s.context());
        clean(&s);
    }
}

#[test]
fn mind_crush_names_a_card_that_is_actually_in_the_opposing_hand() {
    let Some(mut s) = duel("perfect_luck", &[], &[at(0, SpellSet, "Mind Crush")]) else { return };
    s.declare_card(Some(card("Mind Crush")));
    s.run(&[EndTurn, Activate(card("Mind Crush"))]).unwrap();
    assert_eq!(s.count(1, "grave", card("Feral Imp")), 6, "{}", s.context());
    clean(&s);
}

#[test]
fn summon_pass_guesses_the_card_that_was_drawn_without_changing_it() {
    let Some(dir) = engine_dir() else { return };
    let mine = [card("Feral Imp"); 40];
    let theirs = [card("Dian Keto the Cure Master"); 40];
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&mine, &[]), (&theirs, &[])],
        &[(0, "perfect_luck".into())], &[at(1, Spell, "Summon Pass")]).unwrap();
    s.choose_options(&[0]); // A blind caller says Monster. The opponent draws a Spell.
    s.run(&[Summon(mine[0])]).unwrap();
    assert_eq!(s.count(1, "hand", theirs[0]), 6);
    assert_eq!(s.count(0, "mzone", mine[0]), 1);
    clean(&s);
}

#[test]
fn time_wizard_still_uses_the_called_coin_in_the_anime_pool() {
    let Some(dir) = engine_dir() else { return };
    let deck = [card("Feral Imp"); 40];
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&deck, &[]), (&deck, &[])], &[(0, "perfect_luck".into())],
        &[at(0, Monster, "Time Wizard"), at(1, Monster, "Blue-Eyes White Dragon")]).unwrap();
    s.choose_options(&[1]); // Tails. The reviewed map keeps the printed monster, even in anime duels.
    s.run(&[Activate(card("Time Wizard"))]).unwrap();
    assert_eq!(s.count(1, "grave", card("Blue-Eyes White Dragon")), 1, "{}", s.context());
    clean(&s);
}

struct TableTalk;
impl yo3_server::banter::Duel for TableTalk {
    fn tuner(&self, cid: u16) -> bool { cid == card("Junk Synchron") }
    fn card_name(&self, cid: u16) -> Option<&str> {
        ["Feral Imp", "The True Name", "Miracle Draw", "Time Wizard", "Shooting Star Dragon"]
            .into_iter().find(|name| card(name) == cid)
    }
    fn card_atk(&self, _: u16) -> u32 { 0 }
    fn hand(&mut self, _: u64) -> Vec<u16> { panic!("a declaration must not read a hand") }
}

fn link(name: &str, player: u8, size: u8) -> serde_json::Value {
    serde_json::json!({"type":msg::CHAINING,"controller":player,"cid":card(name),"location":8,"sequence":0,"chain_size":size})
}

#[test]
fn paired_stats_count_each_die_and_only_the_resolving_players_roll() {
    use serde_json::json;
    use yo3_server::{ocg::message::Event, signatures::{Counts, Tracker}};
    let mut tracker = Tracker::default();
    let mut counts = Counts::default();
    for m in [link("Orgoth the Relentless", 0, 1), json!({"type":msg::CHAIN_SOLVING,"chain_size":1}),
        json!({"type":msg::TOSS_DICE,"player":1,"results":[1]}),
        json!({"type":msg::TOSS_DICE,"player":0,"results":[6,3,6]})] {
        let event = Event::parse(&m).unwrap().unwrap();
        if let Some((seat, play)) = tracker.observe(&event, |_| false) {
            assert_eq!(seat, 0);
            counts.record(play);
        }
    }
    assert_eq!((counts.rolls, counts.sixes), (3, 2));
}

#[test]
fn joey_reacts_to_the_actual_call_even_across_batches_and_chained_effects() {
    use serde_json::json;
    for (face, won) in [(true, false), (false, true)] {
        let mut b = yo3_server::banter::Banter::of("Joey Wheeler", 1, "Player", 1).unwrap();
        b.observe(&[link("Time Wizard", 1, 1), link("Time Wizard", 0, 2)], &mut TableTalk);
        assert!(b.observe(&[json!({"type":msg::CHAIN_SOLVING,"chain_size":2}),
            json!({"type":msg::HINT,"player":0,"hint_type":4,"hint":60}),
            json!({"type":msg::TOSS_COIN,"player":0,"results":[true]})], &mut TableTalk).is_empty());
        b.observe(&[json!({"type":msg::CHAIN_SOLVING,"chain_size":1}),
            json!({"type":msg::HINT,"player":1,"hint_type":4,"hint":61})], &mut TableTalk);
        let out = b.observe(&[json!({"type":msg::TOSS_COIN,"player":1,"results":[face]})], &mut TableTalk);
        assert_eq!(out.len(), 1);
        let lines = &yo3_server::banter::table()["Joey Wheeler"][if won { "coin_win" } else { "coin_miss" }];
        assert!(lines.contains(&out[0].text.as_str()), "{}", out[0].text);
        assert!(b.observe(&[json!({"type":msg::CHAIN_END}), json!({"type":msg::TOSS_COIN,"player":1,"results":[!face]})], &mut TableTalk).is_empty());
    }
}

#[test]
fn heroes_announce_only_a_public_call_by_their_own_card() {
    use serde_json::json;
    let call = json!({"type":msg::HINT,"player":0,"hint_type":8,"hint":41392891,"hint_cid":card("Feral Imp")});
    for (name, spell) in [("Yami Yugi", "The True Name"), ("Jaden Yuki", "Miracle Draw")] {
        let mut b = yo3_server::banter::Banter::of(name, 0, "Player", 1).unwrap();
        assert!(b.observe(&[call.clone(), link(spell, 1, 1), call.clone(), json!({"type":msg::CHAIN_END})], &mut TableTalk).is_empty());
        let out = b.observe(&[link(spell, 0, 1), call.clone()], &mut TableTalk);
        assert_eq!(out.len(), 1);
        assert!(out[0].text.contains("Feral Imp"));
    }
}

#[test]
fn yusei_chooses_the_accel_synchro_and_counts_the_revealed_tuners() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    let star = card("Shooting Star Dragon");
    let junk = card("Junk Synchron");
    let mine = [junk; 40];
    let theirs = [card("Feral Imp"); 40];
    engine.spawn_at_start(vec![at(1, Monster, "Stardust Dragon"), at(1, Monster, "Formula Synchron")]);
    let mut a = engine.new_duel_with(7, 8000, [(&theirs, &[]), (&mine, &[star, card("Stardust Dragon"), card("Formula Synchron")])], &Default::default(), &[(1, "perfect_luck".into())]).unwrap();
    let mut summoned = false;
    let mut talk = yo3_server::banter::Banter::of("Yusei Fudo", 1, "Player", 42).unwrap();
    for _ in 0..50 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        let lines = talk.observe(&a.messages, &mut TableTalk);
        for m in &a.messages {
            if m["type"] == msg::SPSUMMONING && m["cid"] == star { summoned = true; }
            if m["type"] == msg::CONFIRM_DECKTOP {
                assert!(summoned);
                assert_eq!(m["cards"].as_array().unwrap().iter().filter(|c| c["cid"] == junk).count(), 5);
                assert!(lines.iter().any(|l| l.text.contains("five Tuners")), "{lines:?}");
                return;
            }
        }
        let p = a.messages.last().unwrap();
        let answer = if p["player"] == 1 {
            let v = engine.think(npc::style("Yusei Fudo")).unwrap();
            assert!(!(p["type"] == msg::SELECT_IDLECMD && (v["action"] == idle::TO_EP || v["action"] == idle::TO_BP)),
                "passed the opportunity, summoned={summoned}: {p}");
            v
        } else if p["type"] == msg::SELECT_IDLECMD {
            Response::IdleCmd { action: idle::TO_EP, index: None }.json()
        } else { yo3_server::translate::bot_answer(p) };
        a = engine.respond(answer).unwrap();
    }
    panic!("Yusei never revealed his cards")
}

#[test]
fn anime_berserker_soul_finds_the_remaining_monster_then_stops() {
    let Some(dir) = engine_dir() else { return };
    let soul = card("Berserker Soul");
    let small = card("Feral Imp");
    let spell = card("Dian Keto the Cure Master");
    let mut deck = [spell; 40];
    deck[0] = card("Mystical Elf");
    let mut s = Scenario::start_anime_skills_field(&dir, 7, 8000, [(&deck, &[]), (&[spell; 40], &[])], &[(0, "perfect_luck".into())],
        &[at(0, Monster, "Feral Imp"), at(0, SpellSet, "Berserker Soul")]).unwrap();
    s.run_to(&[Attack(small)], |p| p["type"] == msg::SELECT_CHAIN &&
        p["selects"].as_array().is_some_and(|a| a.iter().any(|c| c["cid"] == soul))).unwrap();
    let index = s.prompt()["selects"].as_array().unwrap().iter().position(|c| c["cid"] == soul).unwrap();
    s.respond(Response::Chain(Some(index)).json()).unwrap();
    s.run(&[]).unwrap();
    assert_eq!(s.count(0, "grave", deck[0]), 1, "{}", s.context());
    if s.prompt()["type"] == msg::SELECT_BATTLECMD && s.prompt()["attacks"].as_array().is_some_and(|a| !a.is_empty()) {
        s.run(&[Attack(small)]).unwrap();
    }
    assert_eq!(s.count(0, "hand", spell), 1, "{}", s.context());
    clean(&s);
}

#[test]
fn the_true_name_announces_the_real_call_before_the_reveal_and_reaches_slifer() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    let name = card("The True Name");
    let god = card("Slifer the Sky Dragon");
    let mut mine = [card("Feral Imp"); 40];
    mine[0] = name;
    mine[1] = god;
    engine.spawn_at_start(vec![at(0, Hand, "The True Name")]);
    let mut a = engine.new_duel_with(17, 8000, [(&mine, &[]), (&[mine[2]; 40], &[])], &Default::default(), &[(0, "perfect_luck".into())]).unwrap();
    let mut voice = yo3_server::banter::Banter::of("Yami Yugi", 0, "Player", 7).unwrap();
    let mut declared = false;
    let mut revealed = false;
    let mut track = yo3_server::signatures::Tracker::default();
    let mut totals = yo3_server::signatures::Counts::default();
    for _ in 0..24 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        for m in &a.messages {
            if let Some(event) = yo3_server::ocg::message::Event::lenient(m).unwrap()
                && let Some((0, play)) = track.observe(&event, |_| false) { totals.record(play); }
            for s in voice.observe(std::slice::from_ref(m), &mut TableTalk) {
                if s.text.contains("Feral Imp") { assert!(!revealed); declared = true; }
            }
            if m["type"] == msg::CONFIRM_DECKTOP {
                assert!(declared, "the declaration must be public first");
                revealed = true;
            }
            if m["type"] == msg::MOVE && m["cid"] == god {
                assert!(revealed);
                assert_eq!((totals.activations[&name], totals.names, totals.hits), (1, 1, 1));
                return;
            }
        }
        let p = a.messages.last().unwrap();
        let answer = match p["type"].as_u64().unwrap() {
            msg::SELECT_IDLECMD => Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json(),
            msg::SELECT_CHAIN => Response::Chain(None).json(),
            _ => yo3_server::translate::bot_answer(p),
        };
        a = engine.respond(answer).unwrap();
    }
    panic!("the declared name never led to Slifer")
}

/// `who` starts duel `seed` with Cup of Ace (heads: they draw 2, tails: the opponent does): how the coin lands if the bot
/// activates it in its turn, None if it leaves the cup alone. `force` activates it first thing, whatever the bot thinks.
fn cup(engine: &mut Engine, seed: u64, who: &str, skills: &[(u32, String)], force: bool) -> Option<bool> {
    engine.spawn_at_start(vec![at(0, Hand, "Cup of Ace")]);
    // Traps to Set: with a full hand the two cards drawn would only be discarded again.
    let mut mine = [card("Mirror Force"); 40];
    mine[0] = card("Cup of Ace");
    let mut a = engine.new_duel_with(seed, 8000, [(&mine, &[]), (&[card("Feral Imp"); 40], &[])], &Default::default(), skills).unwrap();
    let mut turns = 0;
    for _ in 0..60 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        if let Some(toss) = a.messages.iter().find(|m| m["type"] == msg::TOSS_COIN) {
            return Some(toss["results"][0] == true);
        }
        turns += a.messages.iter().filter(|m| m["type"] == msg::NEW_TURN).count();
        if turns > 1 { return None }
        let p = a.messages.last().unwrap();
        let answer = if p["type"] == msg::SELECT_IDLECMD && force {
            Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json()
        } else if p["player"] == 0 {
            engine.think(npc::style(who)).unwrap()
        } else {
            yo3_server::translate::bot_answer(p)
        };
        a = engine.respond(answer).unwrap();
    }
    panic!("the turn didn't end")
}

#[test]
fn an_ordinary_character_cannot_see_how_its_coin_will_land() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    let duels = 40;
    // Of the coins it chose to toss, some landed badly.
    let tossed: Vec<bool> = (1..=duels).filter_map(|seed| cup(&mut engine, seed, "Seto Kaiba", &[], false)).collect();
    let bad = tossed.iter().filter(|heads| !**heads).count();
    assert!(tossed.is_empty() || bad * 5 >= tossed.len(), "{bad} bad tosses of {}", tossed.len());
    // Its call is a guess too: both faces looked alike to it.
    let right = (1..=duels).filter(|&seed| wizard_of(&mut engine, seed, "Seto Kaiba", &[])).count();
    assert!((8..=32).contains(&right), "called {right} of {duels}");
}

#[test]
fn carly_glimpses_the_coin_but_cannot_change_it() {
    let Some(dir) = engine_dir() else { return };
    let mut engine = Engine::start(&dir).unwrap();
    let glimpse = [(0, "foresight".to_string())];
    let mut landed = std::collections::HashSet::new();
    for seed in 1..=20 {
        let heads = cup(&mut engine, seed, "Carly Carmine", &[], true).unwrap();
        assert_eq!(cup(&mut engine, seed, "Carly Carmine", &glimpse, true), Some(heads), "seed {seed}: the coin lands as it would have");
        assert_eq!(cup(&mut engine, seed, "Carly Carmine", &glimpse, false), heads.then_some(true), "seed {seed}: she skips only a bad toss");
        assert!(wizard_of(&mut engine, seed, "Carly Carmine", &glimpse), "seed {seed}: she calls what she saw");
        landed.insert(heads);
    }
    assert_eq!(landed.len(), 2, "both faces came up");
    // The glimpse is the active duelist's: a waiting partner's doesn't help the one playing.
    let partner = [(0, "foresight_partner".to_string())];
    let right = (1..=40).filter(|&seed| wizard_of(&mut engine, seed, "Carly Carmine", &partner)).count();
    assert!((8..=32).contains(&right), "called {right} of 40");
}

/// Time Wizard, activated whatever the bot thinks of it, the coin called by `who`: whether the call was right.
fn wizard_of(engine: &mut Engine, seed: u64, who: &str, skills: &[(u32, String)]) -> bool {
    let mut mine = [card("Tri-Horned Dragon"); 40];
    let mut theirs = [card("Cosmo Queen"); 40];
    mine[0] = card("Time Wizard");
    theirs[0] = card("Blue-Eyes White Dragon");
    engine.spawn_at_start(vec![at(0, Monster, "Time Wizard"), at(1, Monster, "Blue-Eyes White Dragon")]);
    let mut a = engine.new_duel_with(seed, 8000, [(&mine, &[]), (&theirs, &[])], &Default::default(), skills).unwrap();
    let mut called = 0;
    for _ in 0..12 {
        assert!(a.errors.is_empty(), "{:?}", a.errors);
        if let Some(toss) = a.messages.iter().find(|m| m["type"] == msg::TOSS_COIN) {
            return toss["results"][0] == (called == 0);
        }
        let p = a.messages.last().unwrap();
        let answer = match p["type"].as_u64().unwrap() {
            msg::SELECT_IDLECMD => Response::IdleCmd { action: idle::ACTIVATE, index: Some(0) }.json(),
            msg::SELECT_OPTION => {
                called = engine.think(npc::style(who)).unwrap()["index"].as_u64().unwrap();
                Response::Option(called as usize).json()
            }
            _ => yo3_server::translate::bot_answer(p),
        };
        a = engine.respond(answer).unwrap();
    }
    panic!("no toss")
}
