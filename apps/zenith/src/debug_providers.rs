//! Debug builds only: `ZENITH_DEBUG_PROVIDERS=1` shows a widget with what
//! every system provider publishes (docs/specs/providers.md) in place of
//! the clock, to compare with Task Manager before the System Monitor
//! widget exists.

use std::sync::Arc;
use std::time::Instant;

use zenith_core::bus::Bus;
use zenith_core::config::Appearance;
use zenith_core::fonts::UserFonts;
use zenith_core::format::Locale;
use zenith_core::value::Key;
use zenith_platform_win::system;
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_render::{
    Element, Fonts, Graph, GraphStyle, Group, Kind, Layout, Scene, Text, Theme, Token,
};

use crate::definition_widget::{global_theme, windows_time_format};

/// The widget's size in DIPs.
const SIZE: (f32, f32) = (460.0, 340.0);

pub struct DebugProviders {
    bus: Arc<Bus>,
    fonts: Fonts,
    scene: Scene,
    appearance: Appearance,
    theme: Theme,
    locale: Locale,
    started: Instant,
}

/// The debug widget, if the variable asks for it.
pub fn from_env(
    bus: &Arc<Bus>,
    appearance: Appearance,
    user_fonts: &UserFonts,
) -> Option<DebugProviders> {
    std::env::var_os("ZENITH_DEBUG_PROVIDERS")?;
    tracing::warn!(target: "render", "debug: showing the system providers in place of the clock");
    let mut fonts = Fonts::new(
        Box::new(zenith_platform_win::fonts::family_files),
        user_fonts.emoji,
    );
    let scene = Scene::new(elements(), &mut fonts, user_fonts);
    Some(DebugProviders {
        bus: Arc::clone(bus),
        fonts,
        scene,
        appearance,
        theme: global_theme(&appearance),
        locale: Locale {
            time: windows_time_format(),
            short_date: system::short_date_format()
                .unwrap_or_else(|| Locale::fallback().short_date),
        },
        started: Instant::now(),
    })
}

fn line(format: &str) -> Element {
    // The formats are written here, a few lines down.
    let mut text = Text::new(format).expect("a valid format");
    text.size = 13.0;
    Element::new(Kind::Text(text))
}

fn elements() -> Element {
    let volume = std::env::var("SystemDrive")
        .ok()
        .and_then(|drive| drive.chars().next())
        .unwrap_or('C')
        .to_ascii_lowercase();
    let disk = format!(
        "Disk {{disks.letters}}   {}: {{disks.{volume}.used:bytes}} / {{disks.{volume}.total:bytes}}   Free {{disks.{volume}.free:bytes}}   {{disks.{volume}.percent:.1}}%",
        volume.to_ascii_uppercase()
    );
    let mut children = vec![
        line("CPU {cpu.total:.0}%   Cores {cpu.cores:.0}   Core 0 {cpu.core.0:.0}%"),
        line(
            "Memory {memory.used:bytes} / {memory.total:bytes}   {memory.percent:.0}%   Available {memory.available:bytes}",
        ),
        line("GPU {gpu.percent:.0}%   {gpu.name}"),
        line(
            "GPU Memory {gpu.memory.used:bytes} / {gpu.memory.total:bytes}   {gpu.memory.percent:.0}%",
        ),
        line(&disk),
        line("Disk I/O   Read {diskio.read:rate}   Write {diskio.write:rate}"),
        line("Network   Down {network.down:rate}   Up {network.up:rate}"),
        line("Received {network.received:bytes}   Sent {network.sent:bytes}   {network.adapters}"),
        line("Battery {battery.percent:.0}%   {battery.state}   Left {battery.seconds:duration}"),
        line("Volume {audio.volume:.0}%   Muted {audio.muted:.0}   Peak {audio.peak:.0}%"),
    ];
    for bind in ["cpu.history", "network.down.history"] {
        children.push(Element::new(Kind::Graph(Graph {
            bind: Some(Key::from(bind)),
            style: GraphStyle::Area,
            color: Token::Accent,
            ..Graph::default()
        })));
    }
    Element::new(Kind::Group(Group {
        layout: Layout::Column,
        padding: 12.0,
        gap: 4.0,
        children,
    }))
}

impl WidgetContent for DebugProviders {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        let scale = dpi as f32 / 96.0;
        let bus = &self.bus;
        let values = |key: &str| bus.get(key);
        let drawn = self.scene.render(
            &mut self.fonts,
            &zenith_render::Frame {
                theme: &self.theme,
                locale: &self.locale,
                values: &values,
                scale,
                background: self.theme.color(Token::Bg),
                radius: 0.0,
                now: self.started.elapsed(),
                animations: false,
                picture: None,
                halo: false,
                effects: false,
                turning: false,
                scrolling: false,
            },
            (SIZE.0 * scale).round() as u32,
            (SIZE.1 * scale).round() as u32,
        );
        Tick {
            frame: drawn
                .filter(|drawn| redraw || drawn.changed.is_some())
                .map(|drawn| Frame {
                    width: drawn.pixmap.width(),
                    height: drawn.pixmap.height(),
                    rgba: drawn.pixmap.data(),
                }),
            next: None,
        }
    }

    fn snap(
        &mut self,
        proposed: PxRect,
        _work_area: PxRect,
        _others: &[PxRect],
        _dpi: u32,
    ) -> PxRect {
        proposed
    }

    fn locale_changed(&mut self) {}

    fn colors_changed(&mut self) {
        self.theme = global_theme(&self.appearance);
    }
}
