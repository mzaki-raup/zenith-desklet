//! The collections in the exe (docs/specs/console-runner.md §4.1): all of
//! it made up.

/// Each one's id and its file, in the order the list shows them.
pub const BUILT_IN: [(&str, &str); 9] = [
    (
        "network-scan",
        include_str!("collections/network-scan.toml"),
    ),
    ("mainframe", include_str!("collections/mainframe.toml")),
    ("satellite", include_str!("collections/satellite.toml")),
    ("vault", include_str!("collections/vault.toml")),
    ("trace", include_str!("collections/trace.toml")),
    ("exploit", include_str!("collections/exploit.toml")),
    ("admin", include_str!("collections/admin.toml")),
    ("kl-traffic", include_str!("collections/kl-traffic.toml")),
    ("cyberjaya", include_str!("collections/cyberjaya.toml")),
];

/// What New from Template… writes.
pub const TEMPLATE: &str = include_str!("template.toml");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Now, read, round};

    #[test]
    fn every_built_in_collection_is_read_without_a_word() {
        let mut commands = 0;
        for (id, text) in BUILT_IN {
            let (made, warnings) = read(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!(warnings, Vec::<String>::new(), "{id}");
            assert!(!made.description.is_empty(), "{id}");
            assert!((18..=22).contains(&made.steps.len()), "{id}");
            commands += made.steps.len();
        }
        assert!((150..=200).contains(&commands), "{commands}");
    }

    #[test]
    fn the_template_is_a_collection_that_shows_every_kind_of_answer() {
        let (made, warnings) = read(TEMPLATE).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((made.name.as_str(), warnings.len()), ("My Collection", 0));
        let kinds = [
            "text", "progress", "spinner", "counter", "hex", "table", "rain", "banner", "code",
            "wait",
        ];
        for kind in kinds {
            assert!(
                TEMPLATE.contains(&format!("{{ {kind} =")) || kind == "code",
                "{kind}"
            );
        }
        assert!(TEMPLATE.contains("code = "));
    }

    /// Nothing in them names a machine that may be somebody's: addresses are
    /// from the ranges kept for examples, names under the endings that are.
    #[test]
    fn every_address_and_name_in_them_is_made_up() {
        let mut checked = 0;
        for (id, text) in BUILT_IN {
            let (made, _) = read(text).unwrap();
            for row in round(&made, false, &Now::default(), 5) {
                let line = format!("{} {}", row.label, row.text);
                let words = line.split(|c: char| !(c.is_ascii_alphanumeric() || ".-".contains(c)));
                for word in words {
                    let word = word.trim_matches(['.', '-']);
                    let numbers: Vec<_> = word.split('.').map(str::parse::<u8>).collect();
                    if numbers.len() == 4 && numbers.iter().all(Result::is_ok) {
                        let kept = ["192.0.2.", "198.51.100.", "203.0.113.", "0.0.0.0"];
                        assert!(kept.iter().any(|k| word.starts_with(k)), "{id}: {word}");
                        checked += 1;
                    }
                    let end = word.rsplit('.').next().unwrap_or("");
                    let real = ["com", "net", "org", "my", "io", "gov", "edu", "dev"];
                    assert!(!word.contains('.') || !real.contains(&end), "{id}: {word}");
                }
                for (at, _) in line.match_indices("://") {
                    let host = line[at + 3..].split(['/', ' ']).next().unwrap_or("");
                    let kept = ["example", "test", "invalid"];
                    assert!(kept.iter().any(|end| host.ends_with(end)), "{id}: {host}");
                }
            }
        }
        assert!(checked > 20, "{checked}");
    }
}
