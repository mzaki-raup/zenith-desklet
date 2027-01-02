//! What the updater asks of the forge this exe was built for
//! (docs/specs/updater.md §2): which release is the newest, its manifest
//! and signature, and the exe. Bytes only: what they are worth is decided
//! by `zenith-supervisor::update`, which trusts none of them unchecked.

use std::time::Duration;

use serde_json::Value as Json;

use crate::net::{Cancel, Net, NetError, Request};

/// The asker's name: the **Update Check** of Data & Privacy.
pub const KIND: &str = "update";

/// The assets of a release the updater reads.
pub const MANIFEST: &str = "latest.json";
pub const SIGNATURE: &str = "latest.json.minisig";

const MAX_RELEASES: u64 = 256 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;
const MAX_SIGNATURE: u64 = 4 * 1024;
/// A whole exe over a slow line.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);

/// The repository an exe updates from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    repo: String,
    api: String,
    github: bool,
}

impl Source {
    /// The forge at `repo`, `https://<host>/<owner>/<name>`: GitHub, or
    /// anything else as a Forgejo.
    pub fn of(repo: &str) -> Option<Self> {
        let repo = repo.trim().trim_end_matches('/');
        let (scheme, rest) = repo.split_once("://")?;
        let mut parts = rest.split('/');
        let (host, owner, name) = (parts.next()?, parts.next()?, parts.next()?);
        let plain = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':'))
        };
        if parts.next().is_some() || ![host, owner, name].into_iter().all(plain) {
            return None;
        }
        let github = host.eq_ignore_ascii_case("github.com");
        let api = if github {
            format!("{scheme}://api.github.com/repos/{owner}/{name}")
        } else {
            format!("{scheme}://{host}/api/v1/repos/{owner}/{name}")
        };
        Some(Self {
            repo: repo.to_owned(),
            api,
            github,
        })
    }

    /// The repository's address, with no slash at its end.
    pub fn repo(&self) -> &str {
        &self.repo
    }

    /// Where the newest release is asked for: the newest that is no beta,
    /// or the last few of any kind.
    fn releases(&self, betas: bool) -> String {
        match (betas, self.github) {
            (false, _) => format!("{}/releases/latest", self.api),
            (true, true) => format!("{}/releases?per_page=5", self.api),
            (true, false) => format!("{}/releases?limit=5", self.api),
        }
    }

    fn holds(&self, url: &str) -> bool {
        url.strip_prefix(&self.repo)
            .is_some_and(|rest| rest.starts_with('/'))
    }
}

/// A release's manifest and the signature over it, as they were served.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub manifest: Vec<u8>,
    pub signature: String,
}

fn said(e: NetError) -> String {
    e.to_string()
}

/// One file of the forge, whole, or why not.
fn fetch(
    net: &Net,
    url: &str,
    (max_bytes, timeout): (u64, Duration),
    cancel: &Cancel,
) -> Result<(u16, Vec<u8>), String> {
    let request = Request {
        max_bytes,
        timeout,
        ..Request::new(KIND, url)
    };
    let answer = net.get(&request, cancel).map_err(said)?;
    Ok((answer.status, answer.body))
}

/// The addresses of the manifest and its signature in the forge's answer:
/// one release, or a list of which the first that is no draft counts.
/// `Ok(None)` for a list with no release in it.
fn assets(source: &Source, body: &[u8]) -> Result<Option<(String, String)>, String> {
    const UNREADABLE: &str = "the update site's answer could not be read";
    let answer: Json = serde_json::from_slice(body).map_err(|_| UNREADABLE.to_owned())?;
    let published = |release: &&Json| release.get("draft").and_then(Json::as_bool) != Some(true);
    let release = match &answer {
        Json::Array(list) => match list.iter().find(published) {
            Some(release) => release,
            None => return Ok(None),
        },
        one => one,
    };
    let list = release.get("assets").and_then(Json::as_array);
    let list = list.ok_or(UNREADABLE)?;
    let link = |name: &str| {
        let named = |asset: &&Json| asset.get("name").and_then(Json::as_str) == Some(name);
        let url = list.iter().find(named)?.get("browser_download_url")?;
        url.as_str().filter(|url| source.holds(url))
    };
    match (link(MANIFEST), link(SIGNATURE)) {
        (Some(manifest), Some(signature)) => Ok(Some((manifest.to_owned(), signature.to_owned()))),
        _ => Err("the newest release has no signed manifest of this site".into()),
    }
}

