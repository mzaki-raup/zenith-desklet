//! The updater in the host (docs/specs/updater.md): when a check is due,
//! the `update` thread that asks the forge and downloads, and what the
//! Updates page is told. What is trusted is `zenith-supervisor::update`'s
//! to say; the swap itself is the supervisor's.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::config::{Update, UpdateChannel, UpdateCheck};
use zenith_core::ipc::{UpdateInfo, UpdateState};
use zenith_providers::net::{Cancel, Net};
use zenith_providers::update::{self as forge, Source};
use zenith_supervisor::update::{self, Manifest, Offer, Version};

/// `[zenith-update-source=<repository>]`, as the build wrote it: the
/// repository is empty in a copy that does not update itself. The release's
/// verification looks for this text in the exe.
const MARKER: &str = env!("ZENITH_UPDATE_MARKER");

/// The public half of the key that signs every release's manifest.
const KEY: &str = include_str!("../../../keys/minisign.pub");

const CHECKED: &str = "checked.txt";
const DAY: u64 = 24 * 60 * 60;

/// Where this copy updates from, whose key it trusts and which version it
/// is. A debug build can be pointed at a test release on this PC.
struct Origin {
    source: Option<Source>,
    key: String,
    version: Version,
    /// A fetcher of its own, for a debug build's test release.
    net: Option<Arc<Net>>,
}

impl Origin {
    fn baked() -> Self {
        let repo = MARKER
            .strip_prefix("[zenith-update-source=")
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or_default();
        let version = Version::parse(crate::VERSION).unwrap_or(Version::new(0, 0, 0));
        #[allow(unused_mut, reason = "a debug build can be pointed elsewhere")]
        let mut origin = Self {
            source: Source::of(repo).filter(|_| repo.starts_with("https://")),
            key: KEY.to_owned(),
            version,
            net: None,
        };
        #[cfg(debug_assertions)]
        if let Ok(repo) = std::env::var("ZENITH_DEBUG_UPDATE_SOURCE") {
            let local = repo.starts_with("http://127.0.0.1:");
            origin.source = Source::of(&repo).filter(|_| local);
            origin.net = Some(Arc::new(Net::debug_plain()));
            if let Ok(key) = std::env::var("ZENITH_DEBUG_UPDATE_KEY") {
                origin.key = key.replace("\\n", "\n");
            }
            let told = std::env::var("ZENITH_DEBUG_UPDATE_VERSION");
            if let Some(version) = told.ok().and_then(|v| Version::parse(&v).ok()) {
                origin.version = version;
            }
            tracing::warn!(target: "update", "debug: updating from a test release on this PC, as version {}", origin.version);
        }
        origin
    }
}

/// What the `update` thread brought back.
enum Done {
    Checked(Result<(UpdateState, Option<Manifest>), String>),
    Downloaded(Result<Version, String>),
}

/// What the host does after the updater was heard.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Something changed that the Updates page shows.
    Changed,
    /// Say this in a notification.
    Notify(String),
    /// The download is kept and checked: exit for the supervisor to put it
    /// in place.
    Install,
}

type Slot = Arc<Mutex<Option<(u64, Done)>>>;

pub struct Updater {
    net: Arc<Net>,
    dir: PathBuf,
    origin: Origin,
    settings: Update,
    state: UpdateState,
    /// The release the state is about, when it can be installed.
    offered: Option<Manifest>,
    /// The newest question, what stops it, and where its answer comes.
    asked: u64,
    cancel: Option<Cancel>,
    slot: Slot,
    wake: fn(),
    /// Whether a check was started since this host started.
    checked_now: bool,
    /// The version a notification was shown for.
    told: Option<Version>,
    /// The check now running was asked for from the tray: whatever it
    /// finds is said in a notification.
    say_all: bool,
}

/// What a forge's answer means for this copy: the signature first, then
/// where its files are, then what it offers.
fn weigh(
    found: Option<forge::Found>,
    origin: (&str, &Source, &Version),
    betas: bool,
    failed: &[Version],
) -> Result<(UpdateState, Option<Manifest>), String> {
    let (key, source, current) = origin;
    let Some(found) = found else {
        return Ok((UpdateState::UpToDate, None));
    };
    let manifest =
        update::read(&found.manifest, &found.signature, key).map_err(|e| e.to_string())?;
    if !manifest.is_from(source.repo()) {
        return Err("the release's files are not on the site this copy updates from".into());
    }
    let version = manifest.version.to_string();
    Ok(match update::offer(&manifest, current, betas, failed) {
        Offer::UpToDate => (UpdateState::UpToDate, None),
        Offer::Update => (UpdateState::Available(version), Some(manifest)),
        Offer::ByHand => (UpdateState::ByHand(version), Some(manifest)),
        Offer::Failed => (UpdateState::TakenBack(version), Some(manifest)),
    })
}

