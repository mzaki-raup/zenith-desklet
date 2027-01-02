//! The one way Zenith asks the internet for anything (docs/specs/network.md):
//! HTTPS only, a time limit, a size limit, a switch that turns all of it
//! off, and a `fetch` log line for each request.
//!
//! A fetch blocks its caller, which is a worker thread, never the UI thread
//! or the scheduler's. There is no retry here: a provider reports the
//! failure and the scheduler's backoff is the retry.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

/// Connecting, sending and reading together, unless a request says otherwise.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// The largest answer taken, unless a request says otherwise.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// How much of an answer is read between two looks at the cancel flag.
const CHUNK: usize = 8 * 1024;

/// A flag that stops a fetch: looked at before the request goes out and
/// between every [`CHUNK`] of the answer. Clones share it. A request that
/// waits for the server's first byte ends with its timeout.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One `GET`.
#[derive(Clone, Copy, Debug)]
pub struct Request<'a> {
    /// Who asks, for the log: a provider's or a script's name.
    pub who: &'a str,
    pub url: &'a str,
    pub max_bytes: u64,
    /// How many redirects are followed. With none, a redirect is the answer.
    pub redirects: u32,
    pub timeout: Duration,
    /// What the asker has already, by the server's own names for it: the
    /// answer is 304 and empty if that is still what there is.
    pub if_none_match: Option<&'a str>,
    pub if_modified_since: Option<&'a str>,
}

impl<'a> Request<'a> {
    /// A request with the usual limits.
    pub fn new(who: &'a str, url: &'a str) -> Self {
        Self {
            who,
            url,
            max_bytes: MAX_BYTES,
            redirects: 3,
            timeout: TIMEOUT,
            if_none_match: None,
            if_modified_since: None,
        }
    }
}

/// An answer, whatever its status: the caller decides what a 404 means.
#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    /// The server's names for this answer, to ask with the next time.
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

/// Why nothing came back. The sentences are shown to the user and logged,
/// so none of them holds an address.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NetError {
    #[error("the network is switched off")]
    Off,
    #[error("the service is switched off in Data & Privacy")]
    ServiceOff,
    #[error("the request was cancelled")]
    Cancelled,
    #[error("only https:// addresses are fetched")]
    NotHttps,
    #[error("the address is not one that can be fetched")]
    BadUrl,
    #[error("the answer is larger than {} KiB", .0 / 1024)]
    TooLarge(u64),
    #[error("the server took too long to answer")]
    Timeout,
    #[error("{0}")]
    Failed(String),
}

/// Something that asks the internet, as Data & Privacy lists it
/// (docs/specs/location.md §4.4). Its name is the `who` of its requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: &'static str,
    pub title: &'static str,
    pub host: &'static str,
}

/// Every service this version has, in the order the page lists them.
pub const SERVICES: [Service; 8] = [
    Service {
        name: crate::location::SEARCH,
        title: "Place Search",
        host: "geocoding-api.open-meteo.com",
    },
    Service {
        name: crate::weather::KIND,
        title: "Weather",
        host: "api.open-meteo.com",
    },
    Service {
        name: crate::weather::AIR,
        title: "Air Quality",
        host: "air-quality-api.open-meteo.com",
    },
    Service {
        name: crate::prayer::provider::KIND,
        title: "Prayer Times (JAKIM)",
        host: "www.e-solat.gov.my",
    },
    Service {
        name: crate::location::BY_IP,
        title: "Location by IP Address",
        host: "get.geojs.io",
    },
    Service {
        name: crate::ip::PUBLIC_KIND,
        title: "Public IP Address",
        host: "get.geojs.io",
    },
    Service {
        name: crate::feed::KIND,
        title: "News Feeds",
        host: "the addresses on each Feed Ticker",
    },
    Service {
        name: crate::update::KIND,
        title: "Update Check",
        host: "the site this copy of Zenith came from",
    },
];

