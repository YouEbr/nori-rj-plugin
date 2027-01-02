//! The Radio Javan HTTP client: session cookies and every endpoint the app
//! uses. Behavior ported from `xHossein/radiojavanapi` (MIT) and proven by
//! the user's `rj_download.py`; the Python is not vendored.

use nori_plugin_sdk::http::{fetch, Header, Method, Request};
use nori_plugin_sdk::log;
use nori_plugin_sdk::types::{Error, ErrorKind};
use serde_json::{json, Value};

/// The web app's API realm: its session endpoints authenticate only there,
/// with its session cookie (verified by watching its own requests and by
/// replaying them from plain HTTP/1.1 clients).
pub const BASE: &str = "https://play.radiojavan.com/api/p/";

/// The static client key Radio Javan's own web app sends; not a secret.
pub const API_KEY: &str = "40e87948bd4ef75efe61205ac5f468a9fd2b970511acf58c49706ecb984f1d67";

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.6723.118 Safari/537.36";
const RJ_USER_AGENT: &str = "Radio Javan/5.3.0 (Web) com.radioJavan.rj.web";

/// Percent-encode a query value: unreserved characters kept, everything else
/// (spaces, '+', Persian text) encoded over UTF-8 bytes.
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A tiny range request confirming a media url serves audio, as `_url_alive`
/// in `rj_download.py`: 200 or 206 means the file is there. Used to pick a
/// live premium-wall candidate before handing it to the player.
pub fn url_alive(url: &str) -> bool {
    let req = Request {
        method: Method::Get,
        url: url.to_string(),
        headers: vec![Header {
            name: "Range".into(),
            value: "bytes=0-7".into(),
        }],
        body: None,
        timeout_ms: Some(15_000),
    };
    let alive = match fetch(&req) {
        Ok(r) => {
            let ok = r.status == 200 || r.status == 206;
            log::write(
                log::Level::Info,
                &format!(
                    "url_alive {url} -> HTTP {} ({})",
                    r.status,
                    if ok { "alive" } else { "dead" }
                ),
            );
            ok
        }
        Err(e) => {
            log::write(
                log::Level::Info,
                &format!("url_alive {url} -> ERR {:?} ({})", e.kind, e.detail),
            );
            false
        }
    };
    alive
}

/// One RJ session: the cookie set by `app_config` and renewed by `login`.
/// The host has no cookie jar, so `Set-Cookie` values are kept here and sent
/// back as a `Cookie` header.
#[derive(Clone, Default)]
pub struct RjClient {
    cookie: Option<String>,
}

impl RjClient {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub fn signed(&self) -> bool {
        self.cookie.is_some()
    }

    fn base_headers(&self) -> Vec<Header> {
        let mut h = vec![
            Header {
                name: "Accept".into(),
                value: "application/json, text/plain, */*".into(),
            },
            Header {
                name: "Accept-Language".into(),
                value: "en-US".into(),
            },
            Header {
                name: "x-rj-user-agent".into(),
                value: RJ_USER_AGENT.into(),
            },
            Header {
                name: "User-Agent".into(),
                value: USER_AGENT.into(),
            },
            // The web app's static client key and proxy marker, seen on its
            // own authenticated requests; harmless on the public ones.
            Header {
                name: "x-api-key".into(),
                value: API_KEY.into(),
            },
            Header {
                name: "x-rj-proxy-client".into(),
                value: "client".into(),
            },
        ];
        if let Some(c) = &self.cookie {
            h.push(Header {
                name: "Cookie".into(),
                value: c.clone(),
            });
        }
        h
    }