/// Whether a check is due: `last` is when the last one was, `now_started`
/// whether one was started since this host started.
fn due(check: UpdateCheck, last: Option<SystemTime>, now: SystemTime, now_started: bool) -> bool {
    let older_than = |seconds: u64| {
        last.is_none_or(|last| {
            // A clock that went back is a check that is due.
            now.duration_since(last)
                .map_or(true, |age| age >= Duration::from_secs(seconds))
        })
    };
    match check {
        UpdateCheck::Never => false,
        UpdateCheck::Startup => !now_started,
        UpdateCheck::Daily => older_than(DAY),
        UpdateCheck::Weekly => older_than(7 * DAY),
    }
}

impl Updater {
    /// `data` is the data folder; `wake` has the UI thread call
    /// [`Updater::take`]. `taken_back` is the version the supervisor has
    /// just taken back, if it has.
    pub fn new(net: Arc<Net>, data: &Path, settings: Update, wake: fn()) -> Self {
        let dir = data.join(update::FOLDER);
        // A download nobody put in place is not one to trust later.
        update::clear(&dir);
        let origin = Origin::baked();
        if let Some(source) = &origin.source {
            tracing::info!(target: "update", "this copy updates from {}", host_of(source));
        }
        Self {
            net,
            dir,
            origin,
            settings,
            state: UpdateState::Idle,
            offered: None,
            asked: 0,
            cancel: None,
            slot: Arc::default(),
            wake,
            checked_now: false,
            told: None,
            say_all: false,
        }
    }

    /// The supervisor took `version` back before this host started.
    pub fn taken_back(&mut self, version: &str) {
        self.state = UpdateState::TakenBack(version.to_owned());
    }

    pub fn set(&mut self, settings: Update) {
        self.settings = settings;
    }

    pub fn settings(&self) -> Update {
        self.settings
    }

    fn last_checked(&self) -> Option<SystemTime> {
        let text = std::fs::read_to_string(self.dir.join(CHECKED)).ok()?;
        let seconds: u64 = text.trim().parse().ok()?;
        Some(UNIX_EPOCH + Duration::from_secs(seconds))
    }

    fn busy(&self) -> bool {
        self.cancel.is_some()
    }

    /// Starts a check if one is due by `[update] check`.
    pub fn check_if_due(&mut self) -> bool {
        let is_due = self.origin.source.is_some()
            && !self.busy()
            && due(
                self.settings.check,
                self.last_checked(),
                SystemTime::now(),
                self.checked_now,
            );
        if is_due {
            self.check();
        }
        is_due
    }

