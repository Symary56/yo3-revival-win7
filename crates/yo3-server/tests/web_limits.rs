//! The answers a game reads through the launcher's relay fit where they are read: the relay's own limit
//! (`yo3-launcher`, `WEB_PAGE_MAX`) and the connection DLL's buffers. Anything past one of them was cut without a word,
//! and these answers grow with every card and banlist added. Skipped without the game and `engine/fetch.sh`.
use std::collections::BTreeMap;
use std::path::Path;

use yo3_data::Regulation;
use yo3_server::front::World;

/// The relay's limit on a page (`WEB_PAGE_MAX`).
const PAGE: usize = 1 << 20;
/// What the DLL reads an answer into, its headers included (`tag_hall_get` in tag-hall.h, `card_tags_get` in
/// card-tags.h: 65536 with the closing NUL). The headers are under 200 bytes.
const DLL: usize = 65535 - 200;

#[test]
fn what_the_game_reads_over_the_relay_fits_its_buffers() {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine");
    if !engine.join("vendor/cardinfo.json").is_file() { return }
    // SAFETY: nextest runs each test in its own process; nothing else reads the environment here.
    unsafe { std::env::set_var("YO3_ENGINE_DIR", &engine) };
    let Ok((data, added)) = yo3_server::game_data(&yo3_data::default_game_dir()) else { return };
    let passcodes = yo3_server::ydk::Passcodes::load(&engine).unwrap();
    let mut world = World::new(vec![]);
    for c in data.cards.iter() { world.cards.insert(c.row, yo3_server::translate::CardStats { cid: c.cid, atk: 0, def: 0, level: 0, attribute: 0, race: 0 }); }
    let mut sizes: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (i, list) in yo3_server::banlists::parse(yo3_server::banlists::BUILT_IN).iter().enumerate() {
        let (lists, default_limit, _) = yo3_server::banlists::to_lists(list, |code| passcodes.cid(code));
        let id = 9000 + i as u32;
        world.regulations.insert(id, Regulation { id, kind: 0, status: 0, name_id: 0, lists, default_limit, record: Default::default() });
        sizes.insert(format!("tag/banlist {i}"), (yo3_server::tag::banlist(&world, &format!("b={id}")).expect("the list").len(), DLL));
    }
    let every_row: BTreeMap<u16, u8> = data.cards.iter().map(|c| (c.row, 1)).collect();
    sizes.insert("card-tags, every card tagged".into(), (yo3_server::card_tags::listing(&every_row).len(), DLL));
    sizes.insert("card-tags/more".into(), (yo3_server::card_tags::more_listing(added.cards.iter().filter(|c| c.more()).map(|c| c.row)).len(), DLL));
    if yo3_server::engine::anime_problem(&engine).is_none() {
        let profile = yo3_server::profile::Profile::load("anime", data.cards.iter(), &engine).expect("the anime profile");
        sizes.insert("card-profile".into(), (profile.render().len(), PAGE));
    }
    for (what, (size, room)) in &sizes { println!("{what}: {size} of {room}"); }
    let over: Vec<_> = sizes.iter().filter(|(_, (size, room))| size > room).collect();
    assert!(over.is_empty(), "cut short on the way: {over:?}");
}
