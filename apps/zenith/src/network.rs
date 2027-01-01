//! Which adapter each Network widget counts (docs/specs/widgets.md,
//! FEAT-0118): all of them together, or one the user chose. One adapter's
//! values are keyed by its name, so that two widgets of one adapter share
//! them; a widget finds its own through a key of its instance, which says
//! where to look.

use zenith_core::ipc;
use zenith_core::value::{Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_render::Definition;

pub use zenith_providers::network::{NAMES, PREFIX};

pub const KIND: &str = "network";
/// The adapter of a Network widget: what there is to choose is what this
/// PC has, so no skin lists it. Empty or absent for them all.
pub const ADAPTER: &str = "adapter";

/// Where the instance `id` is told what its traffic's keys start with.
pub fn at_key(id: &str) -> Key {
    Key::from(format!("network-at.{id}"))
}

pub fn is_network(definition: &Definition) -> bool {
    definition.sources.iter().any(|source| source.kind == KIND)
}

/// The adapter an instance with `settings` counts; empty for them all.
pub fn adapter_of(settings: &Settings) -> String {
    match settings.get(ADAPTER) {
        Some(Setting::Text(name)) => name.clone(),
        _ => String::new(),
    }
}

/// What there is to choose: All, then the connected adapters `listed`
/// names (a line each) from A to Z, and the one it has now even when it
/// is not connected.
pub fn choice(now: &str, listed: Option<Value>) -> ipc::ChoiceInfo {
    let mut names: Vec<String> = match &listed {
        Some(Value::Text(lines)) => lines.lines().map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    if !now.is_empty() && !names.iter().any(|name| name == now) {
        names.push(now.to_owned());
    }
    names.sort_by_key(|name| name.to_lowercase());
    let current = names.iter().position(|name| name == now);
    let mut options = vec!["All".to_owned()];
    options.extend(names);
    ipc::ChoiceInfo {
        setting: ADAPTER.into(),
        title: "Adapter".into(),
        current: current.map_or(0, |n| n + 1) as u8,
        options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_comes_first_then_the_adapters_from_a_to_z() {
        let listed = Some(Value::Text("Wi-Fi\nEthernet".into()));
        let choice = choice("Wi-Fi", listed.clone());
        assert_eq!(choice.options, ["All", "Ethernet", "Wi-Fi"]);
        assert_eq!(choice.current, 2);
        assert_eq!(super::choice("", listed.clone()).current, 0);
        // One that was switched off is still what the widget has.
        let gone = super::choice("Dock LAN", listed);
        assert_eq!(gone.options, ["All", "Dock LAN", "Ethernet", "Wi-Fi"]);
        assert_eq!(gone.current, 1);
        // Nothing connected, or nobody asked yet.
        assert_eq!(super::choice("", None).options, ["All"]);
    }
}
