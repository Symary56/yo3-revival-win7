//! The card switches (the four card groups and the anime effects), Destiny Draw (#71) and the house rules of Settings →
//! Singleplayer: your own server's live settings of those names. The value is always
//! the server's: read from the running server (its admin API), else from the saved settings in its data folder, and written
//! the same two ways, so there is no copy in the launcher that could drift. A running server applies it at the next duel and
//! its card profile then differs from the one an open game loaded, which is what makes Desktop offer RESTART THE GAME; a
//! stopped server applies it when it starts. Only your own server is touched: a joined server's settings are its host's.
use anyhow::Context;
use yo3_server::api::{self, Op};
use crate::{Backend, Settings};

/// The anime effects' setting: the game's cards as the anime played and drew them (#60).
pub const ANIME_EFFECTS: &str = "anime-effects";

/// The card switches' settings in Settings' order: the four groups (yo3_data::added::Group), then the anime effects.
pub const CARD_SWITCHES: [&str; 5] = ["legacy-boosters", "future-boosters", "legacy-episodes", "future-episodes", ANIME_EFFECTS];

/// The Destiny Draw switch's setting (#71), kept the same way.
pub const DESTINY_DRAW: &str = "destiny-draw";

/// The Revival rule choice's setting (docs/rules-privacy.md, "House rules"), kept the same way.
pub const REVIVAL_RULE: &str = "revival-rule";

/// The Face-up Defense summons switch's setting (docs/rules-privacy.md, "House rules"), kept the same way.
pub const DEFENSE_SUMMONS: &str = "face-up-defense-summons";

/// The Debug duels switch's setting (#104), on your own server (Settings → Singleplayer).
pub const DEBUG_DUELS: &str = "debug-duels";

/// The setting of your own server's banlist, kept the same way (Settings → Singleplayer, and the dashboard).
pub const LOGIN_BANLIST: &str = "login-regulation";

/// The setting of its name in friends' lists, kept the same way (Open to friends' Options, and the dashboard).
pub const SERVER_NAME: &str = "server-name";

impl Backend {
    /// Your own server's card switches (`CARD_SWITCHES`): asked of the running server, else read from its saved settings.
    pub fn card_switches(&self, settings: &Settings) -> anyhow::Result<yo3_data::added::Switches> {
        let mut out = yo3_data::added::Switches::NONE;
        for g in yo3_data::added::Group::ALL {
            out = out.with(g, self.flag(settings, g.name())?);
        }
        out.anime_effects = self.flag(settings, ANIME_EFFECTS)?;
        Ok(out)
    }

    /// Turns the card switch `name` (one of `CARD_SWITCHES`) on or off on your own server, and returns the value the server
    /// now has; the game sees it from the next PLAY.
    pub fn set_card_switch(&self, settings: &Settings, name: &str, on: bool) -> anyhow::Result<bool> {
        anyhow::ensure!(CARD_SWITCHES.contains(&name), "not a card switch: {name}");
        self.set_flag(settings, name, on)
    }

    /// Sets every card switch to `target` (a preset) on your own server, the ones that differ one by one, and returns the
    /// switches the server now has.
    pub fn set_card_switches(&self, settings: &Settings, target: yo3_data::added::Switches) -> anyhow::Result<yo3_data::added::Switches> {
        let now = self.card_switches(settings)?;
        for g in yo3_data::added::Group::ALL {
            if now.on(g) != target.on(g) { self.set_flag(settings, g.name(), target.on(g))?; }
        }
        if now.anime_effects != target.anime_effects { self.set_flag(settings, ANIME_EFFECTS, target.anime_effects)?; }
        self.card_switches(settings)
    }

    /// Whether your own server offers Destiny Draw (#71): read the same two ways.
    pub fn destiny_draw(&self, settings: &Settings) -> anyhow::Result<bool> { self.flag(settings, DESTINY_DRAW) }

    /// Turns Destiny Draw on or off (off is the default) on your own server; it applies at the next duel, no restart.
    pub fn set_destiny_draw(&self, settings: &Settings, on: bool) -> anyhow::Result<bool> { self.set_flag(settings, DESTINY_DRAW, on) }

