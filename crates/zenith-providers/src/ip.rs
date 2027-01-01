//! `ip` and `public_ip` (docs/specs/ip.md): the addresses this PC has on
//! its own networks, which Windows gives, and the one the internet sees,
//! which a service is asked for once the user has said it may be.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value as Json;
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Table, Value};

use crate::net::{Cancel, Net, Request};
use crate::{key, unavailable};

pub const KIND: &str = "ip";
/// A table of the connected hardware adapters with an address: `name`,
/// `ipv4`, `ipv6`.
pub const LOCAL: &str = "ip.local";
/// The same of every connected adapter, virtual ones too.
pub const LOCAL_ALL: &str = "ip.local.all";

pub const PUBLIC_KIND: &str = "public_ip";
/// The address the internet sees; unavailable while it is not asked for.
pub const ADDRESS: &str = "public_ip.address";
/// The address, or why there is none, for a widget to show.
pub const SHOWN: &str = "public_ip.shown";
/// What a widget says until the user lets the address be looked up.
pub const OFF: &str = "Off in Data & Privacy";

const URL: &str = "https://get.geojs.io/v1/ip.json";
/// The answer is an address and a few braces.
const MAX_BYTES: u64 = 4 * 1024;
/// An answer this new is given again rather than asked for: a network
/// that comes and goes asks the service no more than once a minute.
const AGAIN: Duration = Duration::from_secs(60);
const UNREADABLE: &str = "the service's answer is not an address";

/// One connected adapter with an address: its Windows name, whether it
/// is hardware, and its IPv4 and IPv6 address.
pub type Adapter = (String, bool, Option<Ipv4Addr>, Option<Ipv6Addr>);

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain(KIND)
}

pub fn public_key() -> ProviderKey {
    ProviderKey::plain(PUBLIC_KIND)
}

pub struct IpProvider {
    /// `None` when Windows doesn't answer.
    read: fn() -> Option<Vec<Adapter>>,
}

impl IpProvider {
    pub fn new(read: fn() -> Option<Vec<Adapter>>) -> Self {
        Self { read }
    }
}

/// The adapters as a table, from A to Z; without `all`, the hardware ones.
fn table(adapters: &[Adapter], all: bool) -> Value {
    let text = |text: String| Value::Text(text.into());
    let rows = adapters
        .iter()
        .filter(|(_, hardware, ..)| all || *hardware)
        .take(Table::MAX_ROWS)
        .map(|(name, _, v4, v6)| {
            vec![
                text(name.clone()),
                text(v4.map(|a| a.to_string()).unwrap_or_default()),
                text(v6.map(|a| a.to_string()).unwrap_or_default()),
            ]
        })
        .collect();
    Value::Table(Arc::new(Table {
        columns: ["name", "ipv4", "ipv6"].map(Key::from).to_vec(),
        rows,
    }))
}

impl Provider for IpProvider {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    /// Windows says when an address came or went.
    fn event_driven(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let mut adapters =
            (self.read)().ok_or_else(|| ProviderError("Windows gave no adapter list".into()))?;
        adapters.sort_by_key(|(name, ..)| name.to_lowercase());
        Ok(vec![
            (key(LOCAL), table(&adapters, false)),
            (key(LOCAL_ALL), table(&adapters, true)),
        ])
    }
}

/// The address in a service's answer, `{"ip":"…"}`: nothing but an
/// address is taken.
fn parse(body: &[u8]) -> Result<IpAddr, String> {
    let json: Json = serde_json::from_slice(body).map_err(|_| UNREADABLE.to_owned())?;
    let address = json.get("ip").and_then(Json::as_str);
    address
        .and_then(|text| text.trim().parse().ok())
        .ok_or_else(|| UNREADABLE.to_owned())
}

pub struct PublicIpProvider {
    net: Arc<Net>,
    /// *Look Up My Public IP Address* of Data & Privacy.
    on: Arc<AtomicBool>,
    url: String,
    /// The last answer, and when it came. Kept in memory only.
    last: Option<(Instant, IpAddr)>,
}

impl PublicIpProvider {
    pub fn new(net: Arc<Net>, on: Arc<AtomicBool>) -> Self {
        Self::at(net, on, URL)
    }

    fn at(net: Arc<Net>, on: Arc<AtomicBool>, url: &str) -> Self {
        Self {
            net,
            on,
            url: url.to_owned(),
            last: None,
        }
    }

    fn ask(&self) -> Result<IpAddr, String> {
        let request = Request {
            max_bytes: MAX_BYTES,
            redirects: 0,
            ..Request::new(PUBLIC_KIND, &self.url)
        };
        let answer = self
            .net
            .get(&request, &Cancel::new())
            .map_err(|e| e.to_string())?;
        if !(200..300).contains(&answer.status) {
            return Err(format!("the service answered {}", answer.status));
        }
        parse(&answer.body)
    }
}

