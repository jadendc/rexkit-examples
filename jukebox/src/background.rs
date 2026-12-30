//! The slow work, done in a process of its own.

// Clippy wants `pub`, which `unreachable_pub` rejects.
#![allow(clippy::redundant_pub_crate)]

use crate::{
    api::{self, Error, Found, Playback, Source, Window},
    cover, desktop, explicit, info, live, lyrics, once, sleep, soloist,
    state::{setting, Listing, Queue, Report, UpNext, ALL},
    store::{now_ms, Lock},
    sys, thumbs,
};
use std::time::Duration;

/// Spotify takes a moment to do what it was told.
const SETTLE: Duration = Duration::from_millis(500);
/// Times to ask a Soloist that just started to go on, and the time between.
const RESUMES: u32 = 3;
const RESUME_WAIT: Duration = Duration::from_secs(1);
/// Times to ask where a new song is, while Spotify may still tell of the one before.
const LOOKS: u32 = 3;

/// The most songs kept of what plays next.
pub(crate) const UP_NEXT: usize = 20;
/// The most rows that scrolling on brings of a playlist after what plays.
pub(crate) const MOST: usize = 500;

/// Put before a command that plays music, to play it with Soloist. It goes first, where no text of
/// the user's can be, such as a playlist's name.
pub(crate) const HERE: &str = "--soloist";

/// Does the work that `words` names. `false` if they name none.
pub(crate) fn run(words: &[&str]) -> bool {
    let Some(turn) = once::turn(words) else {
        return true;
    };
    // Soloist takes orders itself, and its events then say what changed.
    let asked = words.strip_prefix(&[HERE]).unwrap_or(words);
    if let Some(command) = asked.first() {
        explicit::heading(command);
    }
    if live::active() && soloist::ctl(asked) {
        requeued(asked);
        return true;
    }
    match *words {
        ["list", source, offset, generation] => {
            if let (Ok(source), Ok(offset), Ok(generation)) = (
                serde_json::from_str(source),
                offset.parse(),
                generation.parse(),
            ) {
                list(&source, offset, generation);
            }
        }
        ["lyrics-fetch"] => {
            if let Some(song) = Report::load().playback {
                lyrics::fetch(&song);
            }
        }
        ["poll"] => refresh(None),
        ["jump", uris] => {
            let done = jump(&uris.split(',').collect::<Vec<_>>(), &turn);
            // The next one picked must not wait for what follows.
            drop(turn);
            UpNext::stale();
            settle(done.err());
        }
        ["up-next", after] => up_next(after),
        ["more", context, ..] => more(context),
        ["info", uri] => info::fetch(uri),
        ["thumbs", ref urls @ ..] => thumbs::fetch(urls),
        ["queued"] => drain(),
        [HERE, ref command @ ..] => return play_here(command, turn),
        ["sleep"] => sleep::run(),
        ["detect-app"] => desktop::detect(),
        ["copy", url] => desktop::copy(url),
        ["open-url", url] => desktop::browse(url),
        ["copy-cover", url] => desktop::copy_image(url),
        ["details", playlist, details] => {
            if let Ok(details) = serde_json::from_str::<api::Details>(details) {
                edited(api::save_details(playlist, &details), "Saved.", true);
            }
        }
        ["save", uri] => save(uri),
        ["add", playlist, uri] => edited(api::add(playlist, uri), "Added.", false),
        ["remove", playlist, uri] => edited(api::remove(playlist, uri), "Removed.", true),
        ["create", name] => edited(api::create(name), "Playlist created.", true),
        ["rename", playlist, name] => edited(api::rename(playlist, name), "Renamed.", true),
        ["move", playlist, from, before] => {
            if let (Ok(from), Ok(before)) = (from.parse(), before.parse()) {
                let done = api::reorder(playlist, from, before);
                // The pane moved the row already, so only a failure needs a new look.
                let failed = done.is_err();
                if failed {
                    // The moves after this one count from where it should have gone.
                    Queue::clear();
                }
                edited(done, "Moved.", failed);
            }
        }
        _ => {
            let Some(done) = change(words, None) else {
                return false;
            };
            drop(turn);
            if done.is_ok() {
                if words.first() == Some(&"queue") {
                    let note = || Some("Added to the queue.".to_owned());
                    Report::update(|report| report.note = note());
                    Listing::update(|listing| listing.note = note());
                }
                requeued(words);
            } else if let Some(failed) = setting(words) {
                // It didn't happen, unless a later press has asked for something else.
                Report::update(|report| report.release(|what, value| (what, value) == failed));
            }
            // The last of several in a row looks for them all.
            if done.is_err() || Queue::is_empty() {
                settle(done.err());
            }
        }
    }
    true
}

/// Adding to the queue and shuffling change what plays next.
fn requeued(words: &[&str]) {
    if matches!(words.first(), Some(&("queue" | "shuffle" | "shuffled"))) {
        // Asked for too soon, Spotify would answer as before.
        sys::sleep(SETTLE);
        UpNext::stale();
    }
}

/// Plays the first of `uris`, a song of what plays next, with the others after it. Within the
/// playlist or album that plays where what is kept says that it holds it, so that nothing has to
/// be asked first. Else the song is played as it is, and moved into the list afterwards if it
/// turns out to be of it.
fn jump(uris: &[&str], turn: &once::Turn) -> Result<(), Error> {
    let Some(&first) = uris.first() else {
        return Ok(());
    };
    let kept = UpNext::load().window;
    let told = Report::load().playback.map(|now| now.context);
    let context = told
        .filter(|context| !context.is_empty())
        .unwrap_or(kept.context);
    let held = kept_holds(&context, first);
    if held {
        match api::start(first, Some(&context), 0, None) {
            Err(Error::Other(_)) => {}
            done => return done,
        }
    }
    api::play_songs(uris, 0, None)?;
    let sent = now_ms();
    if !held && !turn.replaced() && api::holds(&context, first)? == Some(true) && !turn.replaced() {
        api::start(first, Some(&context), now_ms() - sent, None)?;
    }
    Ok(())
}

/// Whether what is kept of `context` has the song `uri`.
fn kept_holds(context: &str, uri: &str) -> bool {
    let window = UpNext::load().window;
    window.context == context && window.rows.iter().any(|row| row.uri == uri)
        || api::looked_up(context, uri)
}

