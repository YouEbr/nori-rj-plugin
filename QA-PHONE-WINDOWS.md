# Radio Javan plugin — device test sheet before 1.0

Tests for the two real devices (your phone, your Windows PC). Everything here has already passed on
the Android emulator and on Windows with **0.1.0-rc.36**, so a failure below is new information — the
screen you saw and what you tapped are what I need.

Account state is not required for any test, but it is easier to read results if your My Music starts
small (a couple of saved albums, no more than a few hundred songs).

## Install the build under test

- Phone and Windows: in nori, **Settings › Plugins › Radio Javan**, update to **0.1.0-rc.36**
  (Android shows an *Update* row, then a **Version 0.1.0-rc.36** page with an **Install** button in the
  bottom-right — the update only lands after that second tap). Then **fully restart nori**.
- Package to check against: SHA256 `72b79534ed74f76baebd251bde56bcb799c5e691ebfc185194c0a5cf8cb94260`,
  release `v0.1.0-rc.36`.

## A. Phone (Android) — albums and My Music

| # | do this | expected |
|---|---|---|
| A1 | Open an album you have *not* saved, tap its heart | it fills; **Library › Albums** lists the album (may need one restart) |
| A2 | Open **Library › Songs** | **none** of that album's songs appear there — an album is one album |
| A3 | Wait a moment, then open **Favorites** in the same session | the album may show as a card there (this is nori's session overlay — known, not a save) |
| A4 | Restart nori, open **Favorites** again | **no album rows** in Favorites; **Library › Albums** still lists the album |
| A5 | Long-press the album card in **Library › Albums** | the menu ends with **RJ My Music: +/-** |
| A6 | Choose **RJ My Music: +/-** | the album is removed from Radio Javan and **Favorites stays empty of albums in that same session** |
| A7 | Long-press it again, choose **RJ My Music: +/-** | the album is saved again; Library › Songs still has none of its songs |
| A8 | Heart the album off | the album leaves Library › Albums; nothing new appears in Library › Songs |

## B. Phone — the rest of the basics

| # | do this | expected |
|---|---|---|
| B1 | Search a singer, then an album name and a playlist name | results in All / Songs / Albums / Artists / Playlists |
| B2 | Play a song, then an album, then a podcast episode | all start; the queue shows what is next |
| B3 | Tap a song's heart | it lands in Favorites and is a Radio Javan *like* (visible on Radio Javan's own site/app) |
| B4 | Artist page → heart (follow) | artist appears in **Library › Artists** and survives a restart |
| B5 | Playlist page → heart (follow) | playlist appears in **Library › Playlists** |
| B6 | Song menu → **RJ My Music: +/-**, then **Library › Songs** | the song appears in / leaves Library › Songs |
| B7 | Song menu → **Download** | the file downloads and plays offline (airplane mode) |
| B8 | Podcast show page → play an episode; open an episode from 30+ episodes | playback and the full episode list both work |

## C. Windows desktop — same features, different UI

| # | do this | expected |
|---|---|---|
| C1 | Album page → the Radio Javan-marked button next to **Play** | album saved; **mp3 / Songs count does not grow** by the album's tracks |
| C2 | Right-click an album card in **Library › Albums** | menu ends with **RJ My Music: +/-**; choosing it saves/removes the album |
| C3 | **Library › Albums** | every album saved on the account, each listed once |
| C4 | **Library › Songs** | no songs that only came from an album save |
| C5 | Restart nori → **Favorites** | Artists and Playlists; **no Albums section** |
| C6 | Search, artist page, playlist page, podcast page | all load; playback starts |
| C7 | Song menu → **RJ My Music: +/-** | the song is saved/removed; **Settings › Plugins** log shows a `RJ My Music: 1 item(s)` line |

## D. Guest / anonymous profile (phone or Windows)

Made in **Profiles › Add profile › Radio Javan**, leaving **both** boxes empty and tapping **Add**
twice (the first tap only shows the hint).

| # | do this | expected |
|---|---|---|
| D1 | Home, search, artist page, album page, playlist page | all load with real Radio Javan content |
| D2 | Play a song | it streams |
| D3 | Download a song | it downloads and plays offline |
| D4 | Heart an album or a song | it is kept **on this device only** — nothing is written to Radio Javan; it shows in that profile's Favorites |
| D5 | Long-press (or right-click) → **RJ My Music: +/-** | nothing happens on purpose: there is no account to save to |
| D6 | **Library** | no **Albums** tab (that tab is the account's saved albums) |
| D7 | Sign that profile in afterwards | your Radio Javan account gains **nothing** from D4 — guest favorites are never synced |

## E. Known and accepted (do not file as bugs)

- A just-heart-tapped album shows in Favorites **until the app restarts**; steady state is correct.
- The **RJ My Music: +/-** label cannot change to a "remove" wording or a different icon — nori
  resolves menu labels and glyphs without asking the plugin.
- Guest profiles are still offered the **RJ My Music** menu line; the plugin declines it and records
  the reason in the log.
- Old leftovers: device favorites sealed by earlier release candidates can sit in Favorites with no
  way to un-favorite them from the Favorites screen.

## F. Sign-off list for 1.0

Ready to tag **v1.0.0** when these are confirmed:

- [ ] A1–A8 on the phone with rc.36 or newer
- [ ] B1–B8 on the phone
- [ ] C1–C7 on Windows
- [ ] D1–D7 on either device
- [ ] nothing new in "the rest of the app" that a release candidate broke (Jam, Equalizer, Car
      Android Auto output, backup/restore) — not plugin-owned, only note anything that looks plugin-related

Write results as `A2 fail: <what you saw>` and I will start from there.
