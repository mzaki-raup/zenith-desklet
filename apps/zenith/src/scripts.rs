//! A skin's script as a provider (docs/specs/scripts-and-permissions.md):
//! compiled and run on the worker pool, never on the UI thread, and given
//! only what its skin declared and the user approved.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::bus::Bus;
use zenith_core::provider::{Provider, ProviderError, SampleCtx};
use zenith_core::value::{Key, Value};
use zenith_providers::net::{Cancel, Net, Request};
use zenith_skin::ScriptFile;
use zenith_skin::script::{self, Script, ScriptHost};

/// The largest answer `http_get` takes (scripts-and-permissions.md §4.5).
const MAX_BODY: u64 = 64 * 1024;

/// What a script of one skin may reach.
pub struct Fns {
    /// `<skin id>/<provider id>`, for the log.
    pub name: String,
    pub bus: Arc<Bus>,
    /// `skins/<id>/assets`.
    pub assets: PathBuf,
    /// The hosts listed and approved.
    pub hosts: Vec<String>,
    /// The providers whose values `value()` gives: listed, and approved
    /// where sensitive.
    pub readable: Vec<String>,
    pub net: Arc<Net>,
}

impl ScriptHost for Fns {
    fn now(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64())
    }

    fn uptime_seconds(&self) -> f64 {
        zenith_platform_win::system::uptime().as_secs_f64()
    }

    fn value(&self, key: &str) -> Option<Value> {
        let provider = key.split('.').next().unwrap_or_default();
        self.readable
            .iter()
            .any(|allowed| allowed == provider)
            .then(|| self.bus.get(key))
            .flatten()
    }

    fn read_asset(&self, path: &str) -> Result<String, String> {
        script::read_asset(&self.assets, path)
    }

    fn http_get(&self, url: &str) -> Result<String, String> {
        script::check_url(url, &self.hosts)?;
        // No redirect: it could lead to a host that was not approved
        // (docs/specs/network.md §4.4).
        let request = Request {
            max_bytes: MAX_BODY,
            redirects: 0,
            ..Request::new(&self.name, url)
        };
        let answer = self
            .net
            .get(&request, &Cancel::new())
            .map_err(|e| e.to_string())?;
        if !(200..300).contains(&answer.status) {
            return Err(format!("the server answered {}", answer.status));
        }
        Ok(String::from_utf8_lossy(&answer.body).into_owned())
    }

    fn log(&self, line: &str) {
        tracing::info!(target: "skin", "[{}] {line}", self.name);
    }
}

/// The providers a script may read: those its skin `listed`, less the
/// sensitive ones the user has not `approved`. Never a widget's log or code
/// lines or a dock's items: the user chose those for the widget, not for a
/// skin's code.
pub fn readable(listed: &[String], approved: &[String]) -> Vec<String> {
    listed
        .iter()
        .filter(|name| {
            ![
                zenith_skin::LOG_SOURCE,
                zenith_skin::CODE_SOURCE,
                zenith_skin::TERMINAL_SOURCE,
                zenith_skin::DOCK_SOURCE,
            ]
            .contains(&name.as_str())
        })
        .filter(|name| !zenith_skin::SENSITIVE.contains(&name.as_str()) || approved.contains(name))
        .cloned()
        .collect()
}

/// The provider `<skin id>/<provider id>`.
pub struct ScriptProvider {
    name: String,
    /// `<skin id>.<provider id>.`: the only keys it may publish.
    prefix: String,
    min_interval: Duration,
    text: String,
    fns: Arc<Fns>,
    /// Compiled at the first sample, on the worker.
    script: Option<Script>,
}

impl ScriptProvider {
    pub fn new(file: ScriptFile, fns: Fns) -> Self {
        Self {
            prefix: format!("{}.", file.name.replace('/', ".")),
            name: file.name,
            min_interval: file.interval,
            text: file.text,
            fns: Arc::new(fns),
            script: None,
        }
    }

    fn stopped(&self, error: &script::ScriptError) -> ProviderError {
        let at = if error.line > 0 {
            format!(", line {}", error.line)
        } else {
            String::new()
        };
        tracing::error!(target: "skin", "the script {}{at} was stopped: {error}", self.name);
        ProviderError(format!("script stopped: {error}"))
    }
}

