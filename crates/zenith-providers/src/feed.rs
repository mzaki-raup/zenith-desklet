//! The feeds a Feed Ticker shows (docs/specs/feed.md): RSS and Atom
//! addresses the user added, read with `roxmltree` (ADR-061). An address
//! may hold a private token, so none is ever part of a key, a sentence
//! or a log line: `fetch.log` names the host alone.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Table, Value};

use crate::net::{Cancel, Net, Request};

pub const KIND: &str = "feed";
/// What a definition's keys of its feeds start with.
pub const PREFIX: &str = "feed.";
/// The headlines: a table of `title`, `source` and `link`.
pub const ITEMS: &str = "items";
/// What is wrong, in a sentence; empty when nothing is.
pub const STATUS: &str = "status";
/// How many addresses one widget may have.
pub const MAX_FEEDS: usize = 10;
/// What a widget with no address says.
pub const NONE: &str = "Add a feed's address in this widget's settings";
/// A feed is asked again no sooner, whoever asks.
const FRESH: Duration = Duration::from_secs(14 * 60);
/// A feed that failed is tried again no sooner.
const TRY_AGAIN: Duration = Duration::from_secs(5 * 60);
const MIN_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// The headlines taken of one feed, and shown by one widget.
const MAX_ITEMS: usize = 30;
const MAX_SHOWN: usize = 60;
const MAX_TITLE: usize = 200;
const MAX_SOURCE: usize = 40;
const MAX_LINK: usize = 2000;
/// A document with more elements and texts than this is not read.
const MAX_NODES: u32 = 50_000;
/// The feeds kept at once; the one asked longest ago goes first.
const MAX_KEPT: usize = 64;

const NOT_A_FEED: &str = "the answer is not an RSS or Atom feed";

/// One headline. `link` is empty when the feed gave none that is a web
/// address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub title: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    pub title: String,
    pub items: Vec<Item>,
}

pub use zenith_core::widget::is_address;

/// The host at the start of what follows `scheme://`.
fn site(rest: &str) -> Option<&str> {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // No name and password: an address is not to look like another site's.
    if authority.contains('@') {
        return None;
    }
    let host = match authority.rfind(':') {
        Some(at) if !authority[at..].contains(']') => &authority[..at],
        _ => authority,
    };
    (!host.is_empty()).then_some(host)
}

/// The site a headline's link opens, if it is a link a browser is given:
/// `http://` or `https://` and nothing else (never `javascript:`, a file
/// or a program).
pub fn site_of(link: &str) -> Option<&str> {
    if link.len() > MAX_LINK || link.contains(|c: char| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let lower = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    let rest = if lower.starts_with("https://") {
        &link[8..]
    } else if lower.starts_with("http://") {
        &link[7..]
    } else {
        return None;
    };
    site(rest)
}

/// The text of a document whose bytes may be Latin-1, as its first line
/// says, or UTF-8.
fn decode(body: &[u8]) -> String {
    let head = String::from_utf8_lossy(&body[..body.len().min(200)]).to_ascii_lowercase();
    let latin = ["iso-8859-1", "latin1", "windows-1252", "us-ascii"];
    let named = head.split("?>").next().unwrap_or_default();
    if named.contains("encoding") && latin.iter().any(|name| named.contains(name)) {
        return body.iter().map(|&byte| char::from(byte)).collect();
    }
    let text = String::from_utf8_lossy(body);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// A title as one line of words: no markup, no run of spaces.
fn tidy(text: &str, max: usize) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                plain.push(' ');
            }
            _ if !inside => plain.push(c),
            _ => {}
        }
    }
    // What a feed escaped twice.
    for (from, to) in [
        ("&nbsp;", " "),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&amp;", "&"),
    ] {
        if plain.contains(from) {
            plain = plain.replace(from, to);
        }
    }
    let words: Vec<&str> = plain
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ").chars().take(max).collect()
}