/// The last request somebody made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub who: String,
    pub host: String,
    pub when: SystemTime,
    /// `answered` for a 2xx, else what went wrong.
    pub outcome: String,
}

/// How many askers the record keeps.
const ASKED_MAX: usize = 32;

/// The fetcher. One for the process, shared.
pub struct Net {
    agent: ureq::Agent,
    allowed: AtomicBool,
    /// `[privacy] off`: the askers that are refused.
    off: Mutex<Vec<String>>,
    /// The last request of each asker, the newest last.
    asked: Mutex<Vec<Asked>>,
    /// Whether `http://` is fetched too: a test's own server only.
    plain: bool,
}

impl Default for Net {
    fn default() -> Self {
        Self::new()
    }
}

impl Net {
    /// A fetcher with the network allowed, until [`Net::set_allowed`] says
    /// otherwise.
    pub fn new() -> Self {
        Self::build(false)
    }

    /// A fetcher that takes `http://` too. Debug builds only: the updater
    /// tried against a test release on this PC (docs/specs/updater.md §9).
    #[cfg(debug_assertions)]
    pub fn debug_plain() -> Self {
        Self::build(true)
    }

    fn build(plain: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .https_only(!plain)
            .user_agent(concat!("ZenithDesklet/", env!("CARGO_PKG_VERSION")))
            // A status is the caller's to read.
            .http_status_as_error(false)
            // Windows' own TLS and certificate store (ADR-006). ureq never
            // picks these by itself.
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        Self {
            agent,
            allowed: AtomicBool::new(true),
            off: Mutex::new(Vec::new()),
            asked: Mutex::new(Vec::new()),
            plain,
        }
    }

    /// `[privacy] off`: requests by these askers are refused from now on,
    /// before anything is resolved or sent.
    pub fn set_off(&self, names: &[String]) {
        *self.off.lock().unwrap_or_else(|e| e.into_inner()) = names.to_vec();
    }

    fn is_off(&self, who: &str) -> bool {
        let off = self.off.lock().unwrap_or_else(|e| e.into_inner());
        off.iter().any(|name| name == who)
    }

    /// The last request of each asker since the start, the newest last.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn record(&self, who: &str, host: &str, outcome: String) {
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        asked.retain(|one| one.who != who);
        if asked.len() >= ASKED_MAX {
            asked.remove(0);
        }
        asked.push(Asked {
            who: who.to_owned(),
            host: host.to_owned(),
            when: SystemTime::now(),
            outcome,
        });
    }

    /// `[privacy] allow_network`: with `false`, every fetch from now on is
    /// refused before anything is resolved or sent.
    pub fn set_allowed(&self, allowed: bool) {
        self.allowed.store(allowed, Ordering::Relaxed);
    }

    pub fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Relaxed)
    }

    /// Fetches `request`, and writes one `fetch` log line about it: who
    /// asked, the host alone, and what came of it.
    pub fn get(&self, request: &Request<'_>, cancel: &Cancel) -> Result<Response, NetError> {
        let started = Instant::now();
        let (result, host) = match host_of(request.url, self.plain) {
            Ok(host) => (self.fetch(request, cancel), host),
            Err(e) => (Err(e), "?"),
        };
        let who = request.who;
        let ms = started.elapsed().as_millis();
        match &result {
            Ok(r) => tracing::info!(
                target: "fetch",
                "{who}: GET {host} {} {} bytes {ms} ms",
                r.status,
                r.body.len()
            ),
            Err(e) => {
                tracing::warn!(target: "fetch", "{who}: GET {host} failed after {ms} ms: {e}")
            }
        }
        let outcome = match &result {
            Ok(r) if (200..300).contains(&r.status) => "answered".to_owned(),
            Ok(r) => format!("the server answered {}", r.status),
            Err(e) => e.to_string(),
        };
        self.record(who, host, outcome);
        result
    }

    fn fetch(&self, request: &Request<'_>, cancel: &Cancel) -> Result<Response, NetError> {
        if !self.allowed() {
            return Err(NetError::Off);
        }
        if self.is_off(request.who) {
            return Err(NetError::ServiceOff);
        }
        if cancel.is_cancelled() {
            return Err(NetError::Cancelled);
        }
        let mut asking = self.agent.get(request.url);
        if let Some(etag) = request.if_none_match {
            asking = asking.header("If-None-Match", etag);
        }
        if let Some(since) = request.if_modified_since {
            asking = asking.header("If-Modified-Since", since);
        }
        let mut response = asking
            .config()
            .max_redirects(request.redirects)
            .max_redirects_will_error(false)
            .timeout_global(Some(request.timeout))
            .build()
            .call()
            .map_err(|e| failure(&e))?;
        let status = response.status().as_u16();
        let header = |name: &str| {
            let value = response.headers().get(name)?.to_str().ok()?;
            // A name for an answer is short; a long one is not kept.
            (value.len() <= 200).then(|| value.to_owned())
        };
        let (etag, last_modified) = (header("etag"), header("last-modified"));
        let mut reader = response.body_mut().as_reader();
        let mut body = Vec::new();
        let mut chunk = [0u8; CHUNK];
        loop {
            if cancel.is_cancelled() {
                return Err(NetError::Cancelled);
            }
            let n = reader
                .read(&mut chunk)
                .map_err(|e| failure(&ureq::Error::from(e)))?;
            if n == 0 {
                break;
            }
            if body.len() as u64 + n as u64 > request.max_bytes {
                return Err(NetError::TooLarge(request.max_bytes));
            }
            body.extend_from_slice(&chunk[..n]);
        }
        Ok(Response {
            status,
            body,
            etag,
            last_modified,
        })
    }
}