    /// Runs `work` on the `update` thread, as the newest question.
    fn start(&mut self, work: impl FnOnce(&Cancel) -> Done + Send + 'static) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.asked += 1;
        let (asked, cancel) = (self.asked, Cancel::new());
        self.cancel = Some(cancel.clone());
        let (slot, wake) = (Arc::clone(&self.slot), self.wake);
        let spawned = std::thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                let done = work(&cancel);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((asked, done));
                wake();
            });
        if let Err(e) = spawned {
            self.cancel = None;
            self.state =
                UpdateState::Failed(format!("the update thread could not be started: {e}"));
        }
    }

    fn net(&self) -> Arc<Net> {
        Arc::clone(self.origin.net.as_ref().unwrap_or(&self.net))
    }

    /// Asks the forge for its newest release, now.
    pub fn check(&mut self) {
        let Some(source) = self.origin.source.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.checked_now = true;
        self.state = UpdateState::Checking;
        self.offered = None;
        tracing::info!(target: "update", "checking {} for a newer version than {}", host_of(&source), self.origin.version);
        let (net, key, current) = (
            self.net(),
            self.origin.key.clone(),
            self.origin.version.clone(),
        );
        let betas = self.settings.channel == UpdateChannel::Beta;
        let failed = update::failed(&self.dir);
        self.start(move |cancel| {
            let found = forge::find(&net, &source, betas, cancel);
            Done::Checked(
                found.and_then(|found| weigh(found, (&key, &source, &current), betas, &failed)),
            )
        });
    }

    /// Check for Updates in the tray menu: a check whose answer is always
    /// said in a notification. `Some` is what to say at once instead.
    pub fn check_from_tray(&mut self) -> Option<&'static str> {
        if self.origin.source.is_none() {
            return Some("This copy was not built as a release, so it does not update itself.");
        }
        if self.busy() {
            return Some("Zenith is already looking for an update.");
        }
        self.told = None;
        self.say_all = true;
        self.check();
        None
    }

    /// Downloads the offered release and keeps it for the supervisor.
    /// `supervised` is whether a supervisor is there to put it in place.
    pub fn install(&mut self, supervised: bool) {
        let (Some(source), Some(manifest)) = (self.origin.source.clone(), self.offered.clone())
        else {
            return;
        };
        if self.busy() || !matches!(self.state, UpdateState::Available(_)) {
            return;
        }
        if !supervised {
            self.state = UpdateState::Failed(
                "this copy was started with --host, so nothing can put an update in place".into(),
            );
            return;
        }
        let version = manifest.version.clone();
        self.state = UpdateState::Downloading(version.to_string());
        tracing::info!(target: "update", "downloading version {version}, {} bytes", manifest.size);
        let (net, dir) = (self.net(), self.dir.clone());
        self.start(move |cancel| {
            let exe = forge::download(&net, &source, (&manifest.url, manifest.size), cancel);
            let kept =
                exe.and_then(|exe| update::stage(&dir, &manifest, &exe).map_err(|e| e.to_string()));
            Done::Downloaded(kept.map(|kept| kept.version))
        });
    }

    /// Stops the check or the download that is running.
    pub fn cancel(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
            // Its answer is no longer the newest question's.
            self.asked += 1;
            update::clear(&self.dir);
            self.state = match &self.offered {
                Some(manifest) => UpdateState::Available(manifest.version.to_string()),
                None => UpdateState::Idle,
            };
            tracing::info!(target: "update", "stopped by the user");
        }
    }

    /// The page of the release the state is about.
    pub fn notes(&self) -> Option<&str> {
        self.offered
            .as_ref()
            .map(|manifest| manifest.notes_url.as_str())
    }

    /// What the `update` thread brought back, if it has: called on the UI
    /// thread after `wake`.
    pub fn take(&mut self) -> Next {
        let done = self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some((asked, done)) = done else {
            return Next::Nothing;
        };
        if asked != self.asked {
            return Next::Nothing;
        }
        self.cancel = None;
        let say_all = std::mem::take(&mut self.say_all);
        match done {
            Done::Checked(Ok((state, offered))) => {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                let kept = std::fs::create_dir_all(&self.dir).and_then(|()| {
                    std::fs::write(self.dir.join(CHECKED), now.as_secs().to_string())
                });
                if let Err(e) = kept {
                    tracing::warn!(target: "update", "when the check was made could not be kept: {e}");
                }
                tracing::info!(target: "update", "the check found: {state:?}");
                self.state = state;
                self.offered = offered;
                match (&self.state, &self.offered) {
                    (UpdateState::Available(version), Some(manifest))
                        if self.told.as_ref() != Some(&manifest.version) =>
                    {
                        self.told = Some(manifest.version.clone());
                        Next::Notify(format!(
                            "Zenith Desklet {version} is available. Open Settings, Updates, to install it."
                        ))
                    }
                    (UpdateState::UpToDate, _) if say_all => {
                        Next::Notify("This is the newest version of Zenith Desklet.".into())
                    }
                    _ if say_all => {
                        Next::Notify("Open Settings, Updates, to see what the check found.".into())
                    }
                    _ => Next::Changed,
                }
            }
            Done::Checked(Err(why)) => {
                tracing::warn!(target: "update", "the check failed: {why}");
                let said = say_all.then(|| format!("The check for updates failed: {why}."));
                self.state = UpdateState::Failed(why);
                said.map_or(Next::Changed, Next::Notify)
            }
            Done::Downloaded(Ok(version)) => {
                tracing::info!(target: "update", "version {version} is downloaded and is the file its release names; handing over to the supervisor");
                Next::Install
            }
            Done::Downloaded(Err(why)) => {
                tracing::warn!(target: "update", "the download was refused: {why}");
                update::clear(&self.dir);
                self.state = UpdateState::Failed(why);
                Next::Changed
            }
        }
    }

    pub fn info(&self) -> UpdateInfo {
        let ago = |last: SystemTime| SystemTime::now().duration_since(last).unwrap_or_default();
        UpdateInfo {
            settings: self.settings,
            version: self.origin.version.to_string(),
            source: self.origin.source.as_ref().map(host_of).unwrap_or_default(),
            checked: self.last_checked().map(|last| ago(last).as_secs()),
            state: self.state.clone(),
        }
    }
}