/// Reads what came of a command. The pane shows what was asked for already, so this waits for
/// nothing that the user does.
fn settle(failed: Option<Error>) {
    let asked = now_ms();
    // The cover of a picked song can be got while Spotify takes it in.
    let report = Report::load();
    if let Some(song) = report.playback.filter(|_| report.picked.is_some()) {
        cover::fetch(&song.image);
    }
    let spent = Duration::from_millis(now_ms().saturating_sub(asked));
    sys::sleep(SETTLE.saturating_sub(spent));
    let ok = failed.is_none();
    refresh(failed);
    // Once more, as Spotify may still have named the song from before.
    if ok && Report::load().picked.is_some() {
        sys::sleep(SETTLE);
        refresh(None);
    }
}

/// Asks what plays after the song `after`, which the pane noted before it started this, and where
/// the song is in what plays.
fn up_next(after: &str) {
    let asked = api::list(&Source::Queue, 0).and_then(|mut page| {
        let old = UpNext::load();
        if old.after != after {
            return Ok(());
        }
        page.rows.truncate(UP_NEXT);
        let window = window_of(after, &old.window)?;
        let next = UpNext {
            after: after.to_owned(),
            context: old.context.clone(),
            rows: page.rows,
            window,
        };
        // Another song may have started meanwhile, or the queue changed.
        let now = UpNext::load();
        if now.after == after && now.context == old.context {
            next.save();
        }
        Ok(())
    });
    // Any other failure is not asked about again before the next song.
    if let Err(Error::Wait(seconds)) = asked {
        Report::update(|report| report.wait_until_ms = now_ms() + seconds * 1000);
        UpNext::stale();
    }
}

/// Adds the next page of the playlist or album to what shows under the player.
fn more(context: &str) {
    let end = |next: &UpNext| {
        let kept = next.window.context == context;
        next.window
            .rows
            .last()
            .filter(|_| kept)
            .map(|row| row.at + 1)
    };
    let Some(from) = end(&UpNext::load()) else {
        return;
    };
    let Ok(page) = api::continued(context, from) else {
        return;
    };
    // Another song may have started meanwhile.
    let mut next = UpNext::load();
    if end(&next) == Some(from) {
        next.window.rows.extend(page.rows);
        next.save();
    }
}

/// A page of a list. The queue goes on with what plays, as far as that can be told.
fn page_of(source: &Source, offset: u32, last: Option<&Found>) -> Result<api::Page, Error> {
    if *source != Source::Queue {
        return api::list(source, offset);
    }
    if offset > 0 {
        let context = last.and_then(|row| row.context.as_deref());
        return api::continued(context.unwrap_or_default(), offset);
    }
    let mut page = api::list(source, 0)?;
    if let Some(now) = Report::load().playback {
        // The queue still shows where the rest can't be read.
        if let Err(Error::Wait(seconds)) = api::after_queue(&mut page, &now) {
            return Err(Error::Wait(seconds));
        }
    }
    Ok(page)
}

/// The song that plays, as a row.
pub(crate) fn found(playback: &Playback) -> Found {
    Found {
        kind: "song".to_owned(),
        name: playback.title.clone(),
        by: playback.artist.clone(),
        uri: playback.uri.clone(),
        duration_ms: playback.duration_ms,
        album: playback.album.clone(),
        image: playback.thumb.clone(),
        ..Found::default()
    }
}

/// Where the song `after` is in what it plays in. Right after another list was started, Spotify
/// may still name the song or the list from before, so it is asked again. The player on this
/// computer doesn't say what plays in what, so Spotify is asked then too.
fn window_of(after: &str, old: &Window) -> Result<Window, Error> {
    // Kept when Spotify no longer says what plays.
    let kept = || {
        let holds = old.rows.iter().any(|row| row.uri == after);
        if holds {
            old.clone()
        } else {
            Window::default()
        }
    };
    let playing = Report::load().playback.filter(|now| now.uri == after);
    let Some(mut context) = playing.map(|now| now.context) else {
        return Ok(kept());
    };
    for look in 0..LOOKS {
        if look > 0 {
            sys::sleep(SETTLE);
        }
        if look > 0 || context.is_empty() {
            match api::playback().ok().flatten() {
                Some(told) if told.uri == after => context = told.context,
                _ => continue,
            }
            // It plays in nothing.
            if context.is_empty() {
                break;
            }
        }
        let window = api::window(&context, after, old)?;
        if !window.rows.is_empty() {
            return Ok(window);
        }
    }
    Ok(kept())
}

/// Does the queued commands, one at a time, so that they arrive in order.
fn drain() {
    loop {
        let (stale, wait) = (Duration::from_secs(30), Duration::from_millis(100));
        // Taken anew for each command, so that it never looks left behind. A process that gives up
        // can, because the one that holds it does the rest.
        let Some(_turn) = Lock::take("order.lock", stale, 100, wait) else {
            return;
        };
        let Some(words) = Queue::pop() else {
            return;
        };
        run(&words.iter().map(String::as_str).collect::<Vec<_>>());
    }
}

/// Plays on this computer, and then listens to the Soloist that does it.
fn play_here(words: &[&str], turn: once::Turn) -> bool {
    // Read now: a poll may find nothing playing while Soloist starts.
    let report = Report::load();
    let last = report.playback.or(report.last);
    let (done, started) = match soloist::device() {
        Ok((id, child)) => {
            let done = if words == ["play"] {
                resume(&id, last.as_ref())
            } else if let Some(done) = change(words, Some(&id)) {
                done
            } else {
                return false;
            };
            (done, Some((id, child)))
        }
        Err(err) => (Err(err), None),
    };
    // Listening goes on for as long as Soloist does, so others must not wait for it.
    drop(turn);
    settle(done.err());
    if let Some((id, child)) = started {
        if child.is_some() || !live::listening() {
            live::follow(child, &id);
        }
    }
    true
}

/// How Spotify says that there is nothing to go on with.
fn nothing_to_resume(err: &Error) -> bool {
    match err {
        Error::NoDevice => true,
        Error::Other(message) => message.starts_with("Server error"),
        Error::Wait(_) => false,
    }
}

/// Goes on with the music on `device`. A Soloist that just started may have nothing to go on with,
/// so this asks a few times, and then starts the `last` song where it was.
fn resume(device: &str, last: Option<&Playback>) -> Result<(), Error> {
    let mut done = api::play(Some(device));
    for _ in 0..RESUMES {
        if !done.as_ref().is_err_and(nothing_to_resume) {
            return done;
        }
        sys::sleep(RESUME_WAIT);
        done = api::play(Some(device));
    }
    match (done, last) {
        (Err(err), Some(song)) if nothing_to_resume(&err) => {
            let album = Some(song.album_uri.as_str()).filter(|uri| !uri.is_empty());
            api::start(&song.uri, album, song.progress_ms, Some(device))
        }
        (done, _) => done,
    }
}