/// The newest release's manifest and signature. `Ok(None)` when the forge
/// has no release yet.
pub fn find(
    net: &Net,
    source: &Source,
    betas: bool,
    cancel: &Cancel,
) -> Result<Option<Found>, String> {
    let quick = crate::net::TIMEOUT;
    let (status, body) = fetch(net, &source.releases(betas), (MAX_RELEASES, quick), cancel)?;
    if status == 404 {
        return Ok(None);
    }
    if !(200..300).contains(&status) {
        return Err(format!("the update site answered {status}"));
    }
    let Some((manifest, signature)) = assets(source, &body)? else {
        return Ok(None);
    };
    let whole = |url: &str, most: u64, what: &str| {
        let (status, body) = fetch(net, url, (most, quick), cancel)?;
        if (200..300).contains(&status) {
            Ok(body)
        } else {
            Err(format!("the update site answered {status} for the {what}"))
        }
    };
    let manifest = whole(&manifest, MAX_MANIFEST, "manifest")?;
    let signature = whole(&signature, MAX_SIGNATURE, "signature")?;
    let signature = String::from_utf8(signature)
        .map_err(|_| "the release's signature is not text".to_owned())?;
    Ok(Some(Found {
        manifest,
        signature,
    }))
}

/// The exe at `url`, which is `size` bytes by its manifest. An address
/// that is not on the forge is not asked.
pub fn download(
    net: &Net,
    source: &Source,
    (url, size): (&str, u64),
    cancel: &Cancel,
) -> Result<Vec<u8>, String> {
    if !source.holds(url) {
        return Err("the download is not on the site this copy updates from".into());
    }
    let (status, body) = fetch(net, url, (size, DOWNLOAD_TIMEOUT), cancel)?;
    if (200..300).contains(&status) {
        Ok(body)
    } else {
        Err(format!(
            "the update site answered {status} for the download"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::testing::{reply, server, test_net};
    use std::sync::{Arc, Mutex};

    const REPO: &str = "/owner/zenith-desklet";

    /// A forge on this PC with one release, whose manifest is `manifest`.
    /// `latest` is the answer for the newest release, with `{repo}` for the
    /// forge's own address.
    fn forge(latest: &'static str, manifest: &'static [u8]) -> (Source, Net) {
        let own = Arc::new(Mutex::new(String::new()));
        let told = Arc::clone(&own);
        let (address, requests) = server(move |stream, request| {
            let repo = told.lock().unwrap().clone();
            let path = request.split(' ').nth(1).unwrap_or_default();
            if path.starts_with("/api/v1/repos/owner/zenith-desklet/releases") {
                let body = latest.replace("{repo}", &repo);
                reply(stream, "200 OK", "", body.as_bytes());
            } else if path.ends_with("/latest.json") {
                reply(stream, "200 OK", "", manifest);
            } else if path.ends_with("/latest.json.minisig") {
                reply(stream, "200 OK", "", b"a signature\n");
            } else if path.ends_with("/ZenithDesklet.exe") {
                reply(stream, "200 OK", "", b"an exe");
            } else {
                reply(stream, "404 Not Found", "", b"");
            }
        });
        *own.lock().unwrap() = format!("{address}{REPO}");
        let source = Source::of(&format!("{address}{REPO}")).unwrap();
        // The server answers for as long as somebody takes its requests.
        std::mem::forget(requests);
        (source, test_net())
    }

    const ONE: &str = r#"{"tag_name":"v9.1.0","draft":false,"assets":[
        {"name":"ZenithDesklet.exe","browser_download_url":"{repo}/releases/download/v9.1.0/ZenithDesklet.exe"},
        {"name":"latest.json","browser_download_url":"{repo}/releases/download/v9.1.0/latest.json"},
        {"name":"latest.json.minisig","browser_download_url":"{repo}/releases/download/v9.1.0/latest.json.minisig"}]}"#;
    const LIST: &str = r#"[{"tag_name":"v9.3.0","draft":true,"assets":[]},
        {"tag_name":"v9.2.0-beta.1","draft":false,"prerelease":true,"assets":[
        {"name":"latest.json","browser_download_url":"{repo}/releases/download/v9.2.0-beta.1/latest.json"},
        {"name":"latest.json.minisig","browser_download_url":"{repo}/releases/download/v9.2.0-beta.1/latest.json.minisig"}]}]"#;
    const ELSEWHERE: &str = r#"{"assets":[
        {"name":"latest.json","browser_download_url":"https://elsewhere.example/latest.json"},
        {"name":"latest.json.minisig","browser_download_url":"{repo}/releases/download/v1/latest.json.minisig"}]}"#;

    #[test]
    fn each_forge_is_asked_where_its_releases_are() {
        let hub = Source::of("https://github.com/mzaki-raup/zenith-desklet/").unwrap();
        assert_eq!(hub.repo(), "https://github.com/mzaki-raup/zenith-desklet");
        assert_eq!(
            hub.releases(false),
            "https://api.github.com/repos/mzaki-raup/zenith-desklet/releases/latest"
        );
        assert!(hub.releases(true).ends_with("/releases?per_page=5"));
        let forgejo = Source::of("https://git.example/owner/zenith-desklet").unwrap();
        assert_eq!(
            forgejo.releases(false),
            "https://git.example/api/v1/repos/owner/zenith-desklet/releases/latest"
        );
        assert!(forgejo.releases(true).ends_with("/releases?limit=5"));
        assert!(forgejo.holds("https://git.example/owner/zenith-desklet/releases/x"));
        assert!(!forgejo.holds("https://git.example/owner/zenith-desklet-2/releases/x"));
        assert!(!forgejo.holds("https://git.example/other/zenith-desklet/releases/x"));
        for bad in [
            "",
            "git.example/owner/name",
            "https://git.example/owner",
            "https://git.example/owner/name/more",
            "https://git.example/owner/na me",
            "https://git.example/owner/name?x=1",
        ] {
            assert_eq!(Source::of(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_newest_release_gives_its_manifest_and_signature() {
        let (source, net) = forge(ONE, b"{\"the\": \"manifest\"}");
        let found = find(&net, &source, false, &Cancel::new()).unwrap().unwrap();
        assert_eq!(found.manifest, b"{\"the\": \"manifest\"}");
        assert_eq!(found.signature, "a signature\n");
        let url = format!(
            "{}/releases/download/v9.1.0/ZenithDesklet.exe",
            source.repo()
        );
        let exe = download(&net, &source, (&url, 6), &Cancel::new()).unwrap();
        assert_eq!(exe, b"an exe");
        // A file larger than its manifest says is not taken.
        assert!(download(&net, &source, (&url, 5), &Cancel::new()).is_err());
        // One that is somewhere else is not asked for.
        let other = "https://elsewhere.example/ZenithDesklet.exe";
        assert!(download(&net, &source, (other, 6), &Cancel::new()).is_err());
        // The requests are the update check's, and its switch stops them.
        assert!(net.asked().iter().all(|asked| asked.who == KIND));
        net.set_off(&[KIND.to_owned()]);
        let off = find(&net, &source, false, &Cancel::new()).unwrap_err();
        assert_eq!(off, "the service is switched off in Data & Privacy");
    }

    #[test]
    fn with_betas_the_first_release_that_is_no_draft_is_the_newest() {
        let (source, net) = forge(LIST, b"beta");
        let found = find(&net, &source, true, &Cancel::new()).unwrap().unwrap();
        assert_eq!(found.manifest, b"beta");
        let none = assets(&source, b"[]").unwrap();
        assert_eq!(none, None);
        let drafts = assets(&source, br#"[{"draft":true,"assets":[]}]"#).unwrap();
        assert_eq!(drafts, None);
    }

    #[test]
    fn a_release_whose_files_are_elsewhere_or_missing_is_not_used() {
        let (source, net) = forge(ELSEWHERE, b"x");
        let refused = find(&net, &source, false, &Cancel::new()).unwrap_err();
        assert_eq!(
            refused,
            "the newest release has no signed manifest of this site"
        );
        assert!(assets(&source, b"{\"assets\": []}").is_err());
        assert!(assets(&source, b"not json").is_err());
        assert!(assets(&source, b"{}").is_err());
        // A forge with no release at all is not an error.
        let (source, net) = forge(ONE, b"x");
        let none = Source::of(&source.repo().replace("zenith-desklet", "none")).unwrap();
        assert_eq!(find(&net, &none, false, &Cancel::new()), Ok(None));
    }
}