impl Provider for PublicIpProvider {
    fn kind(&self) -> &'static str {
        PUBLIC_KIND
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(5 * 60)
    }

    fn is_blocking(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if !self.on.load(Ordering::Relaxed) {
            // Nothing is asked, and what was known is forgotten.
            self.last = None;
            return Ok(vec![
                (key(ADDRESS), unavailable(OFF)),
                (key(SHOWN), Value::Text(OFF.into())),
            ]);
        }
        let address = match self.last {
            Some((when, address)) if when.elapsed() < AGAIN => address,
            _ => {
                let address = self.ask().map_err(ProviderError)?;
                self.last = Some((Instant::now(), address));
                address
            }
        };
        let text = Value::Text(address.to_string().into());
        Ok(vec![(key(ADDRESS), text.clone()), (key(SHOWN), text)])
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::net::testing::{reply, server, test_net};

    fn ctx() -> SampleCtx {
        SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        }
    }

    fn adapters() -> Option<Vec<Adapter>> {
        Some(vec![
            (
                "Wi-Fi".into(),
                true,
                Some(Ipv4Addr::new(192, 0, 2, 7)),
                Some("2001:db8::7".parse().expect("an address")),
            ),
            (
                "vEthernet (WSL)".into(),
                false,
                Some(Ipv4Addr::new(198, 51, 100, 1)),
                None,
            ),
            ("Ethernet".into(), true, None, None),
        ])
    }

    fn rows(value: &Value) -> Vec<Vec<String>> {
        let Value::Table(table) = value else {
            panic!("not a table: {value:?}");
        };
        assert_eq!(table.columns.len(), 3);
        let text = |cell: &Value| match cell {
            Value::Text(text) => text.to_string(),
            other => panic!("not a text: {other:?}"),
        };
        table
            .rows
            .iter()
            .map(|row| row.iter().map(text).collect())
            .collect()
    }

    #[test]
    fn the_hardware_adapters_are_one_table_and_all_of_them_another_from_a_to_z() {
        let mut provider = IpProvider::new(adapters);
        assert!(provider.event_driven());
        let values = provider.sample(&mut ctx()).expect("sampled");
        assert_eq!(&*values[0].0, LOCAL);
        assert_eq!(
            rows(&values[0].1),
            [
                vec!["Ethernet", "", ""],
                vec!["Wi-Fi", "192.0.2.7", "2001:db8::7"]
            ]
        );
        assert_eq!(&*values[1].0, LOCAL_ALL);
        assert_eq!(
            rows(&values[1].1)[1],
            ["vEthernet (WSL)", "198.51.100.1", ""]
        );
        // Windows not answering is a fault, not an empty table.
        assert!(IpProvider::new(|| None).sample(&mut ctx()).is_err());
        assert_eq!(rows(&table(&[], true)), Vec::<Vec<String>>::new());
    }

    #[test]
    fn only_an_address_is_taken_from_an_answer() {
        let v4: IpAddr = Ipv4Addr::new(203, 0, 113, 9).into();
        assert_eq!(parse(br#"{"ip":"203.0.113.9"}"#), Ok(v4));
        assert_eq!(
            parse(br#"{"ip":" 2001:db8::1 "}"#),
            Ok("2001:db8::1".parse().expect("an address"))
        );
        for bad in [
            &br#"{"ip":"203.0.113.9<script>"}"#[..],
            br#"{"ip":203}"#,
            br#"{"address":"203.0.113.9"}"#,
            b"203.0.113.9",
            b"",
        ] {
            assert_eq!(parse(bad), Err(UNREADABLE.to_owned()));
        }
    }

    #[test]
    fn switched_off_nothing_is_asked_and_the_widget_says_so() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", br#"{"ip":"203.0.113.9"}"#));
        let on = Arc::new(AtomicBool::new(false));
        let net = Arc::new(test_net());
        let mut provider = PublicIpProvider::at(Arc::clone(&net), Arc::clone(&on), &address);
        let values = provider.sample(&mut ctx()).expect("sampled");
        assert_eq!(values[0], (key(ADDRESS), unavailable(OFF)));
        assert_eq!(values[1], (key(SHOWN), Value::Text(OFF.into())));
        assert!(requests.try_recv().is_err());
        assert!(net.asked().is_empty());

        // Switched on it is asked once, and not again within the minute.
        on.store(true, Ordering::Relaxed);
        let shown = Value::Text("203.0.113.9".into());
        for _ in 0..2 {
            let values = provider.sample(&mut ctx()).expect("sampled");
            assert_eq!(values[0], (key(ADDRESS), shown.clone()));
            assert_eq!(values[1], (key(SHOWN), shown.clone()));
        }
        assert!(requests.recv().expect("asked").starts_with("GET / "));
        assert!(requests.try_recv().is_err());
        assert_eq!(net.asked()[0].who, PUBLIC_KIND);

        // Off again, what was known is gone.
        on.store(false, Ordering::Relaxed);
        assert_eq!(
            provider.sample(&mut ctx()).expect("sampled")[0].1,
            unavailable(OFF)
        );
        assert!(provider.last.is_none());
    }

    #[test]
    fn an_answer_that_is_not_an_address_and_a_switch_are_faults_that_name_no_address() {
        let (address, _requests) = server(|s, _| reply(s, "200 OK", "", br#"{"ip":"nope"}"#));
        let on = Arc::new(AtomicBool::new(true));
        let net = Arc::new(test_net());
        let mut provider = PublicIpProvider::at(Arc::clone(&net), on, &address);
        let said =
            |provider: &mut PublicIpProvider| provider.sample(&mut ctx()).expect_err("a fault").0;
        assert_eq!(said(&mut provider), UNREADABLE);
        net.set_off(&[PUBLIC_KIND.to_owned()]);
        assert_eq!(
            said(&mut provider),
            "the service is switched off in Data & Privacy"
        );
        net.set_allowed(false);
        assert_eq!(said(&mut provider), "the network is switched off");
    }
}
