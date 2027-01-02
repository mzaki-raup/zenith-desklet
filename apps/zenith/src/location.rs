//! Where the PC is, for every widget that needs a place, and the search
//! for one by name (docs/specs/location.md). A question is asked on a
//! thread of its own that ends with its answer; nothing here runs on a
//! timer, and with the source Manual nobody is asked anything.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use zenith_core::config::{LocationSource, Place, Privacy};
use zenith_core::ipc::{PlaceFound, PlaceSearch, PrivacyInfo, ServiceInfo, Whereabouts};
use zenith_providers::location;
use zenith_providers::net::{Cancel, Net, SERVICES};

/// Windows' Location API, or what stands in for it in a test.
pub type AskWindows = fn() -> Result<(f64, f64), String>;

/// One kind of question, its thread and its answer. A newer question
/// cancels the one before; an answer to an older one is dropped.
struct Ask<T> {
    name: &'static str,
    cancel: Cancel,
    asked: u64,
    answer: Arc<Mutex<Option<(u64, T)>>>,
}

impl<T: Send + 'static> Ask<T> {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            cancel: Cancel::new(),
            asked: 0,
            answer: Arc::new(Mutex::new(None)),
        }
    }

    /// Forgets the question under way, if there is one.
    fn drop_old(&mut self) {
        self.cancel.cancel();
        self.asked += 1;
    }

    /// Runs `work` on a new thread and wakes the UI thread with `wake`
    /// when it is done. Why not, if the thread could not start.
    fn start(
        &mut self,
        wake: fn(),
        work: impl FnOnce(&Cancel) -> T + Send + 'static,
    ) -> Result<(), String> {
        self.drop_old();
        self.cancel = Cancel::new();
        let (cancel, asked, answer) = (self.cancel.clone(), self.asked, Arc::clone(&self.answer));
        std::thread::Builder::new()
            .name(self.name.into())
            .spawn(move || {
                let result = work(&cancel);
                *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some((asked, result));
                wake();
            })
            .map(drop)
            .map_err(|e| format!("its thread could not start: {e}"))
    }

    /// The answer to the newest question, once.
    fn take(&mut self) -> Option<T> {
        let (asked, answer) = self
            .answer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        (asked == self.asked).then_some(answer)
    }
}

pub struct Location {
    net: Arc<Net>,
    windows: AskWindows,
    wake: fn(),
    place: Whereabouts,
    search: PlaceSearch,
    locating: Ask<Result<Place, String>>,
    finding: Ask<Result<Vec<PlaceFound>, String>>,
}

impl Location {
    /// Nothing is asked until [`Self::follow`]. `wake` is called on a
    /// question's thread when its answer is ready for [`Self::take`].
    pub fn new(net: Arc<Net>, windows: AskWindows, wake: fn()) -> Self {
        Self {
            net,
            windows,
            wake,
            place: Whereabouts::NotSet,
            search: PlaceSearch::None,
            locating: Ask::new("location"),
            finding: Ask::new("place-search"),
        }
    }

    /// The place, if it is known.
    pub fn place(&self) -> Option<&Place> {
        match &self.place {
            Whereabouts::Known(place) => Some(place),
            _ => None,
        }
    }

    /// Takes the place from where `privacy` says: the one the user set,
    /// or a question to Windows or to the service, whose answer comes
    /// later. Called at the start, when the source or the manual place
    /// changes, and for Find Now.
    pub fn follow(&mut self, privacy: &Privacy) {
        let started = match privacy.location {
            LocationSource::Manual => {
                self.locating.drop_old();
                self.place = match &privacy.manual_location {
                    Some(place) => Whereabouts::Known(place.clone()),
                    None => Whereabouts::NotSet,
                };
                return;
            }
            LocationSource::Windows => {
                let windows = self.windows;
                self.locating.start(self.wake, move |_| {
                    let (lat, lon) = windows()?;
                    Place::new("", lat, lon)
                        .ok_or_else(|| "Windows gave a place that is not on the earth".to_owned())
                })
            }
            LocationSource::Ip => {
                let net = Arc::clone(&self.net);
                self.locating
                    .start(self.wake, move |cancel| location::by_ip(&net, cancel))
            }
        };
        self.place = match started {
            Ok(()) => Whereabouts::Asking,
            Err(why) => Whereabouts::Failed(why),
        };
    }

    /// Searches for places called `query`.
    pub fn find(&mut self, query: String) {
        let net = Arc::clone(&self.net);
        let started = self.finding.start(self.wake, move |cancel| {
            location::search(&net, &query, cancel)
        });
        self.search = match started {
            Ok(()) => PlaceSearch::Asking,
            Err(why) => PlaceSearch::Failed(why),
        };
    }

    /// Takes the answers that came since the last call; whether there
    /// were any.
    pub fn take(&mut self) -> bool {
        let place = self.locating.take().map(|answer| match answer {
            Ok(place) => {
                tracing::info!(target: "activity", "the location source answered");
                Whereabouts::Known(place)
            }
            Err(why) => {
                tracing::warn!(target: "error", "the location is not known: {why}");
                Whereabouts::Failed(why)
            }
        });
        let search = self.finding.take().map(|answer| match answer {
            Ok(found) => PlaceSearch::Found(found),
            Err(why) => PlaceSearch::Failed(why),
        });
        let any = place.is_some() || search.is_some();
        if let Some(place) = place {
            self.place = place;
        }
        if let Some(search) = search {
            self.search = search;
        }
        any
    }

