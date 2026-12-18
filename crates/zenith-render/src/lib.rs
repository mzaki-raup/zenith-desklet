//! Widget drawing with `tiny-skia` and `cosmic-text` into off-screen pixel
//! buffers (DESIGN §2, §13). No Windows dependencies: the platform layer
//! presents what this crate draws.

pub mod clock;
mod element;
pub mod text;
pub mod theme;

pub use clock::ClockRenderer;
pub use element::{
    Align, ArcMeter, Area, Bar, Direction, Element, Fit, Frame, Graph, GraphStyle, Group,
    Histogram, Image, Kind, Layout, Length, Scene, Text,
};
pub use text::{Face, FontNotice, Fonts, Line, LocateSystemFont};
pub use theme::{Overrides, Theme, Thresholds, Token};