    /// Whether your own server lets a Normal Summon be in face-up Defense Position (the anime's rule): read the same two ways.
    pub fn defense_summons(&self, settings: &Settings) -> anyhow::Result<bool> { self.flag(settings, DEFENSE_SUMMONS) }

    /// Turns the anime's face-up Defense summons on or off (off is the default) on your own server; it applies at the next
    /// duel, no restart.
    pub fn set_defense_summons(&self, settings: &Settings, on: bool) -> anyhow::Result<bool> { self.set_flag(settings, DEFENSE_SUMMONS, on) }

    /// Your own server's revival rule (`official`, `ignoring-means-all` or `graveyard-is-graveyard`): read the same two ways.
    pub fn revival_rule(&self, settings: &Settings) -> anyhow::Result<String> { self.value(settings, REVIVAL_RULE) }

    /// Sets your own server's revival rule (the default, `graveyard-is-graveyard`, resets it); it applies at the next duel,
    /// no restart.
    pub fn set_revival_rule(&self, settings: &Settings, rule: &str) -> anyhow::Result<String> {
        self.set_value(settings, REVIVAL_RULE, (rule != yo3_server::engine::Revival::default().name()).then_some(rule))?;
        self.revival_rule(settings)
    }

    /// The names of the banlists your own server has: the game's, then its own (Revival Season and the host's files).
    pub fn server_banlists(&self, settings: &Settings) -> Vec<(u32, String)> {
        let mut lists = crate::banlists(std::path::Path::new(&settings.game_dir));
        // Without the game's lists a number is taken as it is, which a partial list would refuse.
        if lists.is_empty() { return lists }
        for (id, name) in yo3_server::banlists::names(&self.data_dir(settings)) {
            if !lists.iter().any(|(known, _)| *known == id) { lists.push((id, name)) }
        }
        lists
    }

    /// Your own server's banlist: "" for its default (Revival Season), else the list's id as a text (what it has saved, when
    /// no list is called that). Read the same two ways.
    pub fn banlist(&self, settings: &Settings) -> anyhow::Result<String> {
        let saved = self.value(settings, LOGIN_BANLIST)?;
        let saved = saved.trim();
        let lists = self.server_banlists(settings);
        Ok(match lists.iter().find(|(id, name)| id.to_string() == saved || name.eq_ignore_ascii_case(saved)) {
            Some((_, name)) if name == crate::DEFAULT_BANLIST => String::new(),
            Some((id, _)) => id.to_string(),
            None if saved.eq_ignore_ascii_case(crate::DEFAULT_BANLIST) => String::new(),
            None => saved.to_owned(),
        })
    }

    /// Sets your own server's banlist (an id or a name; "" or Revival Season for the default) and returns what it now has;
    /// it applies at the next login.
    pub fn set_banlist(&self, settings: &Settings, choice: &str) -> anyhow::Result<String> {
        let choice = choice.trim();
        let default = choice.is_empty() || choice.eq_ignore_ascii_case(crate::DEFAULT_BANLIST);
        self.set_value(settings, LOGIN_BANLIST, (!default).then_some(choice))?;
        self.banlist(settings)
    }

    /// Your own server's name in friends' lists, or `hosting::DEFAULT_NAME` while nobody named it.
    pub fn server_name(&self, settings: &Settings) -> anyhow::Result<String> {
        let name = self.value(settings, SERVER_NAME)?;
        let unnamed = name.trim().is_empty() || yo3_server::settings::find(SERVER_NAME).is_some_and(|s| (s.default)() == name.as_str());
        Ok(if unnamed { crate::hosting::DEFAULT_NAME.to_owned() } else { name })
    }

    /// Names your own server, and returns the name it now has.
    pub fn set_server_name(&self, settings: &Settings, name: &str) -> anyhow::Result<String> {
        let name = name.trim();
        anyhow::ensure!((1..=60).contains(&name.chars().count()) && !name.chars().any(char::is_control), "A server name has 1 to 60 characters.");
        self.set_value(settings, SERVER_NAME, Some(name))?;
        self.server_name(settings)
    }

