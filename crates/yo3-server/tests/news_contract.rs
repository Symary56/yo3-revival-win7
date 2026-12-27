//! The dashboard's news: what players would see of a draft, and what was posted before, read from the audit log.
use std::{path::PathBuf, sync::{Arc, Mutex}};
use yo3_server::{accounts::Directory, api::{Actor, Api, MutationErrorCode, news::{NewsChange, NewsEntry, NewsHistoryQuery, NewsMark, NewsPiece, NewsPreviewRequest}, settings::SettingsRequest}, settings, store};

const HOST: Actor<'static> = Actor::Host { by: "Kaiba" };
struct Fixture { dir: PathBuf, api: Api }
impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("yo3-news-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        store::initialize(&dir).unwrap();
        let api = Api::new(Arc::new(Mutex::new(Directory::open(vec![], &dir.join("accounts.json")).unwrap())),
            Arc::new(settings::Live::open(None, vec![]).unwrap()), Some(dir.clone()), Default::default(), "server");
        Self { dir, api }
    }
    fn change(&self, n: u32, request: SettingsRequest) { self.api.change_settings(&request, &format!("news-contract-{n:04}"), HOST, "test").unwrap(); }
    fn history(&self, limit: u32, before: Option<String>) -> yo3_server::api::news::NewsHistory {
        self.api.news_history(&NewsHistoryQuery { limit, before }, HOST).unwrap()
    }
}
impl Drop for Fixture { fn drop(&mut self) { store::close(&self.dir); let _ = std::fs::remove_dir_all(&self.dir); } }
fn set(name: &str, value: &str) -> SettingsRequest { SettingsRequest::Set { name: name.into(), value: value.into() } }
fn entry(title: &str, body: &str) -> NewsEntry { NewsEntry { title: title.into(), body: body.into() } }

#[test]
fn the_history_tells_each_post_and_maintenance_and_nothing_else() {
    let f = Fixture::new("history");
    f.change(1, set("news", "First | Hello"));
    f.change(2, set("start-lp", "4000"));
    f.change(3, SettingsRequest::ScheduleMaintenance { minutes: 30, message: Some("Back at 10:00".into()) });
    f.change(4, SettingsRequest::CancelMaintenance);
    f.change(5, SettingsRequest::Reset { name: "news".into() });
    let all = f.history(20, None);
    let [reset, off, planned, first] = &all.entries[..] else { panic!("{all:?}") };
    assert!(all.next_before.is_none());
    assert_eq!(first.change, NewsChange::News { entries: vec![entry("First", "Hello")] });
    assert_eq!(first.actor, "Kaiba");
    assert!(matches!(&planned.change, NewsChange::MaintenancePlanned { message: Some(m), .. } if m == "Back at 10:00"));
    assert_eq!(off.change, NewsChange::MaintenanceOff);
    assert!(matches!(&reset.change, NewsChange::News { entries } if !entries.is_empty()), "the default news, as players got it");
}

#[test]
fn the_history_pages_by_its_cursor() {
    let f = Fixture::new("pages");
    for n in 1..=5 { f.change(n, set("news", &format!("Post {n} | x"))) }
    let (mut seen, mut before) = (vec![], None);
    loop {
        let page = f.history(2, before);
        seen.extend(page.entries.into_iter().map(|e| match e.change { NewsChange::News { entries } => entries[0].title.clone(), other => panic!("{other:?}") }));
        before = page.next_before;
        if before.is_none() { break }
    }
    assert_eq!(seen, ["Post 5", "Post 4", "Post 3", "Post 2", "Post 1"]);
    for bad in ["", "0", "01", "-1", "x", "99999999999999999999"] {
        assert_eq!(f.api.news_history(&NewsHistoryQuery { limit: 2, before: Some(bad.into()) }, HOST).unwrap_err().code, MutationErrorCode::InvalidRequest, "{bad}");
    }
    assert!(f.api.news_history(&NewsHistoryQuery { limit: 0, before: None }, HOST).is_err());
}

#[test]
fn the_preview_is_what_the_game_and_the_launcher_show_and_keeps_nothing() {
    let f = Fixture::new("preview");
    let preview = f.api.preview_news(&NewsPreviewRequest { entries: vec![entry("Season **16**", "- [Guide](https://example.org)\n\n```progress\nlabel: Costs\nraised: 9\ngoal: 15\nunit: $\n```"), entry("", "")] }, HOST).unwrap();
    let first = &preview.entries[0];
    assert_eq!((first.title.as_str(), first.game_title.as_str()), ("Season **16**", "Season 16"), "the launcher writes a title as it is");
    assert_eq!(first.game_body, "• Guide (https://example.org)\n\nCosts: $9 of $15");
    assert!(first.body.contains(&NewsPiece::Open { mark: NewsMark::Item }));
    assert!(first.body.iter().any(|p| matches!(p, NewsPiece::Progress { percent, amounts, .. } if (*percent - 60.0).abs() < 0.01 && amounts == "$9 of $15")));
    assert!(f.history(20, None).entries.is_empty());
    let long = NewsPreviewRequest { entries: vec![entry("x", &"y".repeat(2049))] };
    assert_eq!(f.api.preview_news(&long, HOST).unwrap_err().code, MutationErrorCode::InvalidRequest);
}