/// Reads an RSS 2.0, RSS 1.0 or Atom document. A document type is
/// refused, so nothing in one is expanded.
pub fn parse(body: &[u8]) -> Result<Feed, &'static str> {
    let text = decode(body);
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        ..roxmltree::ParsingOptions::default()
    };
    let document =
        roxmltree::Document::parse_with_options(&text, options).map_err(|_| NOT_A_FEED)?;
    let root = document.root_element();
    if !["rss", "feed", "RDF"].contains(&root.tag_name().name()) {
        return Err(NOT_A_FEED);
    }
    let named = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.is_element() && node.tag_name().name() == name
    };
    let words = |node: roxmltree::Node<'_, '_>| -> String {
        let texts = node.descendants().filter(|n| n.is_text());
        texts.filter_map(|n| n.text()).collect()
    };
    let child = |node: roxmltree::Node<'_, '_>, name: &str| {
        node.children().find(|n| named(*n, name)).map(words)
    };
    let title = root
        .descendants()
        .find(|n| {
            named(*n, "title")
                && n.parent()
                    .is_some_and(|p| named(p, "channel") || named(p, "feed"))
        })
        .map(words)
        .unwrap_or_default();
    let mut items = Vec::new();
    for node in root
        .descendants()
        .filter(|n| named(*n, "item") || named(*n, "entry"))
    {
        if items.len() >= MAX_ITEMS {
            break;
        }
        let title = tidy(&child(node, "title").unwrap_or_default(), MAX_TITLE);
        if title.is_empty() {
            continue;
        }
        // Atom's link is an attribute, and the page is the one with no
        // `rel` or `alternate`; RSS's is the element's text.
        let links = || node.children().filter(|n| named(*n, "link"));
        let atom = links()
            .filter(|n| matches!(n.attribute("rel"), None | Some("alternate")))
            .find_map(|n| n.attribute("href"));
        let link = match atom {
            Some(href) => href.trim().to_owned(),
            None => links()
                .map(words)
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned(),
        };
        let link = if site_of(&link).is_some() {
            link
        } else {
            String::new()
        };
        items.push(Item { title, link });
    }
    Ok(Feed {
        title: tidy(&title, MAX_SOURCE),
        items,
    })
}

/// What one address last gave.
struct Kept {
    asked: Instant,
    etag: Option<String>,
    modified: Option<String>,
    feed: Option<Arc<Feed>>,
    failed: Option<String>,
}

/// Every feed asked since the start, by address, so that two widgets
/// with one address ask it once. In memory only.
#[derive(Default)]
pub struct Feeds {
    kept: Mutex<HashMap<String, Kept>>,
    /// One feed is asked at a time.
    asking: Mutex<()>,
}

impl Feeds {
    /// The feed at `url`, asked only when what is kept is old: its
    /// headlines, the last known ones if it fails now, and why it failed.
    fn get(&self, net: &Net, url: &str) -> (Option<Arc<Feed>>, Option<String>) {
        let _one = self.asking.lock().unwrap_or_else(PoisonError::into_inner);
        let (etag, modified, before) = {
            let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            match kept.get(url) {
                Some(one) => {
                    let wait = if one.failed.is_some() {
                        TRY_AGAIN
                    } else {
                        FRESH
                    };
                    if one.asked.elapsed() < wait {
                        return (one.feed.clone(), one.failed.clone());
                    }
                    (one.etag.clone(), one.modified.clone(), one.feed.clone())
                }
                None => (None, None, None),
            }
        };
        // What it had is asked for only if it has changed.
        let has = before.is_some();
        let answer = {
            let request = Request {
                if_none_match: etag.as_deref().filter(|_| has),
                if_modified_since: modified.as_deref().filter(|_| has),
                ..Request::new(KIND, url)
            };
            net.get(&request, &Cancel::new())
        };
        let mut now = Kept {
            asked: Instant::now(),
            etag,
            modified,
            feed: before,
            failed: None,
        };
        match answer {
            Ok(answer) if answer.status == 304 && has => {}
            Ok(answer) if (200..300).contains(&answer.status) => match parse(&answer.body) {
                Ok(feed) => {
                    now.feed = Some(Arc::new(feed));
                    now.etag = answer.etag;
                    now.modified = answer.last_modified;
                }
                Err(why) => now.failed = Some(why.to_owned()),
            },
            Ok(answer) => now.failed = Some(format!("the feed answered {}", answer.status)),
            Err(e) => now.failed = Some(e.to_string()),
        }
        let got = (now.feed.clone(), now.failed.clone());
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= MAX_KEPT && !kept.contains_key(url) {
            let oldest = kept.iter().min_by_key(|(_, one)| one.asked);
            if let Some(address) = oldest.map(|(address, _)| address.clone()) {
                kept.remove(&address);
            }
        }
        kept.insert(url.to_owned(), now);
        got
    }
}