    /// Until v0.1.79 the launcher kept the banlist and the server's name itself and wrote them over the server's at each
    /// start. The server owns them now: a choice still in the launcher's settings goes to the server once, and is then
    /// forgotten here. Returns whether `settings` changed (to save it), and what couldn't be handed over.
    pub fn hand_over(&self, settings: &mut Settings) -> (bool, Vec<String>) {
        let (banlist, name) = (std::mem::take(&mut settings.banlist), std::mem::take(&mut settings.host_name));
        let mut failed = Vec::new();
        if !banlist.trim().is_empty() && let Err(e) = self.set_banlist(settings, &banlist) { failed.push(format!("the banlist {banlist:?}: {e:#}")) }
        if !name.trim().is_empty() && let Err(e) = self.set_server_name(settings, &name) { failed.push(format!("the server's name {name:?}: {e:#}")) }
        (!banlist.is_empty() || !name.is_empty(), failed)
    }

    /// Sets a setting of your own server to `value`, or back to its default (`None`): asked of the running server, else
    /// written to its saved settings.
    fn set_value(&self, settings: &Settings, name: &str, value: Option<&str>) -> anyhow::Result<()> {
        if let Some(live) = self.live(settings) {
            let op = match value { None => Op::Reset { name: name.into() }, Some(value) => Op::Set { name: name.into(), value: value.into() } };
            api::call(&live, &op).map_err(anyhow::Error::msg)?;
        } else {
            let saved = self.saved_settings(settings)?;
            match value { None => saved.reset(name), Some(value) => saved.set(name, value) }.map_err(anyhow::Error::msg)?;
        }
        Ok(())
    }

    /// A setting's text value on your own server: asked of the running server, else read from its saved settings.
    fn value(&self, settings: &Settings, name: &str) -> anyhow::Result<String> {
        if let Some(live) = self.live(settings) {
            let answer = api::call(&live, &Op::Settings).map_err(anyhow::Error::msg)?;
            let row = answer["settings"].as_array().and_then(|rows| rows.iter().find(|r| r["name"] == name)).context("The server doesn't know this setting.")?;
            return Ok(row["value"].as_str().unwrap_or_default().to_string());
        }
        Ok(self.saved_settings(settings)?.now().value(name).as_str().unwrap_or_default().to_string())
    }

    /// Whether debug duels (#104) are on, on your own server.
    pub fn debug_duels(&self, settings: &Settings) -> anyhow::Result<bool> { self.flag(settings, DEBUG_DUELS) }

    /// Turns debug duels on or off (off is the default) there; it applies at the next duel, no restart.
    pub fn set_debug_duels(&self, settings: &Settings, on: bool) -> anyhow::Result<bool> { self.set_flag(settings, DEBUG_DUELS, on) }

    /// An on/off setting of your own server: asked of the running server, else read from its saved settings.
    fn flag(&self, settings: &Settings, name: &str) -> anyhow::Result<bool> {
        self.flag_at(self.live(settings), &self.data_dir(settings), settings, name)
    }

    fn flag_at(&self, live: Option<yo3_server::admin::Live>, data: &std::path::Path, settings: &Settings, name: &str) -> anyhow::Result<bool> {
        if let Some(live) = live {
            let answer = api::call(&live, &Op::Settings).map_err(anyhow::Error::msg)?;
            let row = answer["settings"].as_array().and_then(|rows| rows.iter().find(|r| r["name"] == name)).context("The server doesn't know this setting.")?;
            return Ok(row["value"] == "on");
        }
        Ok(*self.saved_at(data, settings)?.now().value(name) == "on")
    }

    fn set_flag(&self, settings: &Settings, name: &str, on: bool) -> anyhow::Result<bool> {
        self.set_flag_at(self.live(settings), &self.data_dir(settings), settings, name, on)
    }

