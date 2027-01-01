# radio-javan-provider

## ADDED Requirements

### Requirement: Radio Javan profile setup

The system SHALL let a user add a Radio Javan profile by supplying their Radio Javan
email and password, stored as a profile alongside existing server and local profiles.
Entering a Radio Javan address with credentials SHALL select the Radio Javan logic; entering
a local server address SHALL keep the existing Nori logic unchanged.

#### Scenario: Add an RJ profile

- **WHEN** the user adds a new profile of the Radio Javan kind and enters valid credentials
- **THEN** the profile is saved, sign-in succeeds, and the profile becomes active

#### Scenario: Invalid credentials

- **WHEN** the user submits a profile whose credentials the RJ API rejects
- **THEN** the profile reports the sign-in failure and is not marked signed in

#### Scenario: Coexistence with a local server

- **WHEN** an RJ profile and a Navidrome/Subsonic profile exist on the same device
- **THEN** each profile browses, plays and favorites through its own source, and removing or
  editing one does not affect the other

### Requirement: Catalog browsing and search

The system SHALL expose Radio Javan catalog reads through the same provider APIs clients use
for other sources: home/trending content, search across songs, albums, artists, playlists and
podcasts, album pages, artist pages (albums and songs), playlist pages and podcast show pages.

#### Scenario: Browse trending

- **WHEN** the user opens the Radio Javan source's home feed
- **THEN** trending and featured items render as normal pages with covers, titles and artists

#### Scenario: Search

- **WHEN** the user searches for an artist, song, album, playlist or podcast
- **THEN** matching items are returned as pages openable through the normal item flows

#### Scenario: Album lookup by slug

- **WHEN** the user opens an album identified by its RJ slug
- **THEN** the system resolves it (search → match → album detail) and lists its tracks in order

#### Scenario: Album pages open by any track id

- **WHEN** the user opens an album from any of its tracks' ids
- **THEN** the album page lists the album's tracks with the album's name and artist,
  and one record per album survives in lists (dedupe by name and artist, not track id)

#### Scenario: Lists page beyond the first twenty

- **WHEN** the user opens a Radio Javan list that holds more than twenty items
  (a home shelf, an album list, a song list)
- **THEN** the system walks the source's pages and returns items past the first page
  (home shelves carry up to sixty; album and song list reads honor count and offset)

#### Scenario: Library All offers an albums shelf

- **WHEN** the user opens Library's All page on a Radio Javan profile
- **THEN** the page aggregates shelves for songs, favorites, albums, artists and playlists as the
  profile's rules offer them (albums included), not only playlists

#### Scenario: Saved albums stay out of Favorites

- **WHEN** an album is saved in RJ My Music
- **THEN** it appears in Library → Albums but not in Favorites, because RJ albums have no separate
  Like/Follow state; the album detail heart still toggles the explicit My Music save

#### Scenario: Search carries podcast shows

- **WHEN** the user searches for a show or a DJ whose content lives in podcasts
- **THEN** the results include one playlist entry per unique show (owner the DJ), grouped
  from the search's podcast and show entries, plus songs from the search and from the
  matching artist's mixes

### Requirement: Playback

The system SHALL resolve a Radio Javan song's stream address with priority
mp3-256, then aac-256, then aac-128, and SHALL play it through the shared engine and queue
with the same rules as other sources (item keys carry the source; only the next queued song
may be prefetched).

#### Scenario: Play a song

- **WHEN** the user plays an RJ song
- **THEN** the stream opens from the highest-quality available link and the queue advances normally

#### Scenario: Quality fallback

- **WHEN** the preferred link is unavailable for a song
- **THEN** the next lower quality link is used and playback continues

#### Scenario: Episode playback resolves in its own namespace

- **WHEN** the user plays a podcast episode
- **THEN** its record id carries the episode prefix over the numeric id, the stream resolves
  through the podcast endpoint (song and podcast ids collide numerically at the source), and
  the episode plays attributed to the DJ

### Requirement: Account actions on a free account

The system SHALL support, on a free RJ account: liking/unliking songs, following/unfollowing
artists, users and playlists, listing liked songs, and creating, renaming, deleting and
editing playlists (including adding and removing songs).

#### Scenario: Like a song

- **WHEN** the user likes an RJ song
- **THEN** the like is sent to the account, the mark shows immediately, and the change survives
  a page refresh

#### Scenario: Favorites kept on the device when the account will not take them

- **WHEN** the user stars a song and the account's like write does not land (the source answers
  failure)
- **THEN** the star still succeeds: the favorite is kept on this device and the Favorites tab
  shows it, while the account vote stays best-effort