/// A name for a list of addresses that says nothing of them.
fn id_of(addresses: &[String]) -> String {
    let mut hasher = DefaultHasher::new();
    addresses.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// The provider instance for a list: two widgets with one list share it.
pub fn provider_key(addresses: &[String]) -> ProviderKey {
    let mut key = ProviderKey::plain(KIND);
    key.params.insert("of".into(), id_of(addresses).into());
    key
}

/// What this list's keys start with, in place of [`PREFIX`].
pub fn prefix(addresses: &[String]) -> String {
    format!("{PREFIX}{}.", id_of(addresses))
}

pub fn keys(addresses: &[String]) -> [Key; 2] {
    let prefix = prefix(addresses);
    [ITEMS, STATUS].map(|name| Key::from(format!("{prefix}{name}")))
}

pub struct FeedProvider {
    net: Arc<Net>,
    feeds: Arc<Feeds>,
    addresses: Vec<String>,
}

impl FeedProvider {
    pub fn new(net: Arc<Net>, feeds: Arc<Feeds>, addresses: Vec<String>) -> Self {
        Self {
            net,
            feeds,
            addresses,
        }
    }
}

/// The headlines of `feeds`, one of each in turn, as a table.
fn table(feeds: &[(String, Arc<Feed>)]) -> Value {
    let text = |text: &str| Value::Text(Arc::from(text));
    let mut rows = Vec::new();
    let longest = feeds.iter().map(|(_, feed)| feed.items.len()).max();
    'all: for n in 0..longest.unwrap_or(0) {
        for (source, feed) in feeds {
            if let Some(item) = feed.items.get(n) {
                if rows.len() >= MAX_SHOWN {
                    break 'all;
                }
                rows.push(vec![text(&item.title), text(source), text(&item.link)]);
            }
        }
    }
    Value::Table(Arc::new(Table {
        columns: ["title", "source", "link"].map(Key::from).to_vec(),
        rows,
    }))
}

impl Provider for FeedProvider {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn min_interval(&self) -> Duration {
        MIN_INTERVAL
    }

    fn is_blocking(&self) -> bool {
        true
    }

    /// Never a fault: a feed that does not answer is said by the status,
    /// and the others are shown.
    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let [items, status] = keys(&self.addresses);
        if self.addresses.is_empty() {
            return Ok(vec![
                (items, table(&[])),
                (status, Value::Text(NONE.into())),
            ]);
        }
        let mut shown = Vec::with_capacity(self.addresses.len());
        let mut failed: Vec<String> = Vec::new();
        for address in &self.addresses {
            let (feed, why) = self.feeds.get(&self.net, address);
            failed.extend(why);
            if let Some(feed) = feed {
                // A feed without a name goes by its site.
                let source = match feed.title.as_str() {
                    "" => site_of(address).unwrap_or_default().to_owned(),
                    title => title.to_owned(),
                };
                shown.push((source, feed));
            }
        }
        let said = match (failed.first(), self.addresses.len()) {
            (None, _) => String::new(),
            (Some(why), 1) => format!("The feed did not come: {why}"),
            (Some(why), all) => format!("{} of {all} feeds did not come: {why}", failed.len()),
        };
        Ok(vec![
            (items, table(&shown)),
            (status, Value::Text(said.into())),
        ])
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::SystemTime;