    fn set_flag_at(&self, live: Option<yo3_server::admin::Live>, data: &std::path::Path, settings: &Settings, name: &str, on: bool) -> anyhow::Result<bool> {
        if let Some(live) = live.clone() {
            // The default resets (so a later default applies), the other value is set.
            let op = if is_default(name, on) { Op::Reset { name: name.into() } } else { Op::Set { name: name.into(), value: if on { "on" } else { "off" }.into() } };
            api::call(&live, &op).map_err(anyhow::Error::msg)?;
        } else {
            let saved = self.saved_at(data, settings)?;
            let done = if is_default(name, on) { saved.reset(name) } else { saved.set(name, if on { "on" } else { "off" }) };
            done.map_err(anyhow::Error::msg)?;
        }
        self.flag_at(live, data, settings, name)
    }

    fn saved_settings(&self, settings: &Settings) -> anyhow::Result<yo3_server::settings::Live> {
        self.saved_at(&self.data_dir(settings), settings)
    }

    fn saved_at(&self, data: &std::path::Path, settings: &Settings) -> anyhow::Result<yo3_server::settings::Live> {
        let data = data.to_path_buf();
        // The server keeps its settings in server.db and ignores a settings.json file, so the database has to exist
        // before the first write: a switch set before the server's first start would otherwise be lost.
        yo3_server::store::initialize(&data)?;
        Ok(yo3_server::settings::Live::open(Some(&data.join("settings.json")), self.server_banlists(settings))?)
    }
}

