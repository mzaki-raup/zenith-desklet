//! Widget drawing with `tiny-skia` and `cosmic-text` into off-screen pixel
//! buffers (DESIGN §2, §13). No Windows dependencies: the platform layer
//! presents what this crate draws.

pub mod backdrop;
mod element;
pub mod entrance;
mod frame_clock;
pub mod hiding;
pub mod icon_look;
pub mod svg;
pub mod text;
pub mod theme;
pub mod widgets;
pub mod window_effect;

pub use element::{
    Align, Anim, Animate, ArcMeter, Area, Bar, Brackets, Card, CarriedOff, Chart, ChartStyle,
    Clicked, Code, Column, Compass, Console, Cursor, DataTable, Dial, Direction, Dock, DockClick,
    DockHover, DockMark, DockRow, DockTint, Drawn, Ease, Edge, Effect, Element, Fit, FolderCards,
    FolderEntry, FolderHit, FolderView, Frame, Gauge, Glow, Glyph, Graph, GraphStyle, Group,
    Histogram, Icon, Image, Kind, LARGEST, Larger, Layout, Length, LetGo, Map, Mark, MarkLine,
    Motion, Opening, Palette, Pin, Playing, Scene, Scenery, Shape, SkyLook, Slice, Spread,
    Terminal, Text, Ticker, Tint, Vista, Wireframe, dock_rows, dusk, grips, outline, sun,
};
pub use frame_clock::{ClockEvent, FrameClock};
pub use text::{Face, FontNotice, Fonts, Line, LocateSystemFont};
pub use theme::{Overrides, Theme, Thresholds, Token};
pub use widgets::{Action, ColorChoice, Definition, Looks, Number, Source, Switch, TextChoice};
