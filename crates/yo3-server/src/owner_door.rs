//! Your own server's way into the dashboard (#139, #140): Desktop asks the local management API for a pass (`owner-pass`,
//! with the host token) and opens the browser with it; the dashboard gives it back once and is signed in as the owner,
//! with no password or authenticator. Only a server Desktop owns (`--owned`) has this door, and only its loopback
//! dashboard listener takes a pass: nginx's socket refuses it. The host token itself never reaches the staff listener.
//!
//! A pass is random, kept as a digest, good once and for [`GOOD_FOR`]: it travels in the address's fragment, which a
//! browser sends to nobody, but another program of this PC might read the browser's command line for a moment.
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::lock::Locked;

/// How long a pass waits for the browser.
pub const GOOD_FOR: Duration = Duration::from_secs(60);
/// Passes waiting at once; the oldest goes first.
const WAITING: usize = 8;
/// The dashboard's usual port on your own server, so the browser keeps its theme from one start to the next (it keeps
/// what a page saved by address and port). Any free port when it is taken.
pub const PORT: u16 = 7480;

/// The door of a running server Desktop owns.
pub struct Door {
    /// The dashboard's loopback port.
    pub port: u16,
    passes: Mutex<Vec<(String, Instant)>>,
}

impl Door {
    pub fn new(port: u16) -> Door { Door { port, passes: Mutex::default() } }

    /// A new pass.
    pub fn issue(&self) -> String { self.issue_at(Instant::now()) }
    fn issue_at(&self, now: Instant) -> String {
        let pass = crate::logins::new_token();
        let mut waiting = self.passes.locked();
        waiting.retain(|(_, until)| *until > now);
        if waiting.len() >= WAITING { waiting.remove(0); }
        waiting.push((crate::logins::digest(&pass), now + GOOD_FOR));
        pass
    }

    /// Whether `pass` opens the door: it never does again.
    pub fn redeem(&self, pass: &str) -> bool { self.redeem_at(pass, Instant::now()) }
    fn redeem_at(&self, pass: &str, now: Instant) -> bool {
        let key = crate::logins::digest(pass);
        let mut waiting = self.passes.locked();
        waiting.retain(|(_, until)| *until > now);
        let Some(at) = waiting.iter().position(|(k, _)| crate::admin::same(k, &key)) else { return false };
        waiting.remove(at);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_opens_the_door_once_and_only_for_a_minute() {
        let (door, now) = (Door::new(1), Instant::now());
        let pass = door.issue_at(now);
        assert!(!door.redeem_at("", now) && !door.redeem_at(&"0".repeat(64), now));
        assert!(door.redeem_at(&pass, now + GOOD_FOR - Duration::from_secs(1)));
        assert!(!door.redeem_at(&pass, now), "used up");
        let late = door.issue_at(now);
        assert!(!door.redeem_at(&late, now + GOOD_FOR), "too late");
        assert!(!door.redeem_at(&late, now), "and gone");
    }

    #[test]
    fn only_a_few_passes_wait_at_once() {
        let door = Door::new(1);
        let all: Vec<String> = (0..WAITING + 1).map(|_| door.issue()).collect();
        assert!(!door.redeem(&all[0]), "the oldest went");
        assert!(all[1..].iter().all(|p| door.redeem(p)));
    }
}