    /// What the Data & Privacy page shows.
    pub fn info(&self, privacy: &Privacy) -> PrivacyInfo {
        let asked = self.net.asked();
        let now = SystemTime::now();
        let services = SERVICES
            .iter()
            .map(|service| ServiceInfo {
                name: service.name.to_owned(),
                title: service.title.to_owned(),
                host: service.host.to_owned(),
                on: !privacy.off.iter().any(|off| off == service.name),
                last: asked
                    .iter()
                    .find(|one| one.who == service.name)
                    .map(|one| {
                        let since = now.duration_since(one.when).unwrap_or_default();
                        format!("{}: {}", ago(since), one.outcome)
                    })
                    .unwrap_or_default(),
            })
            .collect();
        PrivacyInfo {
            privacy: privacy.clone(),
            place: self.place.clone(),
            search: self.search.clone(),
            services,
        }
    }
}

/// How long ago, in words.
fn ago(since: Duration) -> String {
    match since.as_secs() {
        0..60 => "Just now".to_owned(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..86_400 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Instant;

    static WINDOWS_ASKED: AtomicU32 = AtomicU32::new(0);

    fn windows() -> Result<(f64, f64), String> {
        WINDOWS_ASKED.fetch_add(1, Ordering::SeqCst);
        Ok((2.9228, 101.6572))
    }

    fn no_windows() -> Result<(f64, f64), String> {
        panic!("Windows was asked where the PC is");
    }

    fn wake() {}

    /// A fetcher that sends nothing: no test asks an outside service.
    fn offline() -> Arc<Net> {
        let net = Net::new();
        net.set_allowed(false);
        Arc::new(net)
    }

    fn answered(location: &mut Location) {
        let until = Instant::now() + Duration::from_secs(10);
        while !location.take() {
            assert!(Instant::now() < until, "no answer came");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn the_default_asks_nobody() {
        let net = offline();
        let mut location = Location::new(Arc::clone(&net), no_windows, wake);
        location.follow(&Privacy::default());
        assert_eq!(location.place, Whereabouts::NotSet);
        let manual = Privacy {
            manual_location: Place::new("Putrajaya", 2.9228, 101.6572),
            ..Privacy::default()
        };
        location.follow(&manual);
        assert_eq!(location.place().map(|p| p.name.as_str()), Some("Putrajaya"));
        // No thread was started and the fetcher was never called.
        assert_eq!(location.locating.asked, 2);
        assert!(location.locating.answer.lock().unwrap().is_none());
        assert!(!location.take());
        assert!(net.asked().is_empty());
    }

    #[test]
    fn windows_is_asked_once_it_is_the_source_and_gives_a_place_without_a_name() {
        let mut location = Location::new(offline(), windows, wake);
        let before = WINDOWS_ASKED.load(Ordering::SeqCst);
        let privacy = Privacy {
            location: LocationSource::Windows,
            // Not used in its stead while Windows has not answered.
            manual_location: Place::new("Putrajaya", 1.0, 2.0),
            ..Privacy::default()
        };
        location.follow(&privacy);
        assert_eq!(location.place, Whereabouts::Asking);
        assert_eq!(location.place(), None);
        answered(&mut location);
        assert_eq!(WINDOWS_ASKED.load(Ordering::SeqCst), before + 1);
        let place = location.place().expect("known");
        assert_eq!(
            (place.name.as_str(), place.lat, place.lon),
            ("", 2.9228, 101.6572)
        );
    }

    #[test]
    fn a_source_that_cannot_answer_leaves_the_place_unknown_and_says_why() {
        let net = offline();
        let mut location = Location::new(Arc::clone(&net), no_windows, wake);
        let privacy = Privacy {
            location: LocationSource::Ip,
            manual_location: Place::new("Putrajaya", 1.0, 2.0),
            ..Privacy::default()
        };
        location.follow(&privacy);
        answered(&mut location);
        assert_eq!(
            location.place,
            Whereabouts::Failed("the network is switched off".into())
        );
        location.find("Ipoh".into());
        assert_eq!(location.search, PlaceSearch::Asking);
        answered(&mut location);
        assert_eq!(
            location.search,
            PlaceSearch::Failed("the network is switched off".into())
        );
        // Back to Manual: the place the user set, and a late answer is dropped.
        location.follow(&privacy);
        location.follow(&Privacy {
            location: LocationSource::Manual,
            ..privacy.clone()
        });
        std::thread::sleep(Duration::from_millis(100));
        assert!(!location.take());
        assert_eq!(location.place().map(|p| p.name.as_str()), Some("Putrajaya"));
        let info = location.info(&Privacy {
            off: vec![location::SEARCH.into()],
            ..privacy
        });
        let rows: Vec<_> = info
            .services
            .iter()
            .map(|s| (s.name.as_str(), s.on, s.last.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("places", false, "Just now: the network is switched off"),
                ("weather", true, ""),
                ("air", true, ""),
                ("prayer", true, ""),
                ("location", true, "Just now: the network is switched off"),
                ("public_ip", true, ""),
                ("feed", true, ""),
                ("update", true, ""),
            ]
        );
    }

    #[test]
    fn how_long_ago_is_said_in_the_largest_unit() {
        let says = |s| ago(Duration::from_secs(s));
        assert_eq!(says(59), "Just now");
        assert_eq!(says(60), "1 min ago");
        assert_eq!(says(7199), "1 h ago");
        assert_eq!(says(200_000), "2 d ago");
    }
}