/// Plays `uri` with shuffle on. Shuffle is set first, so that the first song is chosen by chance
/// too. With no device active that fails, or with one given it may be for another, so then it is
/// set after.
fn shuffled(uri: &str, device: Option<&str>) -> Result<(), Error> {
    let shuffle = || api::control(&["shuffle", "true"]).unwrap_or(Ok(()));
    let early = device.is_none() && shuffle().is_ok();
    api::start(uri, None, 0, device)?;
    if early {
        Ok(())
    } else {
        shuffle()
    }
}

/// Tells Spotify to change something. `None` if `words` aren't a command.
fn change(words: &[&str], device: Option<&str>) -> Option<Result<(), Error>> {
    Some(match *words {
        ["play"] => api::play(device),
        ["device"] => {
            let (current, playing) = Report::load()
                .playback
                .map_or_else(|| (String::new(), true), |now| (now.device_id, now.playing));
            api::next_device(&current, playing)
        }
        ["start", uri, context, from] => api::start(
            uri,
            Some(context).filter(|context| !context.is_empty()),
            from.parse().unwrap_or_default(),
            device,
        ),
        ["shuffled", uri] => shuffled(uri, device),
        ["transfer", id] => {
            let playing = Report::load().playback.is_none_or(|now| now.playing);
            api::transfer(id, playing)
        }
        ["songs", uris, ref from @ ..] => {
            let from = from
                .first()
                .and_then(|ms| ms.parse().ok())
                .unwrap_or_default();
            api::play_songs(&uris.split(',').collect::<Vec<_>>(), from, device)
        }
        ["liked", uris] => api::play_liked(&uris.split(',').collect::<Vec<_>>(), device),
        _ => api::control(words)?,
    })
}

/// Reads what is playing, and saves it with `failed`, what went wrong just before.
fn refresh(failed: Option<Error>) {
    // Asked to wait, so don't ask again right away.
    let read = match failed {
        Some(Error::Wait(seconds)) => Err(Error::Wait(seconds)),
        _ => api::playback(),
    };
    let report = Report::update(|report| {
        if failed.is_some() {
            report.picked = None;
        }
        report.problem = failed.map(|err| err.to_string());
        match read {
            Ok(playback) => {
                if playback.is_none() {
                    report.last = report.playback.take().or_else(|| report.last.take());
                }
                report.playback = playback;
                report.fetched_at_ms = now_ms();
                report.keep_held(report.fetched_at_ms);
                report.failures = 0;
            }
            Err(err) => {
                if let Error::Wait(seconds) = err {
                    report.wait_until_ms = now_ms() + seconds * 1000;
                }
                report.problem = Some(err.to_string());
                report.failures = report.failures.saturating_add(1);
            }
        }
    });
    // After the song shows: its cover, and whether it is saved.
    let song = report.playback.filter(|_| report.problem.is_none());
    if let Some(saved) = song.as_ref().and_then(decorate) {
        Report::update(|report| report.saved = Some(saved));
    }
    if let Some((way, says)) = song.as_ref().and_then(explicit::skip) {
        skip(way, says);
    }
}

/// Goes past an explicit song, or pauses.
fn skip(way: &str, says: &str) {
    let done = change(&[way], None).and_then(Result::err);
    Report::update(|report| report.note = Some(says.to_owned()));
    // Which ends: each song is skipped once, and only so many in a row.
    sys::sleep(SETTLE);
    refresh(done);
}

/// Gets what a new song needs: its cover, and once, whether it is in the library. `None` when that
/// is known already. Without permission, no heart shows.
pub(crate) fn decorate(song: &Playback) -> Option<(String, bool)> {
    cover::fetch(&song.image);
    if Report::load()
        .saved
        .is_some_and(|(known, _)| known == song.uri)
    {
        return None;
    }
    let saved = api::is_saved(&song.uri).ok()?;
    Some((song.uri.clone(), saved))
}

fn save(uri: &str) {
    let done = api::toggle_saved(uri);
    let listing = Listing::load();
    let row = listing.rows.iter().find(|row| row.uri == uri);
    // Artists and playlists are followed, not saved.
    let followed = row.filter(|row| matches!(row.kind.as_str(), "artist" | "playlist"));
    let note = match &done {
        Ok(saved) => match (followed, saved) {
            (Some(row), true) => format!("Following {}.", row.name),
            (Some(row), false) => format!("Unfollowed {}.", row.name),
            (None, true) => "Saved to your library.".to_owned(),
            (None, false) => "Removed from your library.".to_owned(),
        },
        Err(err) => err.to_string(),
    };
    Report::update(|report| match &done {
        Ok(saved) => {
            if let Some((known, is_saved)) = &mut report.saved {
                if known == uri {
                    *is_saved = *saved;
                }
            }
        }
        Err(err) => {
            // The heart changed at the click.
            report.flip_saved(uri);
            report.problem = Some(err.to_string());
        }
    });
    if done.is_ok() {
        Report::update(|report| report.note = Some(note.clone()));
    }
    let gone = done == Ok(false) && row.is_some();
    let listing = Listing::update(|listing| listing.note = Some(note.clone()));
    if gone && listing.source.as_ref().is_some_and(in_library) {
        reload(&listing);
    }
}

/// Whether a list loses what is taken out of the library.
const fn in_library(source: &Source) -> bool {
    matches!(
        source,
        Source::Library
            | Source::SavedAlbums
            | Source::FollowedArtists
            | Source::Liked
            | Source::Episodes
            | Source::Podcasts
            | Source::Audiobooks
    )
}

/// Says how a change to a playlist went, and `reload_it` if it changed the list.
fn edited(done: Result<(), Error>, says: &str, reload_it: bool) {
    let note = done.map_or_else(|err| err.to_string(), |()| says.to_owned());
    let listing = Listing::update(|listing| listing.note = Some(note));
    if reload_it {
        reload(&listing);
    }
}

/// Loads the list anew, as far as it had been loaded.
fn reload(before: &Listing) {
    let Some(source) = &before.source else {
        return;
    };
    // Spotify takes a moment to show what it was told.
    sys::sleep(SETTLE);
    let mut answer = page_of(source, 0, None);
    while let Ok(page) = &mut answer {
        let loaded = |next| before.next.is_none_or(|end| next < end);
        let Some(next) = page.next.filter(|&next| loaded(next)) else {
            break;
        };
        match page_of(source, next, page.rows.last()) {
            Ok(more) => {
                page.rows.extend(more.rows);
                page.hidden += more.hidden;
                page.next = more.next;
            }
            Err(err) => answer = Err(err),
        }
    }
    Listing::update(|listing| {
        if listing.generation == before.generation && listing.source.as_ref() == Some(source) {
            if answer.is_ok() {
                listing.rows.clear();
                listing.hidden = 0;
            }
            listing.add(answer.map_err(|err| err.to_string()));
        }
    });
}

