//! What can be done with a song, album, artist or playlist, in a small menu over the view, and the
//! large cover, which is the same with fewer choices and the picture. Closing it leaves the view
//! as it was.

use rexkit_block::{widgets::width, Frame, MouseEvent, MouseKind, Style};
use serde::{Deserialize, Serialize};

use super::{
    chrome::accent_fill,
    line,
    nav::{draw_page_header, over_back},
    pins, truncate, Spotify, View,
};
use crate::{
    api::{Found, Source},
    cover::{self, Cover},
    desktop, settings,
    state::Report,
};

/// The row of the first choice.
const FROM: u16 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Menu {
    item: Found,
    /// The address of its large cover, where that is known.
    image: String,
    /// The playlist on screen that it can be taken out of, or nothing.
    playlist: String,
    at: usize,
    /// The choice that was made once, of those that must be made twice.
    armed: Option<Act>,
    /// The large cover, with what can be done with it.
    cover: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Act {
    Play,
    Like,
    Queue,
    Add,
    Album,
    Artist,
    Info,
    Cover,
    CopyImage,
    Open,
    Browse,
    Copy,
    Remove,
    Pin,
    Close,
}

/// The heart, where it is known whether the song is saved, and the button of the menu.
pub(super) fn marks(liked: Option<bool>) -> (Option<&'static str>, &'static str) {
    let words = settings::get().labels;
    let heart = liked.map(|liked| match (liked, words) {
        (true, false) => "♥",
        (false, false) => "♡",
        (true, true) => "liked",
        (false, true) => "like",
    });
    (heart, if words { "more" } else { "⋯" })
}

/// Where the heart and the button go after `text` from column `x`, both before `end`, each with
/// its key.
pub(super) fn after(
    x: u16,
    text: &str,
    end: u16,
    liked: Option<bool>,
) -> Vec<(u16, &'static str, &'static str)> {
    let (heart, more) = marks(liked);
    let marks: Vec<_> = heart
        .map(|heart| (heart, "f"))
        .into_iter()
        .chain([(more, ".")])
        .collect();
    let cells = |text: &str| u16::try_from(width(text)).unwrap_or(u16::MAX);
    let taken: u16 = marks.iter().map(|mark| cells(mark.0) + 1).sum();
    let Some(room) = end.checked_sub(x + taken) else {
        return Vec::new();
    };
    let mut at = x + cells(text).min(room) + 1;
    marks
        .into_iter()
        .map(|(label, key)| {
            let here = at;
            at += cells(label) + 1;
            (here, label, key)
        })
        .collect()
}

impl Spotify {
    /// Whether the song that plays is saved, once that is known.
    pub(super) fn liked(&self) -> Option<bool> {
        let saved = self.report.saved.as_ref();
        saved.and_then(|(uri, saved)| (uri == self.uri()).then_some(*saved))
    }

    /// Saves or follows `uri`, or takes that back. A heart that shows it changes at once.
    pub(super) fn like(&mut self, uri: &str) {
        if self.try_start(&["save", uri]) {
            self.report = Report::update(|report| report.flip_saved(uri));
        }
    }

    /// The song or episode that plays, as a row.
    fn playing_item(&self) -> Option<Found> {
        let now = self.report.playback.as_ref()?;
        let episode = now.uri.starts_with("spotify:episode:");
        Some(Found {
            kind: if episode { "episode" } else { "song" }.to_owned(),
            name: now.title.clone(),
            by: now.artist.clone(),
            uri: now.uri.clone(),
            album: now.album.clone(),
            album_uri: now.album_uri.clone(),
            artist_uri: now.artist_uri.clone(),
            artist_name: now.artist_name.clone(),
            ..Found::default()
        })
    }

    /// Opens the menu of `item`.
    pub(super) fn menu_of(&mut self, item: Found, playlist: String) {
        if !item.uri.starts_with("spotify:") {
            return;
        }
        let playing = self.report.playback.as_ref();
        let playing = playing.filter(|now| now.uri == item.uri);
        self.screen.menu = Some(Menu {
            image: playing.map_or_else(String::new, |now| now.image.clone()),
            item,
            playlist,
            at: 0,
            armed: None,
            cover: false,
        });
    }

    /// Opens the menu, or the large cover, of the song that plays.
    pub(super) fn playing_menu(&mut self, cover: bool) {
        if let Some(item) = self.playing_item() {
            self.menu_of(item, String::new());
            if let Some(menu) = &mut self.screen.menu {
                menu.cover = cover;
            }
        }
    }

    /// What applies to the item, each with what it says.
    fn choices(&self, menu: &Menu) -> Vec<(Act, String)> {
        let item = &menu.item;
        let kind = item.kind.as_str();
        let sounds = matches!(kind, "song" | "episode");
        let follows = matches!(kind, "artist" | "playlist");
        let liked = (item.uri == self.uri()).then(|| self.liked()).flatten();
        let listed =
            self.screen.view == View::List && self.screen.trail.last() == Some(&Source::Liked);
        let like = match (follows, liked.or_else(|| listed.then_some(true))) {
            (true, _) => "Follow or unfollow",
            (false, Some(true)) => "Unlike",
            (false, Some(false)) => "Like",
            (false, None) => "Like or unlike",
        };
        let link = desktop::link(&item.uri).is_some();
        let image = !menu.image.is_empty();
        let library = self.screen.trail.last() == Some(&Source::Library);
        let pin = if pins::is_pinned(&item.uri) {
            "Unpin"
        } else {
            "Pin to the top"
        };
        let choices = if menu.cover {
            vec![
                (Act::CopyImage, "Copy image", image),
                (Act::Copy, "Copy link", link),
                (Act::Browse, "Open in browser", link),
                (Act::Close, "Close", true),
            ]
        } else {
            vec![
                (Act::Play, "Play", true),
                (Act::Pin, pin, kind == "playlist" && library),
                (Act::Like, like, kind != "chapter"),
                (Act::Queue, "Add to queue", sounds),
                (Act::Add, "Add to a playlist", sounds),
                (Act::Album, "Go to album", !item.album_uri.is_empty()),
                (Act::Artist, "Go to artist", !item.artist_uri.is_empty()),
                (Act::Info, "About it", kind == "song" || kind == "artist"),
                (Act::Cover, "Show the cover", image),
                (Act::Open, "Open in Spotify", link),
                (Act::Copy, "Copy link", link),
                (Act::CopyImage, "Copy cover", image),
                (
                    Act::Remove,
                    "Remove from this playlist",
                    sounds && !menu.playlist.is_empty(),
                ),
            ]
        };
        choices
            .into_iter()
            .filter(|choice| choice.2)
            .map(|(act, says, _)| {
                let again = if menu.armed == Some(act) {
                    ": choose again to confirm"
                } else {
                    ""
                };
                (act, format!("{says}{again}"))
            })
            .collect()
    }

    fn act(&mut self, act: Act) {
        let Some(mut menu) = self.screen.menu.take() else {
            return;
        };
        let item = menu.item.clone();
        // Taking out, and unfollowing a playlist, which may be how it is deleted.
        let twice = act == Act::Remove
            || act == Act::Like && matches!(item.kind.as_str(), "artist" | "playlist");
        if twice && menu.armed != Some(act) {
            menu.armed = Some(act);
            self.screen.menu = Some(menu);
            return;
        }
        let link = desktop::link(&item.uri).unwrap_or_default();
        let podcast = item.album_uri.starts_with("spotify:show:");
        match act {
            Act::Play => {
                if matches!(item.kind.as_str(), "song" | "episode") {
                    self.show_picked(&item);
                }
                let context = item.context.unwrap_or_default();
                self.start_playing(&["start", &item.uri, &context, "0"]);
            }
            Act::Like => self.like(&item.uri),
            Act::Pin => self.toggle_pin(&item.uri),
            Act::Queue => {
                self.start(&["queue", &item.uri]);
            }
            Act::Add => self.open_from(Source::AddTo { uri: item.uri }),
            Act::Album if podcast => self.open_from(Source::Podcast {
                uri: item.album_uri,
                name: item.album,
            }),
            Act::Album => self.open_from(Source::Album {
                uri: item.album_uri,
                name: item.album,
            }),
            Act::Artist => self.open_from(Source::Artist {
                uri: item.artist_uri,
                name: item.artist_name,
            }),
            Act::Info => self.open_info(&item.uri),
            Act::Cover => {
                menu.cover = true;
                menu.at = 0;
                self.screen.menu = Some(menu);
            }
            Act::CopyImage => {
                self.start(&["copy-cover", &menu.image]);
            }
            Act::Open => self.opened(desktop::open(&item.uri, self.installed())),
            Act::Browse => {
                self.start(&["open-url", &link]);
            }
            Act::Copy => {
                self.start(&["copy", &link]);
            }
            Act::Remove => {
                self.start(&["remove", &menu.playlist, &item.uri]);
            }
            Act::Close => {}
        }
    }

    fn move_in_menu(&mut self, by: isize) {
        let Some(menu) = &self.screen.menu else {
            return;
        };
        let last = self.choices(menu).len().saturating_sub(1);
        let at = menu.at.saturating_add_signed(by).min(last);
        if let Some(menu) = &mut self.screen.menu {
            menu.at = at;
            menu.armed = None;
        }
    }

    fn choose_in_menu(&mut self, at: usize) {
        let Some(menu) = &self.screen.menu else {
            return;
        };
        if let Some(&(act, _)) = self.choices(menu).get(at) {
            if let Some(menu) = &mut self.screen.menu {
                menu.at = at;
            }
            self.act(act);
        }
    }

    pub(super) fn menu_key(&mut self, key: &str) {
        self.forget_note();
        let at = self.screen.menu.as_ref().map_or(0, |menu| menu.at);
        match key {
            "Esc" | "Backspace" | "." => self.screen.menu = None,
            "Up" | "k" => self.move_in_menu(-1),
            "Down" | "j" => self.move_in_menu(1),
            "Enter" | "Space" | " " => self.choose_in_menu(at),
            _ => {}
        }
    }

    /// The first choice that shows, so that the chosen one does.
    fn menu_top(&self, at: usize) -> usize {
        at.saturating_sub(usize::from(self.body().1.saturating_sub(FROM + 1)))
    }

    pub(super) fn menu_mouse(&mut self, event: &MouseEvent) {
        match event.kind {
            MouseKind::ScrollUp => self.move_in_menu(-1),
            MouseKind::ScrollDown => self.move_in_menu(1),
            MouseKind::Down if over_back(event) => self.screen.menu = None,
            MouseKind::Down => {
                let at = self.screen.menu.as_ref().map_or(0, |menu| menu.at);
                if let Some(row) = event.y.checked_sub(FROM) {
                    self.choose_in_menu(self.menu_top(at) + usize::from(row));
                }
            }
            _ => {}
        }
    }

    pub(super) fn draw_menu(&self, frame: &mut Frame, menu: &Menu) {
        let keys = "esc back · up down choose · enter pick";
        draw_page_header(frame, &menu.item.name, keys);
        let choices = self.choices(menu);
        let room = usize::from(frame.width.saturating_sub(4));
        let shown = choices.iter().enumerate().skip(self.menu_top(menu.at));
        let mut y = FROM;
        for (at, (_, says)) in shown {
            if y >= frame.height {
                break;
            }
            let style = if at == menu.at {
                accent_fill()
            } else {
                Style::plain()
            };
            frame.print_styled(3, y, truncate(says, room), style);
            y += 1;
        }
        let says = self.report.note.as_deref();
        if let Some(says) = says.or(self.report.problem.as_deref()) {
            line(
                frame,
                3,
                frame.height.saturating_sub(1),
                &truncate(says, room),
                Style::plain().dim(),
            );
        }
        if menu.cover && frame.width > cover::COLUMNS + 2 {
            let cover = Cover::load();
            if cover.url == menu.image {
                cover.draw(frame, 3, y + 1, self.shows_pictures);
            }
        }
    }

    /// Whether column `x` is of the button of the selected row, which shows where it is one cell.
    pub(super) fn over_row_menu(&self, x: u16) -> bool {
        x + 2 >= self.body().0 && width(marks(None).1) == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{api::Playback, state::Listing, testing};
    use rexkit_block::RexBlock;

    const TRACK: &str = "spotify:track:t";

    fn pane() -> Spotify {
        let mut pane = testing::pane();
        Report::update(|report| {
            report.playback = Some(Playback {
                title: "So Long".to_owned(),
                artist: "Ann".to_owned(),
                artist_uri: "spotify:artist:a".to_owned(),
                artist_name: "Ann".to_owned(),
                album: "First".to_owned(),
                album_uri: "spotify:album:f".to_owned(),
                uri: TRACK.to_owned(),
                duration_ms: 100_000,
                image: "https://i.scdn.co/image/x".to_owned(),
                ..Playback::default()
            });
            report.saved = Some((TRACK.to_owned(), false));
            report.fetched_at_ms = u64::MAX / 2;
        });
        pane.report = Report::load();
        pane.on_resize(100, 30);
        pane
    }

    fn click_on(pane: &mut Spotify, part: &str) {
        let mut frame = Frame::new(pane.size.0, pane.size.1);
        pane.render(&mut frame);
        let found = frame.ops.iter().find_map(|op| {
            let text: String = op.spans.iter().map(|span| span.text.as_str()).collect();
            let at = text.find(part)?;
            Some((op.x + u16::try_from(width(&text[..at])).ok()?, op.y))
        });
        assert!(found.is_some(), "{part}: {}", testing::screen(pane));
        let (x, y) = found.unwrap_or_default();
        pane.on_mouse(testing::mouse(MouseKind::Down, x, y));
    }

    fn started() -> Vec<String> {
        let words = testing::started().into_iter();
        words.map(|words| words.join(" ")).collect()
    }

    #[test]
    fn each_choice_does_what_it_says() {
        let mut pane = pane();
        testing::program_says(true, "");
        let says = |pane: &Spotify| {
            let menu = pane.screen.menu.as_ref();
            let choices = menu.map_or_else(Vec::new, |menu| pane.choices(menu));
            choices
                .into_iter()
                .map(|choice| choice.1)
                .collect::<Vec<_>>()
        };
        let choose = |pane: &mut Spotify, what: &str| {
            pane.screen.view = View::Player;
            pane.on_key(testing::key("."));
            let at = says(pane).iter().position(|one| one == what);
            assert!(at.is_some(), "{what}: {:?}", says(pane));
            for _ in 0..at.unwrap_or_default() {
                pane.on_key(testing::key("j"));
            }
            pane.on_key(testing::key("Enter"));
        };
        for what in [
            "Play",
            "Like",
            "Add to queue",
            "Copy link",
            "Copy cover",
            "Open in Spotify",
        ] {
            choose(&mut pane, what);
            assert!(pane.screen.menu.is_none(), "{what}");
        }
        for (what, view) in [
            ("Add to a playlist", View::List),
            ("Go to artist", View::List),
            ("About it", View::Info),
        ] {
            choose(&mut pane, what);
            assert_eq!(pane.screen.view, view, "{what}");
        }
        // The cover's own choices, in a short pane that they scroll in.
        choose(&mut pane, "Show the cover");
        pane.on_mouse(testing::mouse(MouseKind::ScrollDown, 3, 5));
        pane.on_mouse(testing::mouse(MouseKind::ScrollUp, 3, 5));
        pane.on_key(testing::key("Up"));
        pane.on_key(testing::key("x"));
        pane.on_resize(100, 5);
        pane.on_key(testing::key("Down"));
        pane.on_key(testing::key("Down"));
        assert!(testing::screen(&pane).contains("Open in browser"));
        click_on(&mut pane, "Open in browser");
        let done = started().join("\n");
        for words in ["start spotify:track:t", "save ", "queue ", "open-url "] {
            assert!(done.contains(words), "{words}: {done}");
        }
        // A show's episode goes to the show, and a playlist is followed only on a second choice.
        pane.on_resize(100, 30);
        let item = |kind: &str, uri: &str| Found {
            kind: kind.to_owned(),
            name: "N".to_owned(),
            uri: uri.to_owned(),
            album_uri: "spotify:show:s".to_owned(),
            ..Found::default()
        };
        pane.menu_of(item("episode", "spotify:episode:e"), String::new());
        click_on(&mut pane, "Go to album");
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Podcast { .. })
        ));
        pane.menu_of(item("playlist", "spotify:playlist:q"), String::new());
        click_on(&mut pane, "Follow or unfollow");
        assert!(pane.screen.menu.is_some());
        click_on(&mut pane, "choose again");
        assert!(started().join("\n").contains("save spotify:playlist:q"));
        pane.menu_of(item("", ""), String::new());
        assert!(pane.screen.menu.is_none());
    }

    #[test]
    fn a_heart_fills_at_once_and_repeats_are_ignored() {
        let mut pane = pane();
        click_on(&mut pane, "♡");
        assert_eq!(pane.liked(), Some(true));
        click_on(&mut pane, "♥");
        assert_eq!(pane.liked(), Some(true));
        assert_eq!(started(), [format!("save {TRACK}")]);
        // And empties again where Spotify says no.
        testing::login();
        testing::reply(500, "");
        assert!(crate::background::run(&["save", TRACK]));
        assert_eq!(Report::load().saved, Some((TRACK.to_owned(), false)));
    }

    #[test]
    fn the_menu_offers_what_applies_and_closes_to_where_it_was() {
        let mut pane = pane();
        click_on(&mut pane, "⋯");
        let shown = testing::screen(&pane);
        assert!(
            shown.contains("Like") && shown.contains("Go to album"),
            "{shown}"
        );
        assert!(!shown.contains("Remove from"));
        click_on(&mut pane, "Copy link");
        click_on(&mut pane, "⋯");
        pane.on_key(testing::key("Esc"));
        assert_eq!(pane.screen.view, View::Player);
        assert!(pane.screen.menu.is_none());
        pane.on_key(testing::key("."));
        click_on(&mut pane, "Go to album");
        assert_eq!(pane.screen.view, View::List);
        assert!(started()
            .iter()
            .any(|words| words == "copy https://open.spotify.com/track/t"));
        click_on(&mut pane, "‹ back");
        assert_eq!(pane.screen.view, View::Player);
    }

    #[test]
    fn the_cover_opens_large_and_can_be_copied() {
        let mut pane = pane();
        // Left of the player is the cover.
        pane.on_mouse(testing::mouse(MouseKind::Down, 10, 8));
        assert!(testing::screen(&pane).contains("Copy image"));
        click_on(&mut pane, "Copy image");
        assert_eq!(started(), ["copy-cover https://i.scdn.co/image/x"]);
        pane.on_key(testing::key("."));
        click_on(&mut pane, "Show the cover");
        click_on(&mut pane, "Close");
        assert!(pane.screen.menu.is_none());
    }

    #[test]
    fn the_row_of_a_playlist_can_be_taken_out_after_a_second_choice() {
        let mut pane = pane();
        pane.open(Source::Playlist {
            uri: "spotify:playlist:p".to_owned(),
            name: "P".to_owned(),
        });
        Listing::update(|listing| {
            listing.loading = false;
            listing.rows = vec![Found {
                kind: "song".to_owned(),
                name: "One".to_owned(),
                uri: "spotify:track:1".to_owned(),
                album: "Second".to_owned(),
                album_uri: "spotify:album:s".to_owned(),
                ..Found::default()
            }];
        });
        click_on(&mut pane, "⋯");
        click_on(&mut pane, "Remove from this playlist");
        assert!(!started().iter().any(|words| words.starts_with("remove")));
        click_on(&mut pane, "choose again");
        assert!(started()
            .iter()
            .any(|words| words == "remove spotify:playlist:p spotify:track:1"));
        // By key, and by the right button. The album under the title opens it.
        pane.on_key(testing::key("."));
        assert!(pane.screen.menu.is_some());
        pane.on_key(testing::key("Esc"));
        // The first row, under the header of the playlist.
        let mut right = testing::mouse(MouseKind::Down, 10, pane.rows_from());
        right.button = Some("right".to_owned());
        pane.on_mouse(right);
        assert!(pane.screen.menu.is_some(), "{}", testing::screen(&pane));
        pane.on_key(testing::key("Esc"));
        click_on(&mut pane, "Second");
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Album { .. })
        ));
        click_on(&mut pane, "‹ back");
        assert!(matches!(
            pane.screen.trail.last(),
            Some(Source::Playlist { .. })
        ));
    }
}
