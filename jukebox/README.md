# Jukebox

Jukebox is a Spotify client for [Rex](https://www.superlogical.com/rex): a block that plays, searches and manages your music from a terminal pane.

**Jukebox is not meant to replace Spotify.** It is a terminal-focused alternative. It is not made or endorsed by Spotify. All music, podcasts, audiobooks, covers and information about them come from Spotify.

It plays no sound itself. A device does, such as the Spotify app, a tab with [the web player](https://open.spotify.com), a phone, a speaker, or Spotify Soloist on this computer.

## Requirements

- Spotify Premium.
- Your own Spotify developer app (below).
- Rex 1.1.0-preview.4 or later, on macOS, Linux or Windows.
- Rust 1.88 or later, to build. On Linux also the OpenSSL development files and `pkg-config`.

## Set up

Create the Spotify app:

1. In [Spotify's dashboard](https://developer.spotify.com/dashboard), create an app for the **Web API**.
2. Add the redirect URI `http://127.0.0.1:8888/callback`, exactly so.
3. Copy its **Client ID**. Jukebox doesn't use the client secret.

Then, from the top of this repository. The commands are the same on macOS, Linux and Windows:

```bash
cargo install --path jukebox
rexkit-jukebox login CLIENT_ID
rexkit-jukebox install
rex config reload
rex block new dev.rexkit.jukebox
```

`login` opens your browser and waits up to 5 minutes for the answer, on port 8888.

### Update

Get the new code, then:

```bash
cargo install --path jukebox
rexkit-jukebox install
rex config reload
```

Run `rexkit-jukebox install` after every update, because it writes the block's files for Rex. If you logged in before Jukebox could upload playlist covers, also run `rexkit-jukebox login CLIENT_ID` again.

## Keys

`?` shows the keys in the block.

Tabs on top lead to what is playing (Now), search, your library and the queue. Click one, or press its key.

### Player

| Key | What it does |
| --- | --- |
| `space` | Play or pause |
| `n`, `p` | Next, previous |
| left, right | Seek 10 seconds, or 15 in episodes and chapters |
| up, down, `+`, `-` | Volume, on devices that allow it |
| `s`, `x` | Shuffle, repeat |
| `/` | Search |
| `b` | Your library |
| `q` | The queue: what plays next |
| `d` | Devices: choose where it plays |
| `a`, `t` | Album, first artist of the song |
| `f` | Save the song, or remove it from your library |
| `i` | Add the song to a playlist |
| `o` | Open in the Spotify app, or on the web |
| `y` | Copy the link |
| `z` | Sleep timer: off, 15, 30, 45, 60 minutes |
| `l` | Lyrics, over any screen |
| `h` | History |
| `u` | Back to the playlist, album or Liked Songs that plays, at the song playing or last picked (also `‹ Back to …` above the queue) |
| `,` | Settings |
| `g`, `w` | About the song, about the artist |
| `r` | Refresh |

You can also click the buttons (lyrics among them), shuffle and repeat, the progress bar and the device's name. On the progress bar, here and in the bar, you can also drag: the song moves once, where you let go.

On the volume slider, `♪ ━━━━━●─────  60%`, click or drag to set the volume and turn the wheel over it to step by 5%, as the keys do. A narrow pane shows only the number, and a device without a volume shows neither.

### Lists

| Key | What it does |
| --- | --- |
| `enter` | Play a song, or open a playlist, album, artist and so on |
| `esc` | Go back |
| up, down, `j`, `k`, PgUp, PgDn, Home, End | Move |
| `p` | Play the row |
| `e` | Add the song or episode to the queue |
| `f` | Save or remove. For an artist or playlist, follow or unfollow (press twice). Unfollowing your own playlist deletes it |
| `i` | Add the song or episode to a playlist |
| `a`, `t` | Album, first artist of the row |
| `o`, `y` | Open in Spotify, copy the link |
| `s`, `S` | Sort by title, artist, time or year; reverse |
| `v` | Filter: `enter` keeps it, `esc` clears it |
| `/` | New search |
| tab, left, right | Type of search result |
| `c`, `m` | In your library: new playlist, edit playlist. `m` also edits the open playlist |
| `x` | In a playlist: remove the song (press twice). Every copy of it goes |
| `[`, `]` | In a playlist: move the song up or down, when it isn't sorted or filtered |
| `z` | Sleep timer |

`space`, `n` and the other playback keys work in the player, not in lists. Go back with `esc` to use them.

Pressing the same again while it is under way, or within two seconds, does nothing: a burst of clicks starts a song once. A different song picked meanwhile wins.

While something plays or is paused, a bar at the bottom of every view shows it: on the left the cover, title (with `♥` when saved), artist and, for Soloist, the quality; in the middle shuffle, previous, play or pause, next and repeat over the progress bar; on the right lyrics, queue, devices and the volume slider. All of it can be clicked. A narrower pane drops the words on the right first, then shuffle and repeat. The row that plays is marked `▸`. In a pane narrower than 60 columns or shorter than 14 rows the bar is one row, and one shorter than 8 rows has none. `? help` and `, settings` are beside the tabs (`?` and `,` where there is less room).

Unfollowing a playlist of your own is how Spotify deletes it.

## Features

- Search for songs, albums, artists, playlists, podcasts, episodes and audiobooks.
- A History tab (`h`): the songs played last, as Spotify keeps them, which leaves out those skipped early and shows each once.
- Your library: liked songs, saved albums, followed artists, recently played, top songs and artists, saved episodes, podcasts, audiobooks and playlists. More rows load as you reach the bottom. Sort and filter cover up to the first 500.
- Playlists: make one (private), add, remove and move songs, and change the name, description, public or private, and cover.
- The queue, and a choice of device. A tall player also lists the songs around the one that plays (`▸`): those of the playlist, album or Liked Songs, in its own order and numbered. Scroll with the wheel or `j` and `k`; it returns when the song changes. Click a song to play it, or the heading to open the queue. A line marks where the list ends, when its last song shows. With shuffle on, the songs before stay in the list's order under "Earlier in …", and what follows is the queue, under "Up next · shuffled"; without a playlist or album, only the queue shows. A song picked from the queue, there or in its list, plays at once: within the playlist or album if that has it, and else followed by the songs listed after it.
- A song from a playlist or album plays within it, and a liked one within Liked Songs. Recently played, top songs, and episodes go on with the next 50 of their list.
- Episodes go on from where you left them.
- A sleep timer that pauses the music.

In the edit form, `tab`, up and down move between fields, `space` changes public or private, `enter` saves and `esc` cancels. A cover is the full path of a JPEG file (`~` and quotes are fine), up to 192 KB. A description can't be emptied here. Opened from your library, the form doesn't know the description or who sees the playlist, and keeps them unless you set them.

## Actions

`♥`/`♡` after the title of the song likes it or takes that back. `⋯` (there, on the selected row, the key `.` or the right button) opens a menu of what can be done: play, like or follow, add to the queue or a playlist, go to the album or artist, open in Spotify, copy the link or the cover, or take it out of the playlist. A click on the album's name opens it, and one on the cover shows it large, to copy or open.

## Long lists

The screens of the tabs (Now, Search, Library, Queue, History) have the tabs on top. Every other screen, such as an album, a playlist, Devices, the settings or the help, has `‹ back` at the top left, its title beside it and its keys below; `esc` does the same.

Lists load 50 rows at a time as you scroll, and so does the playlist under the player (up to 500 rows past what plays). Spotify only tells the next few of the queue, so with shuffle off the queue list goes on with the playlist or album that plays, under a line that says those are not queued. How far back the history goes is up to Spotify.

## Explicit songs

"Hide explicit songs" in the settings (off at first) leaves explicit songs and episodes out of every list, and skips one that Spotify starts by itself, pausing after several in a row. It only works while Jukebox is open, and a second or two may be heard, up to ten if the song was started elsewhere. Spotify's own explicit filter, in its app, is the reliable block.

## About a song or an artist

Click the title or an artist's name, in the player or in the bar, or press `g` and `w`. `‹ back` or `esc` goes back to exactly where you were, `tab` picks a link, `enter` follows it, `y` copies its address, `o` opens the page in the Spotify app and `a` the article. Web addresses open in the browser, through `rex open` where it works.

A song has its credits, album, release date, track number, length and whether it is explicit. An artist has a photo, type, origin, years, members, genres, a biography and a link to the full one on Spotify. What can't be told says so.

Spotify has no credits or biography. With MusicBrainz and Wikipedia turned on in the settings, opening a page asks them, and only then:

- [MusicBrainz](https://musicbrainz.org): for a song, its ISRC, and if that finds nothing its title and first artist; for an artist, the address of their Spotify page. One request at a time and at most one a second; while it is busy the page says so and asks again (`r` or `retry` later).
- [Wikidata](https://www.wikidata.org) and [Wikipedia](https://en.wikipedia.org) (text under CC BY-SA): the entry and English article that MusicBrainz links to, never one found by name.

They get the name and version of this app, and nothing about you or your account. The last 30 pages are kept in `info.json`.

## Settings

Press `,`, or click `, settings` beside the tabs or the title of the help. Up and down choose, `enter` or left and right change, `esc` goes back. A change applies at once.

- **Outside Spotify**: MusicBrainz, Wikipedia and lyrics, each off until you turn it on, and each saying what it sends. While one is off, nothing is sent to it.
- **Looks**: accent color (presets, or six hex digits), high contrast (no dim text), plain ASCII symbols, words on the transport buttons, compact rows without covers, pictures.
- **Playing**: volume step, Spotify app or Soloist, Soloist loudness, sleep timer.
- **Restore defaults** takes two presses. It doesn't log out.

They are kept in `settings.json`, which `pictures`, `lyrics`, `player` and `normalize` also write. Where Soloist is stays apart. Font size and screen readers are up to your terminal. Soloist has no setting for audio quality: choose it in a Spotify app, under the device's quality settings ([how](https://support.spotify.com/us/article/lossless-audio-quality/)). The player shows the quality that Soloist reports.

## Covers

In a pane 80 columns or wider, the cover is beside the player. In a pane 60 columns or wider, the bar under a list has a small one, and where there is room for several, each row of a list and of "Up next" is two lines beside its cover: the title, then the artist, album and year. Shorter and narrower panes keep rows of one line, without covers.

Small covers are Spotify's smallest pictures, downloaded only for the rows on screen. The newest 200 are kept in `thumbs` in the folder below. Until one arrives, a dim square holds its place. Rows without a picture of Spotify's own, such as playlists with a mosaic of covers, keep the square.

- It can be Spotify's own picture. This is **experimental**: Rex's Lua has no public way to show pictures, so `install` adds [RexKit](https://github.com/ZBGC/rexkit)'s Lua kit for it.
- **macOS and Linux** need Perl for that. **Windows** needs a `rexkit` program that has picture support; released versions up to 0.2.11 don't yet.
- Where it isn't possible, the cover is drawn with colored characters. `rexkit-jukebox pictures off` draws it that way; `pictures on` goes back.

## Play on this computer with Soloist

[Spotify Soloist](https://developer.spotify.com/personal/documentation/soloist) is Spotify's own player without a window, for Linux, Apple Silicon Macs and x86_64 Windows. Download it, save your Soloist key with its `setup-api-key` command, and tell Jukebox where it is:

```bash
rexkit-jukebox soloist PATH_TO_SOLOIST
rexkit-jukebox player soloist
```

Or choose it for one pane: `rex block new dev.rexkit.jukebox '{"player":"soloist"}'`. `rexkit-jukebox player app` goes back.

With Soloist chosen, playing starts it if it isn't running, and plays on this computer, as a device named Rex. The first time, you may have to pick Rex once in a Spotify app. A Soloist that Jukebox started is stopped after 10 minutes without music.

`rexkit-jukebox normalize off|quiet|normal|loud|auto` sets its volume normalization, from the next time Jukebox starts it.

## Lyrics

`l`, or `lyrics` in the player and the bar, opens and closes the lyrics on every screen. They take room of their own, and the bar stays. `esc` or their `‹ back` closes them; the wheel over them scrolls words that have no times.

"Shown as" in the settings chooses between:

- **side panel** (at first): at the right, while you go on browsing. A pane narrower than the panel and 44 columns more shows them full.
- **full**: everything above the bar. Up, down, PgUp and PgDn scroll, `space` plays or pauses.
- **bottom strip**: a few lines above the bar.

The settings also have large half-block letters (only for plain Latin letters, digits and punctuation; other lines stay normal), bold, italic where your terminal shows it, alignment, line spacing, the lines of the strip, the width of the panel, the colors of the current line, the other lines and the background, and opacity. The font is Rex's own, and nothing shows through: opacity only fades the colors toward the background, or toward black where none is chosen. With "Plain symbols" on, letters are not enlarged.

Lyrics are off. They come from [LRCLIB](https://lrclib.net), not from Spotify, and LRCLIB gets the title, artist, album and length of each song whose lyrics you look at. **Spotify's [Developer Policy](https://developer.spotify.com/personal/documentation/policy) (III.5) doesn't allow lyrics from another service, so Spotify may end your app's access.** To turn them on anyway: the settings, or `rexkit-jukebox lyrics on`.

## Not possible

Spotify doesn't offer these to third-party apps, so Jukebox doesn't have them:

- DJ, and AI or prompted playlists.
- The home feed, made-for-you mixes, daylist, radio and Jam.
- Friend activity and playlist folders.
- The autoplay switch, smart shuffle, crossfade, equalizer and playback speed.
- Video and canvas.
- Offline listening.
- Spotify's own lyrics.

## How often it asks Spotify

While a pane is open, it asks what is playing every 10 seconds or at the end of the song, every 30 seconds when paused, and every minute when there is nothing. While Soloist plays on this computer, a background process listens to Soloist instead. For that, Jukebox starts Soloist with a local socket that has no password and is reachable from this computer only.

## What it saves

Login tokens are in `tokens.json`, in `%APPDATA%\rexkit-jukebox` on Windows and `~/.config/rexkit-jukebox` elsewhere. Settings and the last thing shown are kept there too. Anyone who can read the tokens can control your playback. `rexkit-jukebox logout` deletes the login and what was saved about your account; settings stay. Spotify ends a login after 6 months; then log in again.