/// Whether `on` is the on/off setting `name`'s default.
fn is_default(name: &str, on: bool) -> bool {
    yo3_server::settings::find(name).is_some_and(|s| (s.default)() == if on { "on" } else { "off" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};
    use yo3_server::admin;

    /// A server that answers `settings`, `set` and `reset` for `anime-effects`, keeping its value; the requests it got.
    fn mock(listener: std::net::TcpListener, value: Arc<Mutex<String>>, seen: Arc<Mutex<Vec<String>>>) {
        std::thread::spawn(move || for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
            let (mut header, mut byte) = (Vec::new(), [0]);
            while !header.ends_with(b"\r\n\r\n") { if stream.read_exact(&mut byte).is_err() { break } header.push(byte[0]) }
            let header = String::from_utf8_lossy(&header).into_owned();
            let Some(length) = header.lines().find_map(|l| l.strip_prefix("Content-Length: ")).and_then(|n| n.parse::<usize>().ok()) else { continue };
            let mut body = vec![0; length];
            if stream.read_exact(&mut body).is_err() { continue }
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            seen.lock().unwrap().push(body.to_string());
            let result = match body["op"].as_str().unwrap() {
                "settings" => serde_json::json!({ "settings": [{ "name": ANIME_EFFECTS, "value": *value.lock().unwrap() }] }),
                "set" => { *value.lock().unwrap() = body["value"].as_str().unwrap().to_string(); serde_json::json!({ "message": "ok" }) }
                _ => { *value.lock().unwrap() = "off".into(); serde_json::json!({ "message": "ok" }) }
            };
            let reply = serde_json::json!({ "ok": true, "result": result }).to_string();
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", reply.len(), reply);
        });
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("yo3-anime-switch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn a_stopped_server_keeps_the_switch_in_its_data_and_off_is_the_default() {
        let root = scratch("stopped");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        assert!(!backend.flag(&settings, ANIME_EFFECTS).unwrap(), "off until a player turns it on");
        assert!(backend.set_card_switch(&settings, ANIME_EFFECTS, true).unwrap());
        // A fresh read, as the server's start would do, sees what was saved: the server keeps its settings in server.db
        // and ignores a settings.json file (live on Windows 11: the switch set before the first start was lost).
        let data = backend.data_dir(&settings);
        let file = data.join("settings.json");
        assert!(!file.exists(), "a plain settings.json is a file the server doesn't read");
        yo3_server::store::initialize(&data).unwrap();
        let as_the_server_reads_it = yo3_server::settings::Live::open(Some(&file), Vec::new()).unwrap();
        assert!(as_the_server_reads_it.now().cards.anime_effects, "the server's start finds the switch on");
        assert!(Backend::new(root.clone()).unwrap().flag(&settings, ANIME_EFFECTS).unwrap());
        assert!(!backend.set_card_switch(&settings, ANIME_EFFECTS, false).unwrap());
        assert!(!yo3_server::settings::Live::open(Some(&file), Vec::new()).unwrap().now().cards.anime_effects, "off is the default again");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_new_server_is_the_2011_game_and_the_switches_read_together() {
        let root = scratch("groups");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        assert_eq!(backend.card_switches(&settings).unwrap(), yo3_data::added::Switches::NONE, "a new server: the 2011 game");
        assert!(backend.set_card_switch(&settings, "legacy-boosters", true).unwrap());
        assert!(backend.set_card_switch(&settings, "legacy-episodes", true).unwrap());
        assert!(!backend.set_card_switch(&settings, "legacy-episodes", false).unwrap(), "back to off: the default");
        let now = backend.card_switches(&settings).unwrap();
        assert!(now.legacy_boosters && !now.future_boosters && !now.legacy_episodes && !now.future_episodes && !now.anime_effects, "{now:?}");
        assert!(backend.set_card_switch(&settings, "anime-cards", true).is_err(), "only the card switches");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn debug_duels_are_your_own_servers_switch() {
        let root = scratch("debug");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        assert!(!backend.debug_duels(&settings).unwrap(), "off until turned on");
        assert!(backend.set_debug_duels(&settings, true).unwrap());
        assert!(backend.debug_duels(&settings).unwrap());
        assert!(!backend.set_debug_duels(&settings, false).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn destiny_draw_is_kept_the_same_way_beside_anime_cards() {
        let root = scratch("destiny");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        assert!(!backend.destiny_draw(&settings).unwrap(), "off until a player turns it on");
        assert!(backend.set_destiny_draw(&settings, true).unwrap());
        assert!(!backend.flag(&settings, ANIME_EFFECTS).unwrap(), "the other switch is untouched");
        let data = backend.data_dir(&settings);
        assert!(yo3_server::settings::Live::open(Some(&data.join("settings.json")), Vec::new()).unwrap().now().destiny_draw, "the server's start finds it on");
        assert!(!backend.set_destiny_draw(&settings, false).unwrap());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_revival_rule_is_kept_the_same_way_and_the_default_resets_it() {
        let root = scratch("revival");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        assert_eq!(backend.revival_rule(&settings).unwrap(), "graveyard-is-graveyard", "any revival from the Graveyard until a player picks another");
        assert_eq!(backend.set_revival_rule(&settings, "official").unwrap(), "official");
        let data = backend.data_dir(&settings);
        let saved = || yo3_server::settings::Live::open(Some(&data.join("settings.json")), Vec::new()).unwrap().now().revival_rule;
        assert_eq!(saved(), yo3_server::engine::Revival::Official, "the server's start finds it");
        assert!(backend.set_revival_rule(&settings, "sometimes").is_err(), "the server refuses a level it doesn't have");
        assert_eq!(backend.set_revival_rule(&settings, "graveyard-is-graveyard").unwrap(), "graveyard-is-graveyard");
        assert_eq!(saved(), yo3_server::engine::Revival::GraveyardIsGraveyard);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_running_server_is_asked_and_told_and_the_saved_file_is_not_the_answer() {
        let root = scratch("running");
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings::default();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        admin::write_live(&backend.data_dir(&settings), listener.local_addr().unwrap().port()).unwrap();
        let (value, seen) = (Arc::new(Mutex::new("off".to_string())), Arc::new(Mutex::new(Vec::new())));
        mock(listener, value.clone(), seen.clone());
        // The server says on while the saved file says nothing: the server's value is the one shown.
        *value.lock().unwrap() = "on".into();
        assert!(backend.flag(&settings, ANIME_EFFECTS).unwrap());
        assert!(!backend.set_card_switch(&settings, ANIME_EFFECTS, false).unwrap());
        assert_eq!(*value.lock().unwrap(), "off");
        assert!(backend.set_card_switch(&settings, ANIME_EFFECTS, true).unwrap());
        assert_eq!(*value.lock().unwrap(), "on");
        let ops: Vec<String> = seen.lock().unwrap().iter().map(|b| serde_json::from_str::<serde_json::Value>(b).unwrap()["op"].as_str().unwrap().to_string()).collect();
        assert_eq!(ops, ["settings", "reset", "settings", "set", "settings"]);
        assert!(!backend.data_dir(&settings).join("settings.json").exists(), "a running server's setting isn't written behind its back");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The server owns its banlist and its name: a choice the launcher kept until v0.1.79 goes over once, and what the
    /// dashboard sets after that stays.
    #[test]
    fn the_banlist_and_the_name_are_the_servers_and_an_older_launchers_choice_goes_over_once() {
        let root = std::env::temp_dir().join(format!("yo3-desktop-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let backend = Backend::new(root.clone()).unwrap();
        let data = root.join("singleplayer");
        let mut settings = Settings { game_dir: root.join("no game").to_string_lossy().into(), banlist: "4".into(), host_name: "Friday duels".into(), ..Settings::default() };
        assert_eq!(backend.hand_over(&mut settings), (true, vec![]));
        assert_eq!((settings.banlist.as_str(), settings.host_name.as_str()), ("", ""), "forgotten here");
        assert_eq!((backend.banlist(&settings).unwrap(), backend.server_name(&settings).unwrap()), ("4".into(), "Friday duels".into()));

        // Changed in the dashboard: the launcher's next start leaves both alone.
        let dashboard = || yo3_server::settings::Live::open(Some(&data.join("settings.json")), Vec::new()).unwrap();
        dashboard().set(LOGIN_BANLIST, "7").unwrap();
        dashboard().set(SERVER_NAME, "Named there").unwrap();
        assert_eq!(backend.hand_over(&mut settings), (false, vec![]));
        assert_eq!((backend.banlist(&settings).unwrap(), backend.server_name(&settings).unwrap()), ("7".into(), "Named there".into()));

        assert_eq!(backend.set_banlist(&settings, "").unwrap(), "", "the default");
        assert_eq!(backend.set_banlist(&settings, "revival season").unwrap(), "");
        dashboard().reset(SERVER_NAME).unwrap();
        assert_eq!(backend.server_name(&settings).unwrap(), crate::hosting::DEFAULT_NAME, "a server nobody named");
        for bad in ["", "two\nlines", &"x".repeat(61)] { assert!(backend.set_server_name(&settings, bad).is_err(), "{bad:?}") }
        // One that can't be handed over (a name needs the game's lists) is said, not kept to overwrite a later choice.
        settings.banlist = "Season 14".into();
        let (changed, failed) = backend.hand_over(&mut settings);
        assert!(changed && failed.len() == 1 && settings.banlist.is_empty(), "{failed:?}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// With the game's lists: Revival Season by its number is the default, and a list the host added is one to choose,
    /// kept when another setting changes while the server is stopped.
    #[test]
    fn a_stopped_servers_own_banlists_are_known_by_name() {
        let game = yo3_data::default_game_dir();
        if crate::banlists(&game).is_empty() { return }
        let root = std::env::temp_dir().join(format!("yo3-desktop-own-lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let backend = Backend::new(root.clone()).unwrap();
        let settings = Settings { game_dir: game.to_string_lossy().into(), ..Settings::default() };
        let folder = backend.data_dir(&settings).join("banlists");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("goat.conf"), "!Goat\n5560911 0\n").unwrap();
        std::fs::write(folder.join("ids.json"), r#"{ "Revival Season": 21, "Goat": 22, "Deleted": 23 }"#).unwrap();
        let lists = backend.server_banlists(&settings);
        assert_eq!(lists.iter().filter(|(id, _)| *id > 20).cloned().collect::<Vec<_>>(), [(21, "Revival Season".to_owned()), (22, "Goat".into())]);
        assert_eq!(backend.set_banlist(&settings, "21").unwrap(), "", "Revival Season by its number is the default");
        assert_eq!(backend.set_banlist(&settings, "goat").unwrap(), "22");
        backend.set_destiny_draw(&settings, true).unwrap();
        assert_eq!(backend.banlist(&settings).unwrap(), "22", "another setting changed: still the host's list");
        assert!(backend.set_banlist(&settings, "Deleted").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