/// The site of `source`, without its path: what a log and the page name.
fn host_of(source: &Source) -> String {
    let rest = source.repo().split_once("://").map_or("", |(_, rest)| rest);
    rest.split('/').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_KEY: &str =
        include_str!("../../../crates/zenith-supervisor/tests/fixtures/update/test.pub");
    const MANIFEST: &[u8] =
        include_bytes!("../../../crates/zenith-supervisor/tests/fixtures/update/latest.json");
    const SIGNATURE: &str =
        include_str!("../../../crates/zenith-supervisor/tests/fixtures/update/latest.json.minisig");

    fn found() -> Option<forge::Found> {
        Some(forge::Found {
            manifest: MANIFEST.to_vec(),
            signature: SIGNATURE.to_owned(),
        })
    }

    #[test]
    fn a_release_is_offered_only_signed_and_from_this_copys_own_forge() {
        let source = Source::of("https://forge.example/owner/zenith-desklet").unwrap();
        let version = |text: &str| Version::parse(text).unwrap();
        let (old, new) = (version("9.0.0"), version("9.1.0"));
        let weighed = weigh(found(), (TEST_KEY, &source, &old), false, &[]).unwrap();
        assert_eq!(weighed.0, UpdateState::Available("9.1.0".into()));
        assert_eq!(weighed.1.unwrap().version, new);
        let same = weigh(found(), (TEST_KEY, &source, &new), false, &[]).unwrap();
        assert_eq!(same, (UpdateState::UpToDate, None));
        let failed = weigh(found(), (TEST_KEY, &source, &old), false, &[new]).unwrap();
        assert_eq!(failed.0, UpdateState::TakenBack("9.1.0".into()));
        // No release at all is nothing newer.
        let none = weigh(None, (TEST_KEY, &source, &old), false, &[]).unwrap();
        assert_eq!(none, (UpdateState::UpToDate, None));

        // The project's own key did not sign the test release.
        let wrong_key = weigh(found(), (KEY, &source, &old), false, &[]).unwrap_err();
        assert_eq!(wrong_key, "the release is not signed by Zenith's key");
        // A signed release of another forge is not this copy's.
        let other = Source::of("https://other.example/owner/zenith-desklet").unwrap();
        let elsewhere = weigh(found(), (TEST_KEY, &other, &old), false, &[]).unwrap_err();
        assert!(elsewhere.contains("not on the site"), "{elsewhere}");
    }

    #[test]
    fn a_check_is_due_by_the_setting_and_the_last_one() {
        let now = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let ago = |seconds: u64| Some(now - Duration::from_secs(seconds));
        for last in [None, ago(0), ago(30 * DAY)] {
            assert!(!due(UpdateCheck::Never, last, now, false));
            assert!(due(UpdateCheck::Startup, last, now, false));
            assert!(!due(UpdateCheck::Startup, last, now, true));
        }
        assert!(due(UpdateCheck::Daily, None, now, true));
        assert!(!due(UpdateCheck::Daily, ago(DAY - 1), now, false));
        assert!(due(UpdateCheck::Daily, ago(DAY), now, true));
        assert!(!due(UpdateCheck::Weekly, ago(6 * DAY), now, false));
        assert!(due(UpdateCheck::Weekly, ago(7 * DAY), now, true));
        // A clock that was set back.
        let later = Some(now + Duration::from_secs(DAY));
        assert!(due(UpdateCheck::Weekly, later, now, true));
    }

    #[test]
    fn the_marker_and_the_key_are_in_the_exe() {
        assert!(MARKER.starts_with("[zenith-update-source=") && MARKER.ends_with(']'));
        assert!(KEY.contains("minisign public key"));
        // The key this exe trusts reads as one.
        assert_eq!(
            update::read(b"{}", "no signature", KEY),
            Err(update::Refused::Signature)
        );
    }
}