    use super::*;
    use crate::net::testing::{reply, server, test_net};

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel>
  <title> Example   News </title>
  <link>https://news.example/</link>
  <item><title>First &amp; <b>foremost</b></title><link> https://news.example/a?id=1 </link></item>
  <item><title><![CDATA[Second <i>one</i>]]></title><link>javascript:alert(1)</link></item>
  <item><title>  </title><link>https://news.example/none</link></item>
  <item><title>Third</title><link>file:///C:/Windows/notepad.exe</link></item>
</channel></rss>"#;

    const ATOM: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Example Blog</title>
  <entry>
    <title type="html">An &lt;em&gt;entry&lt;/em&gt;</title>
    <link rel="self" href="https://blog.example/feed/1"/>
    <link rel="alternate" href="https://blog.example/1"/>
  </entry>
  <entry><title>Another</title><link href="http://blog.example/2"/></entry>
</feed>"#;

    const RDF: &str = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/">
  <channel><title>Old Site</title></channel>
  <item><title>From 1.0</title><link>https://old.example/1</link></item>
</rdf:RDF>"#;

    fn ctx() -> SampleCtx {
        SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        }
    }

    fn rows(value: &Value) -> Vec<Vec<String>> {
        let Value::Table(table) = value else {
            panic!("not a table: {value:?}");
        };
        let text = |cell: &Value| match cell {
            Value::Text(text) => text.to_string(),
            other => panic!("not a text: {other:?}"),
        };
        let row = |row: &Vec<Value>| row.iter().map(text).collect();
        table.rows.iter().map(row).collect()
    }

    fn said(value: &Value) -> &str {
        match value {
            Value::Text(text) => text,
            other => panic!("not a text: {other:?}"),
        }
    }

    #[test]
    fn rss_atom_and_rss_1_are_read_and_only_a_web_link_is_kept() {
        let feed = parse(RSS.as_bytes()).expect("RSS");
        assert_eq!(feed.title, "Example News");
        let pairs = |feed: &Feed| -> Vec<(String, String)> {
            let pair = |item: &Item| (item.title.clone(), item.link.clone());
            feed.items.iter().map(pair).collect()
        };
        let pair = |title: &str, link: &str| (title.to_owned(), link.to_owned());
        assert_eq!(
            pairs(&feed),
            [
                pair("First & foremost", "https://news.example/a?id=1"),
                // Neither a script nor a file is a link.
                pair("Second one", ""),
                pair("Third", ""),
            ]
        );
        let feed = parse(ATOM.as_bytes()).expect("Atom");
        assert_eq!(feed.title, "Example Blog");
        assert_eq!(
            pairs(&feed),
            [
                pair("An entry", "https://blog.example/1"),
                pair("Another", "http://blog.example/2"),
            ]
        );
        let feed = parse(RDF.as_bytes()).expect("RSS 1.0");
        assert_eq!(feed.title, "Old Site");
        assert_eq!(pairs(&feed), [pair("From 1.0", "https://old.example/1")]);
        // Latin-1, as its first line says.
        let mut latin = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><title>T</title><item><title>Caf".to_vec();
        latin.extend([0xE9, b'<', b'/']);
        latin.extend(b"title></item></channel></rss>");
        assert_eq!(parse(&latin).expect("Latin-1").items[0].title, "Caf\u{e9}");
    }

    #[test]
    fn broken_huge_and_hostile_documents_are_refused_and_do_no_harm() {
        for body in [
            &b""[..],
            b"not xml at all",
            b"<html><body>a page</body></html>",
            b"<rss><channel><item><title>cut off",
            &[0xFF, 0xFE, 0x00, 0x3C][..],
        ] {
            assert_eq!(parse(body), Err(NOT_A_FEED));
        }
        // A document type is refused whole: nothing in it is expanded.
        let bomb = br#"<?xml version="1.0"?><!DOCTYPE lolz [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;">]><rss><channel><item><title>&b;</title></item></channel></rss>"#;
        assert_eq!(parse(bomb), Err(NOT_A_FEED));
        let outside = br#"<?xml version="1.0"?><!DOCTYPE r [<!ENTITY x SYSTEM "file:///C:/Windows/win.ini">]><rss><channel><item><title>&x;</title></item></channel></rss>"#;
        assert_eq!(parse(outside), Err(NOT_A_FEED));
        // More elements than are read.
        let mut many = String::from("<rss><channel>");
        for _ in 0..MAX_NODES {
            many.push_str("<a/>");
        }
        many.push_str("</channel></rss>");
        assert_eq!(parse(many.as_bytes()), Err(NOT_A_FEED));
        // Many headlines and a long one: the first few, each cut.
        let mut long = String::from("<rss><channel><title>T</title>");
        for n in 0..200 {
            long.push_str(&format!(
                "<item><title>{n} {}</title></item>",
                "x".repeat(5000)
            ));
        }
        long.push_str("</channel></rss>");
        let feed = parse(long.as_bytes()).expect("a long feed");
        assert_eq!(feed.items.len(), MAX_ITEMS);
        assert!(
            feed.items
                .iter()
                .all(|item| item.title.chars().count() == MAX_TITLE)
        );
    }

    #[test]
    fn an_address_is_https_and_a_link_is_a_web_page_and_nothing_else() {
        assert!(is_address("https://www.bernama.com/en/rssfeed.php"));
        for not in [
            "http://news.example/rss",
            "https://",
            "https:///rss",
            "https://user:pass@news.example/rss",
            "https://news.example/a b",
            "file:///C:/feed.xml",
            "news.example/rss",
            "",
        ] {
            assert!(!is_address(not), "{not}");
        }
        assert!(!is_address(&format!(
            "https://a.example/{}",
            "x".repeat(zenith_core::widget::ADDRESS_CHARS)
        )));
        assert_eq!(site_of("https://news.example/a?b=c"), Some("news.example"));
        assert_eq!(site_of("HTTP://News.Example:8080/a"), Some("News.Example"));
        for not in [
            "javascript:alert(1)",
            "JAVASCRIPT://news.example/%0aalert(1)",
            "file:///C:/Windows/notepad.exe",
            "C:\\Windows\\notepad.exe",
            "ms-settings:privacy",
            "https://good.example@evil.example/",
            "https://news.example/a\nb",
            "//news.example/a",
            "",
        ] {
            assert_eq!(site_of(not), None, "{not}");
        }
    }

    #[test]
    fn feeds_are_shown_in_turn_asked_once_and_again_only_if_changed() {
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        let (address, requests) = server(|stream, request| {
            ASKED.fetch_add(1, Ordering::SeqCst);
            if request.contains("if-none-match: \"v1\"") {
                reply(stream, "304 Not Modified", "", b"");
            } else if request.starts_with("GET /rss") {
                reply(
                    stream,
                    "200 OK",
                    "ETag: \"v1\"\r\nLast-Modified: Fri, 01 Jan 2027 00:00:00 GMT\r\n",
                    RSS.as_bytes(),
                );
            } else {
                reply(stream, "200 OK", "", ATOM.as_bytes());
            }
        });
        let net = Arc::new(test_net());
        let feeds = Arc::new(Feeds::default());
        let list = vec![
            format!("{address}/rss?token=secret"),
            format!("{address}/atom"),
        ];
        let mut provider = FeedProvider::new(Arc::clone(&net), Arc::clone(&feeds), list.clone());
        assert!(provider.is_blocking());
        assert!(provider.min_interval() >= Duration::from_secs(15 * 60));
        let values = provider.sample(&mut ctx()).expect("sampled");
        let [items, status] = keys(&list);
        assert_eq!((&values[0].0, &values[1].0), (&items, &status));
        // Nothing of an address is in a key or in the provider's name.
        let key = provider_key(&list).to_string();
        assert!(!items.contains("secret") && !key.contains("secret") && !key.contains("rss"));
        let titles: Vec<String> = rows(&values[0].1)
            .into_iter()
            .map(|row| row[0].clone())
            .collect();
        assert_eq!(
            titles,
            [
                "First & foremost",
                "An entry",
                "Second one",
                "Another",
                "Third"
            ]
        );
        assert_eq!(
            rows(&values[0].1)[0][1..],
            ["Example News", "https://news.example/a?id=1"]
        );
        assert_eq!(said(&values[1].1), "");
        assert_eq!(ASKED.load(Ordering::SeqCst), 2);
        // Another widget with one of them, and this one again: nobody is
        // asked so soon.
        let mut other = FeedProvider::new(Arc::clone(&net), Arc::clone(&feeds), list[..1].to_vec());
        assert_eq!(
            rows(&other.sample(&mut ctx()).expect("sampled")[0].1).len(),
            3
        );
        provider.sample(&mut ctx()).expect("sampled");
        assert_eq!(ASKED.load(Ordering::SeqCst), 2);
        let first = requests.recv().unwrap();
        assert!(!first.contains("if-none-match"), "{first}");
        requests.recv().unwrap();
        // When it is old it is asked with what it had, and "not changed"
        // keeps the headlines.
        {
            let mut kept = feeds.kept.lock().unwrap();
            for one in kept.values_mut() {
                one.asked = Instant::now().checked_sub(FRESH).expect("a time before");
            }
        }
        let again = other.sample(&mut ctx()).expect("sampled");
        assert_eq!(rows(&again[0].1).len(), 3);
        assert_eq!(said(&again[1].1), "");
        let asked = requests.recv().unwrap();
        assert!(asked.contains("if-none-match: \"v1\""), "{asked}");
        assert!(
            asked.contains("if-modified-since: Fri, 01 Jan 2027 00:00:00 GMT"),
            "{asked}"
        );
    }

    #[test]
    fn a_feed_that_fails_is_said_and_the_others_are_shown() {
        let (address, _requests) = server(|stream, request| {
            if request.starts_with("GET /gone") {
                reply(stream, "404 Not Found", "", b"no");
            } else if request.starts_with("GET /page") {
                reply(stream, "200 OK", "", b"<html>a page</html>");
            } else {
                reply(stream, "200 OK", "", RSS.as_bytes());
            }
        });
        let net = Arc::new(test_net());
        let sampled = |list: &[&str]| {
            let list: Vec<String> = list.iter().map(|path| format!("{address}{path}")).collect();
            let feeds = Arc::new(Feeds::default());
            let mut provider = FeedProvider::new(Arc::clone(&net), feeds, list);
            let values = provider.sample(&mut ctx()).expect("never a fault");
            (rows(&values[0].1).len(), said(&values[1].1).to_owned())
        };
        assert_eq!(
            sampled(&["/rss", "/gone"]),
            (3, "1 of 2 feeds did not come: the feed answered 404".into())
        );
        assert_eq!(
            sampled(&["/gone"]),
            (0, "The feed did not come: the feed answered 404".into())
        );
        assert_eq!(
            sampled(&["/page"]),
            (0, format!("The feed did not come: {NOT_A_FEED}"))
        );
        assert_eq!(sampled(&[]), (0, NONE.into()));
        // Switched off in Data & Privacy, and the network off: said, with
        // no address in the sentence.
        net.set_off(&[KIND.to_owned()]);
        let (shown, why) = sampled(&["/rss?token=secret"]);
        assert_eq!(shown, 0);
        assert!(
            !why.contains("secret") && !why.contains("127.0.0.1"),
            "{why}"
        );
        net.set_off(&[]);
        net.set_allowed(false);
        let (shown, why) = sampled(&["/rss?token=secret"]);
        assert_eq!(shown, 0);
        assert!(
            !why.contains("secret") && !why.contains("127.0.0.1"),
            "{why}"
        );
        // A feed that failed is not asked again at once.
        net.set_allowed(true);
    }
}