/// Loads the rows from `offset`, and the pages after them while the pane wants them all.
fn list(source: &Source, offset: u32, generation: u64) {
    let mut from = Some(offset);
    while let Some(offset) = from.take() {
        let last = Listing::load().rows.pop();
        let answer = page_of(source, offset, last.as_ref()).map_err(|err| err.to_string());
        // A page of nothing but explicit ones leaves nothing to scroll to.
        let none = matches!(&answer, Ok(page) if page.rows.is_empty() && page.hidden > 0);
        Listing::update(|listing| {
            // Another list, or this one anew, may have been opened meanwhile.
            if listing.generation == generation && listing.source.as_ref() == Some(source) {
                listing.add(answer);
                let wanted = none
                    || listing.all && listing.rows.len() < ALL
                    || listing.rows.len() < listing.until;
                if wanted && listing.problem.is_none() {
                    let queue = *source == Source::Queue && listing.rows.len() >= MOST;
                    from = listing.next.filter(|_| !queue);
                    listing.loading = from.is_some();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_poll_skips_an_explicit_song_and_reads_what_follows() {
        crate::testing::login();
        assert!(crate::settings::update(|settings| settings.hide_explicit = true).is_ok());
        let playing = |id: &str, explicit: bool| {
            format!(
                r#"{{"is_playing":true,"item":{{"name":"S","uri":"spotify:track:{id}","explicit":{explicit}}}}}"#
            )
        };
        crate::testing::reply(200, &playing("a", true));
        crate::testing::reply(200, "[true]");
        crate::testing::reply(204, "");
        crate::testing::reply(200, &playing("b", false));
        crate::testing::reply(200, "[false]");
        assert!(super::run(&["poll"]));
        let skips = crate::testing::requests()
            .iter()
            .filter(|one| one.url.ends_with("/next"))
            .count();
        let report = crate::state::Report::load();
        assert_eq!(skips, 1);
        assert_eq!(
            report.playback.map(|now| now.uri).as_deref(),
            Some("spotify:track:b")
        );
        assert_eq!(report.note.as_deref(), Some("Skipped an explicit song."));
    }

    use super::*;
    use crate::{store, testing};
    use std::path::PathBuf;

    const SONG: &str = r#"{"is_playing":true,"item":{"name":"S","uri":"spotify:track:1"}}"#;

    fn urls() -> Vec<String> {
        testing::requests()
            .iter()
            .map(|request| request.url.replace("https://api.spotify.com/v1", ""))
            .collect()
    }

    fn opened(source: Source, rows: &[(&str, &str)]) {
        let row = |&(kind, uri): &(&str, &str)| api::Found {
            kind: kind.to_owned(),
            name: "N".to_owned(),
            uri: uri.to_owned(),
            ..api::Found::default()
        };
        Listing {
            source: Some(source),
            rows: rows.iter().map(row).collect(),
            ..Listing::default()
        }
        .save();
    }

    #[test]
    fn a_poll_without_an_answer_is_counted_until_one_comes() {
        testing::login();
        testing::reply_nothing();
        assert!(run(&["poll"]));
        assert_eq!(Report::load().failures, 1);
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        let report = Report::load();
        assert_eq!((report.failures, report.problem), (0, None));
        // Nothing plays any more, but the song is kept to start again with.
        testing::reply(204, "");
        assert!(run(&["poll"]));
        let report = Report::load();
        assert!(report.playback.is_none());
        assert_eq!(report.last.map(|song| song.title), Some("S".to_owned()));
    }

    #[test]
    fn knows_the_commands_of_new_work() {
        for words in [
            &["sleep"][..],
            &["detect-app"],
            &["copy", "url"],
            &["thumbs", "no host"],
        ] {
            assert!(run(words));
        }
        opened(Source::Liked, &[]);
        testing::login();
        testing::reply(200, r#"{"items":[]}"#);
        let details = r#"{"name":"N","description":"","public":false,"cover":null}"#;
        assert!(run(&["details", "spotify:playlist:p", details]));
        assert!(Listing::load().note.is_some());
    }

    #[test]
    fn queued_commands_go_in_order_and_look_once() {
        testing::login();
        Queue::push(&["seek", "1"]);
        Queue::push(&["volume", "2"]);
        for _ in 0..3 {
            testing::reply(204, "");
        }
        assert!(run(&["queued"]));
        assert_eq!(
            urls(),
            [
                "/me/player/seek?position_ms=1",
                "/me/player/volume?volume_percent=2",
                "/me/player?additional_types=episode",
            ]
        );
        assert!(Queue::is_empty());
        assert!(!store::path("order.lock").exists());
    }

    /// What Spotify says of a device at this volume, playing this song.
    fn at_volume(device: &str, volume: u8) -> String {
        format!(
            r#"{{"is_playing":true,"progress_ms":1000,"shuffle_state":false,"repeat_state":"off",
            "device":{{"id":"{device}","volume_percent":{volume}}},
            "item":{{"name":"S","uri":"spotify:track:1","duration_ms":200000}}}}"#
        )
    }

    fn volume() -> Option<u8> {
        Report::load().playback.and_then(|now| now.volume)
    }

    /// A pane that shows a song on device `d` at volume 50.
    fn at_fifty() -> crate::ui::Spotify {
        let pane = testing::pane();
        testing::reply(200, &at_volume("d", 50));
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        drop(pane);
        crate::ui::Spotify::load()
    }

    #[test]
    fn a_stale_reading_leaves_the_volume_that_was_set() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Up"));
        testing::reply(204, "");
        // Spotify still says what it said before.
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["queued"]));
        assert_eq!(volume(), Some(55));
        // So the next press counts from what was set.
        let mut pane = crate::ui::Spotify::load();
        pane.on_key(testing::key("Up"));
        assert_eq!(volume(), Some(60));
    }

    #[test]
    fn a_volume_is_held_only_for_a_while_and_on_its_device() {
        let pane = at_fifty();
        let set = |ago: u64| {
            Report::update(|report| report.hold(&["volume", "80"], now_ms() - ago));
        };
        let poll = |device: &str| {
            testing::reply(200, &at_volume(device, 20));
            assert!(run(&["poll"]));
            volume()
        };
        set(0);
        assert_eq!(poll("d"), Some(80));
        assert_eq!(poll("other"), Some(20));
        set(60_000);
        assert_eq!(poll("d"), Some(20));
        // A device that has no volume gets none.
        set(0);
        testing::reply(200, r#"{"device":{"id":"d"},"item":{"name":"S"}}"#);
        assert!(run(&["poll"]));
        assert_eq!(volume(), None);
        drop(pane);
    }

    #[test]
    fn a_volume_that_could_not_be_set_is_not_held() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Up"));
        testing::reply_nothing();
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["queued"]));
        assert_eq!(volume(), Some(50));
        // Nor one whose command never started.
        testing::break_starting();
        pane.on_key(testing::key("Up"));
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["poll"]));
        assert_eq!(volume(), Some(50));
    }

    #[test]
    fn stale_readings_leave_shuffle_repeat_and_the_place_in_the_song() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        for key in ["s", "x", "Right"] {
            pane.on_key(testing::key(key));
        }
        let poll = || {
            testing::reply(200, &at_volume("d", 50));
            assert!(run(&["poll"]));
            Report::load().playback.unwrap_or_default()
        };
        let now = poll();
        assert_eq!((now.shuffle, now.repeat.as_str()), (true, "context"));
        assert!(now.progress_ms >= 11_000, "{}", now.progress_ms);
        // Once the song has been moved on in another way, what Spotify says counts.
        pane.on_key(testing::key("n"));
        assert_eq!(poll().progress_ms, 1000);
    }

    fn playing() -> Option<bool> {
        Report::load().playback.map(|now| now.playing)
    }

    #[test]
    fn a_stale_reading_leaves_the_song_paused() {
        use rexkit_block::RexBlock;
        let mut pane = at_fifty();
        pane.on_key(testing::key("Space"));
        testing::reply(204, "");
        // Spotify still says that it plays, and that it can't resume.
        let stale =
            at_volume("d", 50).replacen('{', r#"{"actions":{"disallows":{"resuming":true}},"#, 1);
        testing::reply(200, &stale);
        assert!(run(&["pause"]));
        assert_eq!(playing(), Some(false));
        let disallows = Report::load().playback.map(|now| now.disallows);
        assert_eq!(disallows, Some(Vec::new()));
    }

    #[test]
    fn a_pause_is_dropped_on_failure_and_for_another_song_device_or_command() {
        use rexkit_block::RexBlock;
        let poll = |device: &str| {
            testing::reply(200, &at_volume(device, 50));
            assert!(run(&["poll"]));
            playing()
        };
        let mut pane = at_fifty();
        pane.on_key(testing::key("Space"));
        testing::reply_nothing();
        testing::reply(200, &at_volume("d", 50));
        assert!(run(&["pause"]));
        assert_eq!(playing(), Some(true));
        let pause = |pane: &mut crate::ui::Spotify| {
            Report::update(|report| report.hold(&["pause"], now_ms()));
            assert_eq!(poll("d"), Some(false));
            pane.on_key(testing::key("w"));
        };
        pause(&mut pane);
        assert_eq!(poll("other"), Some(true));
        // Another song is playing: its reading counts.
        testing::reply(200, &at_volume("d", 50).replace("track:1", "track:2"));
        testing::reply(200, "[false]");
        assert!(run(&["poll"]));
        assert_eq!(playing(), Some(true));
        assert_eq!(poll("d"), Some(false));
        // Skipped, maybe to the same song anew.
        pane.on_key(testing::key("n"));
        assert_eq!(poll("d"), Some(true));
        // Soloist plays, without a hold of its own.
        pause(&mut pane);
        pane.on_options(serde_json::json!({ "player": "soloist" }));
        pane.on_key(testing::key("Space"));
        assert_eq!(poll("d"), Some(true));
    }

    #[test]
    fn a_liked_song_plays_within_liked_songs() {
        testing::login();
        testing::reply(200, r#"{"id":"me"}"#);
        testing::reply(204, "");
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["liked", "spotify:track:1,spotify:track:2"]));
        let body = testing::body(1).unwrap_or_default();
        assert_eq!(body["context_uri"], "spotify:user:me:collection");
        assert_eq!(body["offset"]["uri"], "spotify:track:1");
    }

    #[test]
    fn liked_songs_are_sent_one_by_one_when_their_context_is_refused() {
        testing::login();
        testing::reply(200, r#"{"id":"me"}"#);
        testing::reply(400, r#"{"error":{"message":"Invalid context uri"}}"#);
        testing::reply(204, "");
        testing::reply(200, SONG);
        testing::reply(200, "[false]");
        assert!(run(&["liked", "spotify:track:1,spotify:track:2"]));
        let body = testing::body(2).unwrap_or_default();
        assert_eq!(body["uris"][1], "spotify:track:2");
        assert_eq!(Report::load().problem, None);
    }

    /// What Spotify says plays: the song `id`, within `context`.
    fn within(context: &str, id: u8) -> String {
        format!(
            r#"{{"is_playing":true,"context":{{"uri":"{context}"}},
            "item":{{"name":"S","uri":"spotify:track:{id}"}}}}"#
        )
    }

    /// A page of a playlist's songs, or of an album's.
    fn holding(songs: &[u8], more: bool) -> String {
        let item = |id: &u8| {
            format!(r#"{{"item":{{"uri":"spotify:track:{id}"}},"uri":"spotify:track:{id}"}}"#)
        };
        let songs: Vec<String> = songs.iter().map(item).collect();
        let next = if more { r#""more""# } else { "null" };
        format!(r#"{{"next":{next},"items":[{}]}}"#, songs.join(","))
    }

    /// Jumps to song 4, with 5 after it, and gives what was asked to play.
    fn jumps(replies: &[(u16, String)]) -> Vec<serde_json::Value> {
        testing::login();
        let before = testing::requests().len();
        for (status, body) in replies {
            testing::reply(*status, body);
        }
        assert!(run(&["jump", "spotify:track:4,spotify:track:5"]));
        let sent = testing::requests();
        assert!(sent.iter().all(|one| !one.url.ends_with("/next")));
        (before..sent.len())
            .filter(|&at| sent[at].method == "PUT")
            .filter_map(testing::body)
            .collect()
    }

    const PLAYLIST: &str = "spotify:playlist:p";

    fn ok(body: String) -> (u16, String) {
        (200, body)
    }

    fn context_of(body: &serde_json::Value) -> &str {
        body["context_uri"].as_str().unwrap_or("uris")
    }

    /// Spotify plays `context`, and `kept` are the songs of it that are at hand.
    fn playing_in(context: &str, kept: &[u8]) {
        testing::login();
        Report::update(|report| {
            report.playback = Some(Playback {
                context: context.to_owned(),
                ..Playback::default()
            });
        });
        let row = |id: &u8| Found {
            uri: format!("spotify:track:{id}"),
            ..Found::default()
        };
        UpNext {
            window: Window {
                context: context.to_owned(),
                rows: kept.iter().map(row).collect(),
                ..Window::default()
            },
            ..UpNext::default()
        }
        .save();
    }

    #[test]
    fn jumps_with_one_request_within_a_list_that_is_known_to_hold_the_song() {
        for context in [PLAYLIST, "spotify:album:a", "spotify:user:me:collection"] {
            playing_in(context, &[1, 4]);
            let before = testing::requests().len();
            let played = jumps(&[(204, String::new())]);
            assert_eq!(played.len(), 1, "{context}");
            assert_eq!(context_of(&played[0]), context);
            assert_eq!(played[0]["offset"]["uri"], "spotify:track:4");
            // Nothing is asked before the song is started.
            assert_eq!(testing::requests()[before].method, "PUT", "{context}");
        }
    }

    #[test]
    fn plays_the_song_first_and_then_moves_it_into_the_list_that_holds_it() {
        playing_in(PLAYLIST, &[]);
        let before = testing::requests().len();
        let done = (204, String::new());
        let played = jumps(&[done.clone(), ok(holding(&[1, 4], false)), done]);
        assert_eq!(testing::requests()[before].method, "PUT");
        assert_eq!(context_of(&played[0]), "uris");
        assert_eq!(played[0]["uris"][1], "spotify:track:5");
        assert_eq!(context_of(&played[1]), PLAYLIST);
        assert_eq!(played[1]["offset"]["uri"], "spotify:track:4");
    }

    #[test]
    fn leaves_the_songs_as_they_are_where_no_list_holds_them() {
        let barred = (403, r#"{"error":{"message":"Forbidden"}}"#.to_owned());
        for (context, told) in [
            (PLAYLIST, Some(ok(holding(&[1], false)))),
            (PLAYLIST, Some(barred)),
            ("spotify:artist:a", None),
            ("", None),
        ] {
            playing_in(context, &[]);
            let mut replies = vec![(204, String::new())];
            replies.extend(told);
            let played = jumps(&replies);
            assert_eq!(played.len(), 1, "{context}");
            assert_eq!(context_of(&played[0]), "uris", "{context}");
        }
    }

    #[test]
    fn sends_the_songs_when_the_list_is_refused() {
        playing_in(PLAYLIST, &[4]);
        let refused = (400, r#"{"error":{"message":"Bad"}}"#.to_owned());
        let played = jumps(&[refused, (204, String::new())]);
        assert_eq!(played.len(), 2);
        assert_eq!(played[1]["uris"][0], "spotify:track:4");
    }

    #[test]
    fn a_jump_that_is_told_to_wait_asks_no_more() {
        for kept in [&[4][..], &[]] {
            playing_in(PLAYLIST, kept);
            Report::update(|report| report.wait_until_ms = 0);
            let before = testing::requests().len();
            testing::reply_with(429, &["Retry-After: 7"], "");
            assert!(run(&["jump", "spotify:track:4"]));
            assert_eq!(testing::requests().len(), before + 1);
            assert!(Report::load().wait_until_ms > now_ms());
        }
    }

    #[test]
    fn a_picked_song_shows_until_spotify_plays_it_and_is_undone_on_failure() {
        testing::login();
        let song = |uri: &str| Playback {
            uri: uri.to_owned(),
            playing: true,
            ..Playback::default()
        };
        let pick = || {
            Report::update(|report| {
                report.playback = Some(song("spotify:track:1"));
                report.picked = None;
                report.pick(song("spotify:track:2"), now_ms());
            })
        };
        let shown = || Report::load().playback.map(|one| one.uri);
        assert_eq!(
            pick().playback.map(|one| one.uri).as_deref(),
            Some("spotify:track:2")
        );
        // A reading from before the pick.
        testing::reply(200, &within(PLAYLIST, 1));
        refresh(None);
        assert_eq!(shown().as_deref(), Some("spotify:track:2"));
        testing::reply(200, &within(PLAYLIST, 2));
        refresh(None);
        assert!(Report::load().picked.is_none());
        pick();
        testing::reply(200, &within(PLAYLIST, 1));
        refresh(Some(Error::Other("No".to_owned())));
        assert_eq!(shown().as_deref(), Some("spotify:track:1"));
        // Nothing was sent at all.
        pick();
        let undone = Report::update(Report::unpick);
        assert_eq!(
            undone.playback.map(|one| one.uri).as_deref(),
            Some("spotify:track:1")
        );
    }

    /// A page of `count` songs from `from` of a list of `total`.
    fn songs(from: u32, count: u32, total: u32) -> String {
        let items: Vec<String> = (from..from + count)
            .map(|n| {
                format!(r#"{{"item":{{"type":"track","name":"{n}","uri":"spotify:track:{n}"}}}}"#)
            })
            .collect();
        format!(r#"{{"total":{total},"items":[{}]}}"#, items.join(","))
    }

    #[test]
    fn keeps_the_window_of_the_playlist_around_the_song() {
        testing::login();
        testing::reply(200, r#"{"name":"Mix"}"#);
        for page in 0..2 {
            testing::reply(200, &songs(page * 50, 50, 300));
        }
        testing::reply(200, &songs(40, 50, 300));
        let window = api::window(MIX_URI, "spotify:track:60", &api::Window::default());
        let window = window.unwrap_or_default();
        assert_eq!(
            (window.name.as_str(), window.at, window.total),
            ("Mix", 60, 300)
        );
        assert_eq!(window.rows.first().map(|row| row.at), Some(40));
        assert!(urls()
            .last()
            .is_some_and(|url| url.ends_with("limit=50&offset=40")));
        // The next song is in it already.
        let asked = testing::requests().len();
        let next = api::window(MIX_URI, "spotify:track:61", &window).unwrap_or_default();
        assert_eq!((next.at, testing::requests().len()), (61, asked));
        // Far from there, its place is known, so one page is enough.
        testing::reply(200, &songs(0, 50, 300));
        let back = api::window(MIX_URI, "spotify:track:2", &next).unwrap_or_default();
        assert_eq!((back.at, testing::requests().len()), (2, asked + 1));
        // What has no order, or may not be read, has none.
        let none = api::Window::default();
        assert_eq!(
            api::window("spotify:artist:a", "u", &none),
            Ok(none.clone())
        );
        testing::reply(403, "");
        assert_eq!(api::window("spotify:album:z", "u", &none), Ok(none));
    }

    #[test]
    fn looks_again_in_a_list_that_was_changed_and_keeps_places_of_what_it_cannot_read() {
        testing::login();
        let liked = "spotify:user:me:collection";
        testing::reply(
            200,
            r#"{"total":2,"items":[{"track":null},{"track":{"type":"track","uri":"b"}}]}"#,
        );
        testing::reply(
            200,
            r#"{"total":2,"items":[{"track":null},{"track":{"type":"track","uri":"b"}}]}"#,
        );
        let window = api::window(liked, "b", &api::Window::default()).unwrap_or_default();
        assert_eq!(
            (window.name.as_str(), window.at, window.rows.len()),
            ("Liked Songs", 1, 1)
        );
        // It moved to the front.
        let moved = r#"{"total":1,"items":[{"track":{"type":"track","uri":"b"}}]}"#;
        testing::reply(200, r#"{"total":1,"items":[]}"#);
        testing::reply(200, moved);
        testing::reply(200, moved);
        let none = api::Window::default();
        assert_eq!(
            api::window(liked, "b", &none).map(|window| window.at),
            Ok(0)
        );
    }

    fn report_playing(context: &str) {
        Report::update(|report| {
            report.playback = Some(Playback {
                uri: "spotify:track:1".to_owned(),
                context: context.to_owned(),
                ..Playback::default()
            });
        });
        let mut next = UpNext::load();
        next.after = "spotify:track:1".to_owned();
        next.save();
    }

    #[test]
    fn asks_for_the_context_that_the_player_here_does_not_tell() {
        testing::login();
        report_playing("");
        testing::reply(200, r#"{"queue":[]}"#);
        testing::reply(
            200,
            r#"{"item":{"type":"track","name":"S","uri":"spotify:track:1"},"context":{"uri":"spotify:playlist:p"}}"#,
        );
        testing::reply(200, r#"{"name":"Mix"}"#);
        testing::reply(200, &songs(0, 3, 3));
        testing::reply(200, &songs(0, 3, 3));
        assert!(run(&["up-next", "spotify:track:1"]));
        assert_eq!(UpNext::load().window.name, "Mix");
        // Once Spotify says nothing of it, it is kept.
        testing::reply(200, r#"{"queue":[]}"#);
        testing::reply(204, "");
        assert!(run(&["up-next", "spotify:track:1"]));
        assert_eq!(UpNext::load().window.name, "Mix");
    }

    /// What Spotify says that plays.
    fn says(uri: &str, context: &str) -> String {
        format!(
            r#"{{"item":{{"type":"track","name":"S","uri":"{uri}"}},"context":{{"uri":"{context}"}}}}"#
        )
    }

    /// A new process for a tick of the Now page, and another for what it starts.
    fn tick_and_fetch() -> bool {
        use rexkit_block::RexBlock;
        let before = testing::started().len();
        let mut pane = testing::pane();
        pane.on_resize(100, 40);
        pane.on_tick(1000);
        let started = testing::started().split_off(before);
        let asked = started.into_iter().find(|words| words[0] == "up-next");
        asked.is_some_and(|words| run(&[&words[0], &words[1]]))
    }

    fn playing_now(context: &str) {
        Report::update(|report| {
            report.playback = Some(Playback {
                uri: "spotify:track:1".to_owned(),
                context: context.to_owned(),
                duration_ms: 200_000,
                ..Playback::default()
            });
            report.fetched_at_ms = u64::MAX / 2;
        });
    }

    #[test]
    fn a_first_reading_from_before_the_switch_does_not_stick() {
        // The player here tells no context, and Spotify still names the song from before.
        testing::login();
        playing_now("");
        testing::reply(200, r#"{"queue":[]}"#);
        testing::reply(200, &says("spotify:track:0", "spotify:playlist:a"));
        testing::reply(200, &says("spotify:track:1", "spotify:playlist:b"));
        testing::reply(200, r#"{"name":"B"}"#);
        testing::reply(200, &songs(0, 3, 3));
        testing::reply(200, &songs(0, 3, 3));
        assert!(tick_and_fetch());
        assert_eq!(UpNext::load().window.name, "B");
    }

    #[test]
    fn a_context_that_is_told_later_is_asked_about_again() {
        // The first poll after the switch names the new song with the old context.
        for (old, new) in [
            ("spotify:user:me:collection", "spotify:album:b"),
            ("spotify:album:a", "spotify:playlist:b"),
            ("spotify:playlist:a", "spotify:user:me:collection"),
        ] {
            testing::login();
            UpNext::forget();
            playing_now(old);
            assert!(tick_and_fetch(), "{old}");
            playing_now(new);
            assert!(tick_and_fetch(), "{new}");
            assert_eq!(UpNext::load().context, new);
            // And only once.
            assert!(!tick_and_fetch(), "{new}");
        }
    }

    const MIX_URI: &str = "spotify:playlist:p";

    #[test]
    fn asks_what_plays_next_and_keeps_twenty() {
        testing::login();
        let item = r#"{"type":"track","uri":"spotify:track:2","name":"N\u001bx"}"#;
        let queue = format!(r#"{{"queue":[{}]}}"#, [item; 22].join(","));
        let noted = |after: &str| {
            UpNext {
                after: after.to_owned(),
                rows: Vec::new(),
                ..UpNext::default()
            }
            .save();
        };
        noted("a");
        testing::reply(200, &queue);
        assert!(run(&["up-next", "a"]));
        let kept = UpNext::load();
        assert_eq!((kept.after.as_str(), kept.rows.len()), ("a", UP_NEXT));
        assert_eq!(kept.rows[0].name, "Nx");
        assert_eq!(urls()[0], "/me/player/queue");
        // The song changed while it was on its way.
        noted("b");
        testing::reply(200, &queue);
        assert!(run(&["up-next", "a"]));
        assert_eq!(UpNext::load().rows.len(), 0);
        // Without an answer it is not asked again, but after a wait it is.
        testing::reply_nothing();
        assert!(run(&["up-next", "b"]));
        assert_eq!(UpNext::load().after, "b");
        testing::reply_with(429, &["Retry-After: 7"], "");
        assert!(run(&["up-next", "b"]));
        assert_eq!(UpNext::load().after, "");
        assert!(Report::load().wait_until_ms > now_ms());
    }

    #[test]
    fn queueing_and_shuffling_forget_what_plays_next() {
        testing::login();
        let noted = || {
            UpNext {
                after: "a".to_owned(),
                rows: Vec::new(),
                ..UpNext::default()
            }
            .save();
        };
        for (words, forgets) in [
            (&["queue", "spotify:track:1"][..], true),
            (&["shuffle", "true"], true),
            (&["volume", "3"], false),
        ] {
            noted();
            testing::reply(204, "");
            testing::reply(204, "");
            assert!(run(words));
            assert_eq!(UpNext::load().after.is_empty(), forgets, "{words:?}");
        }
        // A command that failed changed nothing.
        noted();
        testing::reply_nothing();
        assert!(run(&["shuffle", "true"]));
        assert_eq!(UpNext::load().after, "a");
        // Soloist takes orders itself.
        assert!(store::write(&store::path("soloist.json"), &"soloist").is_ok());
        assert!(store::write(&store::path("live.json"), &(now_ms(), true)).is_ok());
        testing::program_says(true, "");
        assert!(run(&["shuffle", "true"]));
        assert_eq!(UpNext::load().after, "");
    }

    #[test]
    fn starts_the_last_song_when_there_is_nothing_to_resume() {
        testing::login();
        let song = Playback {
            uri: "spotify:track:1".to_owned(),
            album_uri: "spotify:album:2".to_owned(),
            progress_ms: 3000,
            ..Playback::default()
        };
        for _ in 0..=RESUMES {
            testing::reply(500, r#"{"error":{"message":"Server error."}}"#);
        }
        testing::reply(204, "");
        assert_eq!(resume("d", Some(&song)), Ok(()));
        let body = testing::body(testing::requests().len() - 1).unwrap_or_default();
        assert_eq!(body["context_uri"], "spotify:album:2");
        assert_eq!(body["offset"]["uri"], "spotify:track:1");
        assert_eq!(body["position_ms"], 3000);
    }

    #[test]
    fn a_playlist_may_be_named_like_the_flag() {
        testing::login();
        opened(Source::Liked, &[]);
        for words in [
            &["create", HERE][..],
            &["rename", "spotify:playlist:p", HERE],
        ] {
            testing::reply(200, "{}");
            testing::reply(200, r#"{"items":[]}"#);
            assert!(run(words));
        }
        let sent = testing::requests();
        let named = (0..sent.len())
            .filter_map(testing::body)
            .filter(|body| body["name"] == HERE);
        assert_eq!(named.count(), 2);
    }

    #[test]
    fn a_list_opened_anew_drops_the_rows_of_the_one_before() {
        testing::login();
        opened(Source::Liked, &[]);
        let page = r#"{"items":[{"track":{"type":"track","uri":"a"}}]}"#;
        testing::reply(200, page);
        // Opened again while the page is on its way.
        testing::while_sending(|| {
            Listing::update(|listing| listing.generation += 1);
        });
        let source = serde_json::to_string(&Source::Liked).unwrap_or_default();
        assert!(run(&["list", &source, "0", "0"]));
        assert_eq!(Listing::load().rows.len(), 0);
        testing::reply(200, page);
        assert!(run(&["list", &source, "0", "1"]));
        assert_eq!(Listing::load().rows.len(), 1);
    }

    #[test]
    fn a_reload_leaves_a_list_that_was_opened_anew() {
        testing::login();
        opened(Source::Liked, &[("song", "old")]);
        testing::reply(204, "");
        testing::reply(200, r#"{"items":[]}"#);
        testing::while_sending(|| {
            testing::while_sending(|| {
                Listing::update(|listing| listing.generation += 1);
            });
        });
        assert!(run(&["remove", "spotify:playlist:p", "spotify:track:1"]));
        assert_eq!(Listing::load().rows.len(), 1);
    }

    #[test]
    fn plays_with_a_soloist_that_it_starts() {
        testing::login();
        assert!(store::write(&store::path("soloist.json"), &PathBuf::from("soloist")).is_ok());
        testing::reply(200, r#"{"devices":[]}"#);
        testing::next_process(None, "");
        testing::reply(200, r#"{"devices":[{"id":"d","name":"Rex"}]}"#);
        testing::reply(204, "");
        testing::reply(204, "");
        // For the listener.
        testing::next_process(None, "");
        assert!(run(&[HERE, "play"]));
        assert_eq!(testing::requests()[2].method, "PUT");
        assert_eq!(testing::ran().len(), 3);
    }

    #[test]
    fn following_says_who_and_unfollowing_reloads() {
        testing::login();
        opened(Source::Library, &[("playlist", "spotify:playlist:p")]);
        testing::reply(200, "[false]");
        testing::reply(200, "");
        assert!(run(&["save", "spotify:playlist:p"]));
        assert_eq!(Listing::load().note.as_deref(), Some("Following N."));
        testing::reply(200, "[true]");
        testing::reply(200, "");
        testing::reply(200, r#"{"items":[]}"#);
        assert!(run(&["save", "spotify:playlist:p"]));
        let listing = Listing::load();
        assert_eq!(listing.note.as_deref(), Some("Unfollowed N."));
        // Only the parts of the library are left.
        assert!(listing.rows.iter().all(|row| row.kind.is_empty()));
    }

    #[test]
    fn loads_pages_up_to_the_row_that_is_wanted_and_no_further() {
        testing::login();
        opened(Source::Liked, &[]);
        Listing::update(|listing| listing.until = 2);
        for uri in ["a", "b", "c"] {
            testing::reply(
                200,
                &format!(
                    r#"{{"next":"more","items":[{{"track":{{"type":"track","uri":"{uri}"}}}}]}}"#
                ),
            );
        }
        let source = serde_json::to_string(&Source::Liked).unwrap_or_default();
        let generation = Listing::load().generation.to_string();
        assert!(run(&["list", &source, "0", &generation]));
        assert_eq!(Listing::load().rows.len(), 2);
        assert_eq!(urls().len(), 2);
    }

    #[test]
    fn a_reload_keeps_every_page_that_was_loaded() {
        testing::login();
        let source = Source::Liked;
        opened(source, &[]);
        Listing::update(|listing| listing.next = Some(100));
        testing::reply(204, "");
        let page = |uri: &str| {
            format!(r#"{{"next":"more","items":[{{"track":{{"type":"track","uri":"{uri}"}}}}]}}"#)
        };
        testing::reply(200, &page("a"));
        testing::reply(200, &page("b"));
        assert!(run(&["remove", "spotify:playlist:p", "spotify:track:1"]));
        let listing = Listing::load();
        assert_eq!((listing.rows.len(), listing.next), (2, Some(100)));
        assert_eq!(listing.note.as_deref(), Some("Removed."));
    }
}