impl Provider for ScriptProvider {
    fn kind(&self) -> &'static str {
        "script"
    }

    fn min_interval(&self) -> Duration {
        self.min_interval
    }

    fn is_blocking(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if self.script.is_none() {
            let host: Arc<dyn ScriptHost> = Arc::clone(&self.fns) as Arc<dyn ScriptHost>;
            match Script::compile(&self.text, host) {
                Ok(script) => self.script = Some(script),
                Err(e) => return Err(self.stopped(&e)),
            }
        }
        let sampled = match &mut self.script {
            Some(script) => script.sample(),
            None => return Ok(Vec::new()),
        };
        match sampled {
            Ok(values) => Ok(values
                .into_iter()
                .map(|(name, value)| (Key::from(format!("{}{name}", self.prefix)), value))
                .collect()),
            Err(e) => Err(self.stopped(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(text: &str, readable: &[&str]) -> (ScriptProvider, Arc<Bus>) {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let fns = Fns {
            name: "mine/up".into(),
            bus: Arc::clone(&bus),
            assets: std::env::temp_dir().join("zenith-no-such-assets"),
            hosts: vec!["api.example.com".into()],
            readable: readable.iter().map(|name| (*name).to_owned()).collect(),
            // Off, so that no test asks anything outside this PC.
            net: {
                let net = Net::new();
                net.set_allowed(false);
                Arc::new(net)
            },
        };
        let file = ScriptFile {
            name: "mine/up".into(),
            interval: Duration::from_secs(5),
            text: text.into(),
        };
        (ScriptProvider::new(file, fns), bus)
    }

    fn sample(provider: &mut ScriptProvider) -> Result<Vec<(Key, Value)>, ProviderError> {
        provider.sample(&mut SampleCtx {
            now: SystemTime::now(),
        })
    }

    #[test]
    fn a_script_publishes_under_its_own_prefix_and_reads_only_what_it_may() {
        let text = "#{ load: value(\"cpu.total\"), secret: value(\"clipboard.text\"), up: uptime_seconds() > 0.0 }";
        let (mut p, bus) = provider(text, &["cpu"]);
        bus.publish(vec![
            (Key::from("cpu.total"), Value::Percent(0.5)),
            (
                Key::from("clipboard.text"),
                Value::Text(Arc::from("private")),
            ),
        ]);
        assert!(p.is_blocking());
        assert_eq!(p.min_interval(), Duration::from_secs(5));
        let mut got = sample(&mut p).expect("samples");
        got.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            got,
            vec![
                (Key::from("mine.up.load"), Value::Number(0.5)),
                // Not listed: as if it were not there.
                (
                    Key::from("mine.up.secret"),
                    Value::Unavailable(Arc::from("no value"))
                ),
                (Key::from("mine.up.up"), Value::Number(1.0)),
            ]
        );
    }

    #[test]
    fn a_sensitive_provider_not_declared_or_not_approved_is_unavailable() {
        let location = vec!["location".to_owned()];
        let city = |listed: &[String], approved: &[String]| {
            let allowed = readable(listed, approved);
            let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
            let (mut p, bus) = provider("#{ city: value(\"location.city\") }", &allowed);
            bus.publish(vec![(
                Key::from("location.city"),
                Value::Text(Arc::from("Kuala Lumpur")),
            )]);
            sample(&mut p).expect("samples").remove(0).1
        };
        let no_value = Value::Unavailable(Arc::from("no value"));
        // Not declared, whatever an approvals file says.
        assert_eq!(city(&[], &location), no_value);
        // Declared and not approved.
        assert_eq!(city(&location, &[]), no_value);
        // Declared and approved.
        assert_eq!(
            city(&location, &location),
            Value::Text(Arc::from("Kuala Lumpur"))
        );
    }

    #[test]
    fn a_stopped_script_is_an_error_of_that_sample_and_the_next_is_tried() {
        // The first sample loops for ever; the ones after it do not.
        let text = "state.n = (state.n ?? 0) + 1; if state.n == 1 { loop { } } #{ n: state.n }";
        let (mut p, _) = provider(text, &[]);
        let e = sample(&mut p).expect_err("is stopped");
        assert!(e.0.starts_with("script stopped: "), "{}", e.0);
        assert_eq!(
            sample(&mut p).expect("samples"),
            vec![(Key::from("mine.up.n"), Value::Number(2.0))]
        );
        // One that does not compile fails each time, and never panics.
        let (mut p, _) = provider("let x = ;", &[]);
        assert!(sample(&mut p).is_err());
        assert!(sample(&mut p).is_err());
        // A host that is not listed is refused; a listed one goes to the
        // fetcher, which is switched off here.
        let (mut p, _) = provider("#{ a: http_get(\"https://evil.example.com/\") }", &[]);
        assert!(
            sample(&mut p)
                .expect_err("refused")
                .0
                .contains("evil.example.com")
        );
        let (mut p, _) = provider("#{ a: http_get(\"https://api.example.com/\") }", &[]);
        assert!(
            sample(&mut p)
                .expect_err("refused")
                .0
                .contains("the network is switched off")
        );
    }
}
