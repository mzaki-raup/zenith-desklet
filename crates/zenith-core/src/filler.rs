//! What is drawn in the room a panel's shape leaves between its edge and
//! what the widget shows (docs/specs/edge-fillers.md): what the user chose,
//! for every widget and for one.

/// The setting of an instance that holds its own filler; `default` in it
/// follows the app's.
pub const EDGE_FILLER: &str = "edge_filler";

/// One drawing for the room at a panel's edge. Never more than one at a
/// time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Filler {
    /// The room stays empty.
    #[default]
    None,
    // Patterns.
    Dots,
    Hatching,
    Grid,
    Honeycomb,
    Waves,
    // Geometry.
    Triangles,
    Rings,
    PlusMarks,
    Diamonds,
    // Wireframe objects.
    WireCubes,
    WireGems,
    WirePyramids,
    // Tech read-outs.
    Binary,
    BarCode,
    RulerTicks,
    Radar,
    // And the rest.
    Circuit,
    Constellation,
    Stardust,
    Shards,
}

impl Filler {
    /// `None`, then each kind's own together.
    pub const ALL: [Self; 21] = [
        Self::None,
        Self::Dots,
        Self::Hatching,
        Self::Grid,
        Self::Honeycomb,
        Self::Waves,
        Self::Triangles,
        Self::Rings,
        Self::PlusMarks,
        Self::Diamonds,
        Self::WireCubes,
        Self::WireGems,
        Self::WirePyramids,
        Self::Binary,
        Self::BarCode,
        Self::RulerTicks,
        Self::Radar,
        Self::Circuit,
        Self::Constellation,
        Self::Stardust,
        Self::Shards,
    ];

    /// The value written to the files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Dots => "dots",
            Self::Hatching => "hatching",
            Self::Grid => "grid",
            Self::Honeycomb => "honeycomb",
            Self::Waves => "waves",
            Self::Triangles => "triangles",
            Self::Rings => "rings",
            Self::PlusMarks => "plus-marks",
            Self::Diamonds => "diamonds",
            Self::WireCubes => "wire-cubes",
            Self::WireGems => "wire-gems",
            Self::WirePyramids => "wire-pyramids",
            Self::Binary => "binary",
            Self::BarCode => "bar-code",
            Self::RulerTicks => "ruler-ticks",
            Self::Radar => "radar",
            Self::Circuit => "circuit",
            Self::Constellation => "constellation",
            Self::Stardust => "stardust",
            Self::Shards => "shards",
        }
    }

    /// Reads what [`Self::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.as_str() == text)
    }

    /// Its name in the settings window.
    pub fn title(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Dots => "Dot Grid",
            Self::Hatching => "Hatching",
            Self::Grid => "Fine Grid",
            Self::Honeycomb => "Honeycomb",
            Self::Waves => "Waves",
            Self::Triangles => "Triangles",
            Self::Rings => "Rings",
            Self::PlusMarks => "Plus Marks",
            Self::Diamonds => "Diamonds",
            Self::WireCubes => "Wire Cubes",
            Self::WireGems => "Wire Gems",
            Self::WirePyramids => "Wire Pyramids",
            Self::Binary => "Binary",
            Self::BarCode => "Bar Code",
            Self::RulerTicks => "Ruler Ticks",
            Self::Radar => "Radar",
            Self::Circuit => "Circuit Traces",
            Self::Constellation => "Constellation",
            Self::Stardust => "Stardust",
            Self::Shards => "Shards",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filler_is_read_back_from_its_word_and_has_its_own_name() {
        for filler in Filler::ALL {
            assert_eq!(Filler::parse(filler.as_str()), Some(filler));
        }
        let mut names: Vec<_> = Filler::ALL.iter().map(|f| f.title()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Filler::ALL.len());
        assert_eq!(Filler::default(), Filler::None);
        assert_eq!(Filler::parse("default"), None);
    }
}