    /// Merge `Set-Cookie` values into the session, replacing same-named ones.
    fn take_cookies(&mut self, headers: &[Header]) {
        let mut jar: Vec<String> = self
            .cookie
            .as_ref()
            .map(|c| {
                c.split(';')
                    .map(|p| p.trim().to_string())
                    .filter(|p| !p.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        for h in headers {
            if !h.name.eq_ignore_ascii_case("set-cookie") {
                continue;
            }
            let pair = h.value.split(';').next().unwrap_or("").trim().to_string();
            if pair.is_empty() {
                continue;
            }
            let name = pair.split('=').next().unwrap_or("").trim().to_string();
            jar.retain(|p| p.split('=').next().unwrap_or("").trim() != name);
            jar.push(pair);
        }
        if !jar.is_empty() {
            self.cookie = Some(jar.join("; "));
        }
    }

    /// One request, its answer parsed as JSON. `need_login` marks endpoints
    /// where an empty `{}` answer means the session expired (RJ sends no auth
    /// error for a dead session).
    fn call(
        &mut self,
        method: Method,
        endpoint: &str,
        query: &[(String, String)],
        body: Option<Value>,
        need_login: bool,
    ) -> Result<Value, Error> {
        let mut url = String::from(BASE) + endpoint;
        if !query.is_empty() {
            let q: Vec<String> = query
                .iter()
                .map(|(k, v)| format!("{}={}", k, enc(v)))
                .collect();
            url.push('?');
            url.push_str(&q.join("&"));
        }
        let mut headers = self.base_headers();
        // RJ parses JSON bodies only when told so: without Content-Type the
        // login endpoint answers success:false even with valid credentials.
        if body.is_some() {
            headers.push(Header {
                name: "Content-Type".into(),
                value: "application/json".into(),
            });
        }
        self.send(
            method,
            url,
            headers,
            body.map(|b| serde_json::to_vec(&b).unwrap_or_default()),
            need_login,
        )
    }

    /// One form-urlencoded POST: the web app logs in with `login_email` and
    /// `login_password` as form fields; its JSON body answers 500 there.
    fn login_form(&mut self, email: &str, password: &str) -> Result<Value, Error> {
        let mut headers = self.base_headers();
        headers.push(Header {
            name: "Content-Type".into(),
            value: "application/x-www-form-urlencoded".into(),
        });
        let body = format!(
            "login_email={}&login_password={}",
            enc(email),
            enc(password),
        );
        self.send(
            Method::Post,
            String::from(BASE) + "login",
            headers,
            Some(body.into_bytes()),
            false,
        )
    }

    /// Sends one prepared request and reads its answer.
    fn send(
        &mut self,
        method: Method,
        url: String,
        headers: Vec<Header>,
        body: Option<Vec<u8>>,
        need_login: bool,
    ) -> Result<Value, Error> {
        let logged = url.clone();
        let req = Request {
            method,
            url,
            headers,
            body,
            timeout_ms: Some(30_000),
        };
        let resp = fetch(&req)?;
        log::write(
            log::Level::Info,
            &format!("RJ {method:?} {logged} -> HTTP {}", resp.status),
        );
        if resp.body.len() < 300 {
            log::write(
                log::Level::Info,
                &format!("RJ {logged} body: {}", String::from_utf8_lossy(&resp.body)),
            );
        }
        self.take_cookies(&resp.headers);
        if resp.status == 401 || resp.status == 403 {
            return Err(Error {
                kind: ErrorKind::Unauthorized,
                detail: format!("HTTP {}", resp.status),
            });
        }
        let parsed: Value = if resp.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&resp.body).map_err(|_| Error {
                kind: ErrorKind::Parse,
                detail: "invalid JSON".into(),
            })?
        };
        if need_login && matches!(&parsed, Value::Object(o) if o.is_empty()) {
            return Err(Error {
                kind: ErrorKind::Unauthorized,
                detail: "session expired".into(),
            });
        }
        if let Value::Object(o) = &parsed {
            if o.get("success").and_then(|s| s.as_bool()) == Some(false) {
                let msg = o.get("msg").and_then(|m| m.as_str()).unwrap_or("");
                let kind = if msg.contains("email or password") || msg.contains("Invalid email") {
                    ErrorKind::Unauthorized
                } else {
                    ErrorKind::Refused
                };
                return Err(Error {
                    kind,
                    detail: msg.to_string(),
                });
            }
        }
        Ok(parsed)
    }

    /// Seeds the session cookie before any login (RJ's `_rj_web` cookie).
    pub fn app_config(&mut self) -> Result<Value, Error> {
        self.call(Method::Get, "app_config", &[], None, false)
    }

    /// Email + password login on a free account: form fields, as the web app
    /// sends them on this realm.
    pub fn login(&mut self, email: &str, password: &str) -> Result<(), Error> {
        let v = self.login_form(email, password)?;
        match v.get("success").and_then(|s| s.as_bool()) {
            Some(true) => Ok(()),
            _ => Err(Error {
                kind: ErrorKind::Unauthorized,
                detail: "login rejected".into(),
            }),
        }
    }

    pub fn logout(&mut self) -> Result<(), Error> {
        self.call(Method::Post, "logout", &[], None, true)
            .map(|_| ())
    }

    /// A plain GET of an absolute url (site pages, not API endpoints), as
    /// text. A show page carries no bulk episode list, so its HTML is the
    /// only source for the show's episode permlinks.
    pub fn get_url(&mut self, url: &str) -> Result<String, Error> {
        let req = Request {
            method: Method::Get,
            url: url.to_string(),
            headers: self.base_headers(),
            body: None,
            timeout_ms: Some(30_000),
        };
        let resp = fetch(&req)?;
        log::write(
            log::Level::Info,
            &format!("RJ get {url} -> HTTP {}", resp.status),
        );
        if resp.status != 200 {
            return Err(Error {
                kind: ErrorKind::Network,
                detail: format!("HTTP {}", resp.status),
            });
        }
        Ok(String::from_utf8_lossy(&resp.body).to_string())
    }

    /// A song by id (the `mp3` endpoint also answers album ids).
    pub fn song(&mut self, id: &str) -> Result<Value, Error> {
        self.call(Method::Get, "mp3", &[("id".into(), id.into())], None, false)
    }

    /// An artist by name or slug.
    pub fn artist(&mut self, query: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "artist",
            &[("query".into(), query.into())],
            None,
            false,
        )
    }