/// The host of `url`, if it is an address that is fetched: `https://`
/// (`http://` too for a test's server), a host, and no user or password.
fn host_of(url: &str, plain: bool) -> Result<&str, NetError> {
    let rest = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(rest), _) => rest,
        (None, Some(rest)) if plain => rest,
        _ => return Err(NetError::NotHttps),
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(NetError::BadUrl);
    }
    // `[::1]:8080` and `host:8080` alike: what is before the last colon
    // that follows no bracket.
    let host = match authority.rfind(':') {
        Some(at) if !authority[at..].contains(']') => &authority[..at],
        _ => authority,
    };
    if host.is_empty() || host.contains(char::is_whitespace) {
        return Err(NetError::BadUrl);
    }
    Ok(host)
}

/// What went wrong, in words that hold no address: ureq's own name the
/// URL in some of theirs.
fn failure(error: &ureq::Error) -> NetError {
    let words = match error {
        ureq::Error::Timeout(_) => return NetError::Timeout,
        ureq::Error::RequireHttpsOnly(_) => return NetError::NotHttps,
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => return NetError::BadUrl,
        ureq::Error::HostNotFound => "the host was not found".to_owned(),
        ureq::Error::ConnectionFailed => "the connection failed".to_owned(),
        ureq::Error::TooManyRedirects => "too many redirects".to_owned(),
        ureq::Error::Io(e) => format!("the connection broke off ({})", e.kind()),
        ureq::Error::Tls(_) | ureq::Error::TlsRequired => secure_failed(),
        // The TLS backend's own error exists only where it is built in.
        other if format!("{other:?}").starts_with("NativeTls") => secure_failed(),
        _ => "the request failed".to_owned(),
    };
    NetError::Failed(words)
}