#### Scenario: Follow an artist

- **WHEN** the user follows an RJ artist
- **THEN** the follow is stored on the account and reflected in the artist page and library

#### Scenario: Follow a show

- **WHEN** the user follows or unfollows an RJ show
- **THEN** the write uses `podcast_follow?show=<permlink>` / `podcast_unfollow?show=<permlink>`
  and the account's `podcasts_followed_list` is reflected as starred show playlists in Library
  Playlists and Favorites, separately from liked podcast episodes

#### Scenario: Add or remove a song or episode from My Music

- **WHEN** the user chooses the song/episode menu's **RJ My Music: +/-** action
- **THEN** the plugin toggles RJ's explicit library save with `library_add_items` /
  `library_remove_items`, using the numeric RJ id and `mp3` or `podcast` item type as appropriate,
  independently of the song's heart/Favorite state, and invalidates Nori's cached library page

#### Scenario: Playlist management

- **WHEN** the user creates a playlist, adds an RJ song to it and later removes it
- **THEN** each change is applied to the account and reflected in playlist pages

### Requirement: Downloads

The system SHALL allow downloading RJ tracks when the profile's rules permit it, using the
shared download pipeline. Saved file names SHALL be human-readable: the song identity
contributes an artist-title slug behind its numeric id. Folder organization is out of scope:
the plugin realm cannot move files, and the client SHALL keep flat composite-id names.

#### Scenario: Download a track

- **WHEN** the user downloads an RJ song with downloads enabled
- **THEN** the file is saved with its media quality and appears in the Downloads page

#### Scenario: Readable download names

- **WHEN** a downloaded RJ song is saved
- **THEN** its file name carries the artist-title slug behind the numeric RJ id,
  distinct from other songs

#### Scenario: Flat readable names

- **WHEN** the client saves an RJ download
- **THEN** the file keeps its flat readable composite-id name; folder organization is not
  performed, being outside the plugin realm

### Requirement: Podcasts

The system SHALL list episodes of an RJ podcast show and play them, attributing episodes to the
DJ (the `podcast_artist` field from raw episode JSON) rather than the show name.

#### Scenario: Play a podcast episode

- **WHEN** the user plays an episode from a show page
- **THEN** the episode plays and is attributed to the DJ's name

#### Scenario: Rolling landing-card window

- **WHEN** a show is presented from RJ's rolling browse window
- **THEN** the system lists what the API returns and leaves the full count unknown rather than
  claiming the partial window is complete

#### Scenario: Resolved show metadata

- **WHEN** a show is resolved through `podcast_show`
- **THEN** the system lists the resolved episodes newest first and supplies their full count and
  total duration before Nori's progressive initial page

#### Scenario: Show pages list episodes newest first

- **WHEN** the user opens a podcast show
- **THEN** its episodes are listed newest first (the show page's window unioned with the search
  endpoint's window, deduped, capped at the rolling window), each episode a readable song record
  attributed to the DJ, and playing the show plays its newest episode

### Requirement: Sign-in lifecycle

The system SHALL persist the RJ session for the profile, remind the user to sign in when the
session ends, and sign out cleanly, clearing the session without touching other profiles.

#### Scenario: Session expiry

- **WHEN** the stored RJ session expires
- **THEN** the client reminds the user to sign in and re-signing-in restores the profile

#### Scenario: Sign out

- **WHEN** the user signs out of the RJ profile
- **THEN** the session is cleared, cached account pages are dropped, and other profiles remain

### Requirement: Plugin installation and distribution

The system SHALL deliver the Radio Javan source as a Nori plugin that a user can install from a
file or folder, or add as a repository by URL with a static index, without depending on the
upstream Nori plugin catalog being accepted. The plugin manifest SHALL declare its network
hosts and permissions before any plugin code runs, and updates SHALL keep the signing key
pinned at first installation.

#### Scenario: Install from file

- **WHEN** the user installs the Radio Javan plugin package from a file or folder
- **THEN** the manifest's declared permissions are shown before installation and the plugin
  becomes available as a source

#### Scenario: Add a plugin repository by URL

- **WHEN** the user adds the self-hosted plugin repository URL to the app
- **THEN** "Get plugins" lists the Radio Javan plugin and the user can install and update it

#### Scenario: Upstream catalog not involved

- **WHEN** the upstream `nori-plugins` catalog does not list the Radio Javan plugin
- **THEN** the plugin still installs and updates from the file, folder or self-hosted index

#### Scenario: Signed updates

- **WHEN** a plugin update is installed after the first signed installation
- **THEN** the update is accepted only when it is signed with the pinned author key