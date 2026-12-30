//! Keeps a command that was asked for twice from being done twice, as by a burst of clicks.
//!
//! Each runs in a process of its own, so what was asked for is kept in a file. The same again is
//! ignored while it is under way or just done. Of the commands that start music only the last
//! counts: they run one at a time, and one that another has replaced does nothing.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    background::HERE,
    store::{self, now_ms, Lock},
};
use serde::{Deserialize, Serialize};
use std::{fs, time::Duration};

/// After this long, a command that never said it was done is taken to be lost.
const LOST_MS: u64 = 30_000;
/// For this long after it was done, the same is still taken for the same press.
const JUST_MS: u64 = 2000;

#[derive(Debug, Serialize, Deserialize)]
struct Asked {
    /// Commands that replace one another share this.
    slot: String,
    /// What makes two of them the same, such as the song.
    key: String,
    words: Vec<String>,
    at_ms: u64,
    done_ms: Option<u64>,
}

impl Asked {
    fn holds(&self, now: u64) -> bool {
        self.done_ms.map_or_else(
            || now < self.at_ms.saturating_add(LOST_MS),
            |done| now < done.saturating_add(JUST_MS),
        )
    }
}

/// The slot and key of a command that must not repeat.
fn what(words: &[&str]) -> Option<(String, String)> {
    let here = words.first() == Some(&HERE);
    let (slot, key) = match *words.get(usize::from(here)..)? {
        ["start", uri, ..] => ("play".to_owned(), uri),
        // Not the same as playing it in its order.
        ["shuffled", uri] => return Some(("play".to_owned(), format!("shuffled {uri}"))),
        ["songs" | "liked" | "jump", uris, ..] => {
            ("play".to_owned(), uris.split(',').next().unwrap_or(uris))
        }
        // Soloist may have to be started for it.
        ["play"] if here => ("play".to_owned(), ""),
        ["transfer", device] => ("transfer".to_owned(), device),
        ["save", uri] => (format!("save {uri}"), ""),
        ["queue", uri] => (format!("queue {uri}"), ""),
        // So that opening a page again doesn't ask beside the first.
        ["info", uri] => (format!("info {uri}"), ""),
        ["more", context, from] => (format!("more {context} {from}"), ""),
        _ => return None,
    };
    Some((slot, key.to_owned()))
}

fn update<T>(change: impl FnOnce(&mut Vec<Asked>) -> T) -> T {
    let _lock = Lock::brief("asked.lock");
    let file = store::path("asked.json");
    let mut all: Vec<Asked> = store::read(&file).unwrap_or_default();
    let result = change(&mut all);
    let _ = store::write(&file, &all);
    result
}

/// Notes that `words` are asked for. `false` if they already were, and are to be ignored.
pub(crate) fn claim(words: &[&str]) -> bool {
    // After a pause, going on is wanted again.
    if words == ["pause"] {
        update(|all| all.retain(|one| one.slot != "play" || !one.key.is_empty()));
    }
    let Some((slot, key)) = what(words) else {
        return true;
    };
    let now = now_ms();
    update(|all| {
        all.retain(|one| one.holds(now));
        if all.iter().any(|one| one.slot == slot && one.key == key) {
            return false;
        }
        all.retain(|one| one.slot != slot);
        all.push(Asked {
            slot,
            key,
            words: words.iter().map(ToString::to_string).collect(),
            at_ms: now,
            done_ms: None,
        });
        true
    })
}

/// Forgets all, as when a process that was to do one did not start.
pub(crate) fn forget() {
    let _ = fs::remove_file(store::path("asked.json"));
}

/// The right to do a command. Dropped once it is done.
pub(crate) struct Turn {
    done: Option<(String, Vec<String>)>,
    _lock: Option<Lock>,
}

impl Turn {
    /// Whether another has been asked for since.
    pub(crate) fn replaced(&self) -> bool {
        let Some((slot, words)) = &self.done else {
            return false;
        };
        update(|all| {
            all.iter()
                .any(|one| one.slot == *slot && one.words != *words)
        })
    }
}

/// Waits for the turn of `words`. `None` if they are not to be done any more.
pub(crate) fn turn(words: &[&str]) -> Option<Turn> {
    let Some((slot, _)) = what(words) else {
        return Some(Turn {
            done: None,
            _lock: None,
        });
    };
    let music = slot == "play" || slot == "transfer";
    let wait = Duration::from_millis(100);
    let lock = music
        .then(|| Lock::take("turn.lock", Duration::from_millis(LOST_MS), 400, wait))
        .flatten();
    let replaced = update(|all| {
        let asked = all.iter().find(|one| one.slot == slot);
        asked.is_some_and(|one| one.words != words || one.done_ms.is_some())
    });
    (!replaced).then(|| Turn {
        done: Some((slot, words.iter().map(ToString::to_string).collect())),
        _lock: lock,
    })
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some((slot, words)) = self.done.take() {
            let now = now_ms();
            update(|all| {
                for one in all.iter_mut() {
                    if one.slot == slot && one.words == words {
                        one.done_ms = Some(now);
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{background, testing};

    fn age(by_ms: u64) {
        update(|all| {
            for one in all {
                one.at_ms = one.at_ms.saturating_sub(by_ms);
                one.done_ms = one.done_ms.map(|at| at.saturating_sub(by_ms));
            }
        });
    }

    #[test]
    fn the_same_is_ignored_while_under_way_and_just_after() {
        let song = ["start", "spotify:track:a", "", "0"];
        assert!(claim(&song));
        assert!(!claim(&song));
        // Also from another list, or for Soloist.
        assert!(!claim(&[HERE, "songs", "spotify:track:a,spotify:track:b"]));
        drop(turn(&song));
        assert!(!claim(&song));
        // Once it has started, it may be played anew.
        age(JUST_MS);
        assert!(claim(&song));
        // One that was lost is not waited for.
        age(LOST_MS);
        assert!(claim(&song));
        forget();
        assert!(claim(&song));
        // Nor is a page asked for twice at once.
        let page = ["info", "spotify:artist:a"];
        assert!(claim(&page) && !claim(&page));
    }

    #[test]
    fn a_later_song_wins_and_the_one_before_does_nothing() {
        testing::login();
        let first = ["songs", "spotify:track:a"];
        let second = ["songs", "spotify:track:b"];
        assert!(claim(&first) && claim(&second));
        assert!(background::run(&first));
        assert!(testing::requests().is_empty());
        testing::reply(204, "");
        assert!(background::run(&second));
        assert_eq!(testing::requests()[0].method, "PUT");
        // Done once, even if started twice.
        let sent = testing::requests().len();
        assert!(background::run(&second));
        assert_eq!(testing::requests().len(), sent);
    }

    #[test]
    fn saves_and_queues_of_other_songs_all_count() {
        for words in [["save", "a"], ["queue", "a"], ["save", "b"], ["queue", "b"]] {
            assert!(claim(&words), "{words:?}");
            assert!(!claim(&words), "{words:?}");
        }
        assert!(turn(&["save", "a"]).is_some());
        assert!(claim(&["transfer", "x"]) && claim(&["transfer", "y"]));
        assert!(!claim(&["transfer", "y"]));
        assert!(claim(&[HERE, "play"]) && !claim(&[HERE, "play"]));
        assert!(claim(&["pause"]));
        assert!(claim(&[HERE, "play"]));
        assert!(claim(&["next"]) && claim(&["next"]));
    }
}