fn secure_failed() -> String {
    "a secure connection could not be made".to_owned()
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;

    /// A server on this PC that hands each connection, with the request it
    /// read, to `answer`. Gives its address and every request it got.
    pub(crate) fn server(
        answer: impl Fn(&mut TcpStream, &str) + Send + 'static,
    ) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let (got, requests) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte) {
                        Ok(1) => request.push(byte[0]),
                        _ => break,
                    }
                }
                let request = String::from_utf8_lossy(&request).into_owned();
                if got.send(request.clone()).is_err() {
                    return;
                }
                answer(&mut stream, &request);
            }
        });
        (address, requests)
    }

    pub(crate) fn reply(stream: &mut TcpStream, status: &str, extra: &str, body: &[u8]) {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(body);
    }

    pub(crate) fn test_net() -> Net {
        Net::build(true)
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{reply, server, test_net};
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    #[test]
    fn an_answer_comes_back_with_its_status_and_we_say_who_we_are() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", b"hello"));
        let url = format!("{address}/v1/now?lat=3.139&lon=101.687");
        let got = test_net().get(&Request::new("test", &url), &Cancel::new());
        assert_eq!(
            got,
            Ok(Response {
                status: 200,
                body: b"hello".to_vec(),
                etag: None,
                last_modified: None,
            })
        );
        let request = requests.recv().unwrap();
        assert!(
            request.starts_with("GET /v1/now?lat=3.139&lon=101.687 "),
            "{request}"
        );
        let agent = concat!("user-agent: zenithdesklet/", env!("CARGO_PKG_VERSION"));
        assert!(request.to_lowercase().contains(agent), "{request}");
        assert!(!request.to_lowercase().contains("cookie"), "{request}");
    }

    #[test]
    fn a_status_that_is_no_success_is_the_callers_to_read() {
        let (address, _requests) = server(|s, _| reply(s, "404 Not Found", "", b"gone"));
        let got = test_net().get(&Request::new("test", &address), &Cancel::new());
        assert_eq!(got.map(|r| r.status), Ok(404));
    }

    #[test]
    fn an_address_that_is_not_https_is_refused_and_nothing_is_sent() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", b"hello"));
        let net = Net::new();
        for url in [address.as_str(), "ftp://example.com/", "example.com", ""] {
            let got = net.get(&Request::new("test", url), &Cancel::new());
            assert_eq!(got, Err(NetError::NotHttps), "{url}");
        }
        let got = net.get(
            &Request::new("test", "https://user:secret@example.invalid/"),
            &Cancel::new(),
        );
        assert_eq!(got, Err(NetError::BadUrl));
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn with_the_network_off_nothing_is_sent() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", b"hello"));
        let net = test_net();
        net.set_allowed(false);
        let got = net.get(&Request::new("test", &address), &Cancel::new());
        assert_eq!(got, Err(NetError::Off));
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
        net.set_allowed(true);
        assert!(
            net.get(&Request::new("test", &address), &Cancel::new())
                .is_ok()
        );
    }

    #[test]
    fn a_service_switched_off_sends_nothing_and_the_last_request_is_kept() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", b"hello"));
        let net = test_net();
        net.set_off(&["weather".to_owned()]);
        let got = net.get(&Request::new("weather", &address), &Cancel::new());
        assert_eq!(got, Err(NetError::ServiceOff));
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
        // Another asker is not held up, and each asker has one line.
        assert!(
            net.get(&Request::new("feeds", &address), &Cancel::new())
                .is_ok()
        );
        net.set_off(&[]);
        assert!(
            net.get(&Request::new("weather", &address), &Cancel::new())
                .is_ok()
        );
        let asked = net.asked();
        let seen: Vec<_> = asked
            .iter()
            .map(|one| (one.who.as_str(), one.host.as_str(), one.outcome.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("feeds", "127.0.0.1", "answered"),
                ("weather", "127.0.0.1", "answered")
            ]
        );
    }

    #[test]
    fn an_answer_past_the_limit_is_refused_whole() {
        let (address, _requests) = server(|s, _| reply(s, "200 OK", "", &[b'x'; 100 * 1024]));
        let request = Request {
            max_bytes: 10 * 1024,
            ..Request::new("test", &address)
        };
        let got = test_net().get(&request, &Cancel::new());
        assert_eq!(got, Err(NetError::TooLarge(10 * 1024)));
        // Exactly the limit is still taken.
        let request = Request {
            max_bytes: 100 * 1024,
            ..request
        };
        let got = test_net().get(&request, &Cancel::new());
        assert_eq!(got.map(|r| r.body.len()), Ok(100 * 1024));
    }

    #[test]
    fn a_server_that_does_not_answer_is_given_up() {
        let (address, _requests) = server(|s, _| {
            std::thread::sleep(Duration::from_secs(3));
            reply(s, "200 OK", "", b"late");
        });
        let request = Request {
            timeout: Duration::from_millis(300),
            ..Request::new("test", &address)
        };
        let started = Instant::now();
        let got = test_net().get(&request, &Cancel::new());
        assert_eq!(got, Err(NetError::Timeout));
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_cancel_before_the_request_sends_nothing() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", b"hello"));
        let cancel = Cancel::new();
        cancel.clone().cancel();
        let got = test_net().get(&Request::new("test", &address), &cancel);
        assert_eq!(got, Err(NetError::Cancelled));
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn a_cancel_while_the_answer_comes_stops_the_reading() {
        let cancel = Cancel::new();
        let theirs = cancel.clone();
        // The server cancels after its first part and would go on for 20 s.
        let (address, _requests) = server(move |s, _| {
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 400000\r\n\r\n");
            for part in 0..40 {
                if s.write_all(&[b'x'; 10_000]).is_err() {
                    return;
                }
                if part == 0 {
                    theirs.cancel();
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        let started = Instant::now();
        let got = test_net().get(&Request::new("test", &address), &cancel);
        assert_eq!(got, Err(NetError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn with_no_redirects_a_redirect_is_the_answer_and_is_not_followed() {
        let (address, requests) = server(|s, request| {
            if request.starts_with("GET /elsewhere") {
                reply(s, "200 OK", "", b"followed");
            } else {
                reply(s, "302 Found", "Location: /elsewhere\r\n", b"");
            }
        });
        let request = Request {
            redirects: 0,
            ..Request::new("test", &address)
        };
        let got = test_net().get(&request, &Cancel::new());
        assert_eq!(got.map(|r| r.status), Ok(302));
        assert!(requests.recv().unwrap().starts_with("GET / "));
        assert!(requests.recv_timeout(Duration::from_millis(300)).is_err());
        // With the usual three it is followed.
        let got = test_net().get(&Request::new("test", &address), &Cancel::new());
        assert_eq!(got.map(|r| r.body), Ok(b"followed".to_vec()));
    }

    #[test]
    fn the_host_is_what_the_log_names() {
        assert_eq!(
            host_of("https://api.open-meteo.com/v1?lat=3.1", false),
            Ok("api.open-meteo.com")
        );
        assert_eq!(
            host_of("https://example.com:8443/x", false),
            Ok("example.com")
        );
        assert_eq!(
            host_of("https://[2001:db8::1]:443/", false),
            Ok("[2001:db8::1]")
        );
        assert_eq!(
            host_of("https://[2001:db8::1]/", false),
            Ok("[2001:db8::1]")
        );
        assert_eq!(host_of("https:///x", false), Err(NetError::BadUrl));
        assert_eq!(
            host_of("http://127.0.0.1:80/", false),
            Err(NetError::NotHttps)
        );
        assert_eq!(host_of("http://127.0.0.1:80/", true), Ok("127.0.0.1"));
    }

    #[test]
    fn a_failure_is_said_without_the_address() {
        // A port nobody listens on.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let url = format!("http://127.0.0.1:{port}/private/token?key=abc123");
        let Err(e) = test_net().get(&Request::new("test", &url), &Cancel::new()) else {
            panic!("nobody listens there");
        };
        let said = e.to_string();
        assert!(
            !said.contains("token") && !said.contains("abc123") && !said.contains("127.0.0.1"),
            "{said}"
        );
    }
}