    /// A browse page: endpoint `mp3s`/`videos`/`podcasts`, kinds trending,
    /// popular, featured, latest, albums, shows. 20 items per page.
    pub fn browse(&mut self, endpoint: &str, kind: &str, page: u32) -> Result<Vec<Value>, Error> {
        let v = self.call(
            Method::Get,
            endpoint,
            &[
                ("type".into(), kind.into()),
                ("page".into(), page.to_string()),
            ],
            None,
            false,
        )?;
        Ok(match v {
            Value::Array(a) => a,
            _ => Vec::new(),
        })
    }

    pub fn search(&mut self, query: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "search",
            &[("query".into(), query.into())],
            None,
            false,
        )
    }

    /// A podcast episode by id.
    pub fn podcast(&mut self, id: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "podcast",
            &[("id".into(), id.into())],
            None,
            false,
        )
    }

    /// A show record and its episode list. This endpoint returns the show
    /// metadata and the rolling episode window without per-ID probing.
    pub fn podcast_show(&mut self, permlink: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "podcast_show",
            &[("id".into(), permlink.into())],
            None,
            false,
        )
    }

    /// A playlist with its items (`item` values feed item removal).
    pub fn playlist(&mut self, id: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "mp3_playlist_with_items",
            &[("id".into(), id.into())],
            None,
            false,
        )
    }

    /// The account's liked songs.
    pub fn liked(&mut self) -> Result<Vec<Value>, Error> {
        let v = self.call(Method::Get, "mp3s_liked", &[], None, true)?;
        Ok(match v {
            Value::Array(a) => a,
            _ => Vec::new(),
        })
    }

    /// The account's liked podcast episodes, when RJ exposes that list.
    pub fn liked_podcasts(&mut self) -> Result<Vec<Value>, Error> {
        let v = self.call(Method::Get, "podcasts_liked", &[], None, true)?;
        Ok(match v {
            Value::Array(a) => a,
            _ => Vec::new(),
        })
    }

    /// Shows the account follows. This is separate from liked podcast episodes:
    /// RJ's show records carry `followers.following`, while this endpoint lists
    /// the shows whose follow state is true for the signed-in account.
    pub fn followed_shows(&mut self) -> Result<Vec<Value>, Error> {
        let v = self.call(Method::Get, "podcasts_followed_list", &[], None, true)?;
        Ok(match v {
            Value::Array(a) => a,
            _ => Vec::new(),
        })
    }

    /// Follow or unfollow a show by its RJ permlink. RJ's web app uses the
    /// `show` query field, not `id` or `type`.
    pub fn follow_show(&mut self, permlink: &str, on: bool) -> Result<(), Error> {
        let endpoint = if on {
            "podcast_follow"
        } else {
            "podcast_unfollow"
        };
        self.call(
            Method::Get,
            endpoint,
            &[("show".into(), permlink.into())],
            None,
            true,
        )
        .map(|_| ())
    }

    /// All My Music items with their full records.
    pub fn library_full(&mut self) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "library",
            &[("full".into(), "1".into())],
            None,
            true,
        )
    }

    /// One album detail by RJ's album item id. `album=1` makes `mp3` resolve
    /// an album id rather than requiring one of its track ids.
    pub fn song_album(&mut self, id: &str) -> Result<Value, Error> {
        self.call(
            Method::Get,
            "mp3",
            &[("id".into(), id.into()), ("album".into(), "1".into())],
            None,
            false,
        )
    }

    /// Add or remove one My Music item. RJ's web app sends the same JSON
    /// payload to `library_add_items` / `library_remove_items`.
    pub fn library_set(&mut self, id: &str, kind: &str, on: bool) -> Result<Value, Error> {
        let endpoint = if on {
            "library_add_items"
        } else {
            "library_remove_items"
        };
        self.call(
            Method::Post,
            endpoint,
            &[],
            Some(json!({ "items": [{ "item_id": id, "item_type": kind }] })),
            true,
        )
    }

    /// Remove several My Music items of one kind in one call. The endpoint
    /// takes a list, which is how an album save's fan-out is taken back: RJ
    /// adds an album *and* every song on it, and answers `items` for each.
    pub fn library_remove_all(&mut self, ids: &[String], kind: &str) -> Result<Value, Error> {
        let items: Vec<Value> = ids
            .iter()
            .map(|id| json!({ "item_id": id, "item_type": kind }))
            .collect();
        self.call(
            Method::Post,
            "library_remove_items",
            &[],
            Some(json!({ "items": items })),
            true,
        )
    }

    /// The account's playlists: {mp3s:{myplaylists[]}, videos:{myplaylists[]}}.
    pub fn playlists_dash(&mut self) -> Result<Value, Error> {
        self.call(Method::Get, "playlists_dash", &[], None, true)
    }

    /// The account's followed artists, including names and artwork.
    pub fn artists_followed_list(&mut self) -> Result<Value, Error> {
        self.call(Method::Get, "artists_followed_list", &[], None, true)
    }

    /// The signed-in account (followed artists under `artists`).
    pub fn own_profile(&mut self) -> Result<Value, Error> {
        self.call(Method::Get, "user_profile", &[], None, true)
    }

    /// Sets the like state instead of toggling it: `vote=5` sets the like and
    /// `remove=1` removes it. That is the contract Radio Javan's own web app
    /// uses today (verified by watching its requests); the toggle radiojavanapi
    /// ships predates it and unsets rather than sets. `kind` is "mp3" or
    /// "podcast".
    pub fn vote_set(&mut self, id: &str, kind: &str, on: bool) -> Result<Value, Error> {
        let endpoint = if kind == "podcast" {
            "podcast_vote"
        } else {
            "mp3_vote"
        };
        let mut query: Vec<(String, String)> = vec![
            ("id".into(), id.into()),
            ("type".into(), kind.into()),
            ("vote".into(), "5".into()),
        ];
        if !on {
            query.push(("remove".into(), "1".into()));
        }
        self.call(Method::Get, endpoint, &query, None, true)
    }

    pub fn follow_artist(&mut self, name: &str, on: bool) -> Result<(), Error> {
        let endpoint = if on {
            "artist_follow"
        } else {
            "artist_unfollow"
        };
        self.call(
            Method::Get,
            endpoint,
            &[("artist".into(), name.into())],
            None,
            true,
        )
        .map(|_| ())
    }

    #[allow(dead_code)]
    pub fn follow_user(&mut self, username: &str, on: bool) -> Result<(), Error> {
        let endpoint = if on { "user_follow" } else { "user_unfollow" };
        self.call(
            Method::Post,
            endpoint,
            &[],
            Some(json!({ "username": username })),
            true,
        )
        .map(|_| ())
    }

    pub fn follow_playlist(&mut self, id: &str, on: bool) -> Result<(), Error> {
        let endpoint = if on {
            "mp3_playlist_follow"
        } else {
            "mp3_playlist_unfollow"
        };
        self.call(
            Method::Get,
            endpoint,
            &[("id".into(), id.into()), ("type".into(), "mp3".into())],
            None,
            true,
        )
        .map(|_| ())
    }

    /// Creates a playlist, optionally with its first song. RJ accepts an empty
    /// playlist when only `type` and `name` are sent; with a song id it creates
    /// the playlist and inserts that first song in the same request.
    pub fn create_playlist(&mut self, name: &str, song_id: Option<&str>) -> Result<String, Error> {
        let mut query = vec![("type".into(), "mp3".into()), ("name".into(), name.into())];
        if let Some(song_id) = song_id {
            query.push(("mp3".into(), song_id.into()));
        }
        let v = self.call(Method::Get, "mp3_playlist_add", &query, None, true)?;
        v.get("playlist")
            .map(|p| match p {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .ok_or_else(|| Error {
                kind: ErrorKind::Parse,
                detail: "no playlist id".into(),
            })
    }

    pub fn add_to_playlist(&mut self, playlist_id: &str, song_id: &str) -> Result<(), Error> {
        self.call(
            Method::Get,
            "mp3_playlist_add",
            &[
                ("id".into(), playlist_id.into()),
                ("mp3".into(), song_id.into()),
                ("start".into(), "0".into()),
            ],
            None,
            true,
        )
        .map(|_| ())
    }

    pub fn remove_playlist(&mut self, playlist_id: &str) -> Result<(), Error> {
        self.call(
            Method::Get,
            "mp3_playlist_remove",
            &[
                ("type".into(), "mp3".into()),
                ("id".into(), playlist_id.into()),
            ],
            None,
            true,
        )
        .map(|_| ())
    }

    pub fn rename_playlist(&mut self, playlist_id: &str, name: &str) -> Result<(), Error> {
        self.call(
            Method::Get,
            "mp3_playlist_rename",
            &[
                ("id".into(), playlist_id.into()),
                ("name".into(), name.into()),
            ],
            None,
            true,
        )
        .map(|_| ())
    }

    /// Removes one entry by its playlist `item` value.
    pub fn remove_playlist_item(&mut self, playlist_id: &str, item: &str) -> Result<(), Error> {
        self.call(
            Method::Get,
            "mp3_playlist_item_remove",
            &[
                ("type".into(), "mp3".into()),
                ("id".into(), playlist_id.into()),
                ("item".into(), item.into()),
            ],
            None,
            true,
        )
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_values() {
        assert_eq!(enc("Behnam Bani"), "Behnam%20Bani");
        assert_eq!(enc("a+b"), "a%2Bb");
        assert_eq!(enc("safe-name_1.txt~x"), "safe-name_1.txt~x");
    }
}
