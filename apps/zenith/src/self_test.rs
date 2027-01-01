//! `--self-test`: the headless smoke check the gate and CI run (DESIGN §3).
//! No window, no tray icon, no single-instance mutex, and no dialog: it may
//! run where nobody can click.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use zenith_core::DataDir;
use zenith_log::LogConfig;

use crate::startup;

/// Prints the check's name, flushed, before running it, so a hang shows
/// which check hung; then its verdict on the same line.
fn check<T>(name: &str, f: impl FnOnce() -> Result<T, String>) -> Option<T> {
    print!("self-test: {name} ... ");
    let _ = std::io::stdout().flush();
    match f() {
        Ok(value) => {
            println!("ok");
            Some(value)
        }
        Err(message) => {
            println!("FAILED: {message}");
            None
        }
    }
}

pub fn run(data_dir: Option<&Path>) -> ExitCode {
    let Some(data) = check("data folder", || {
        let app_dir = startup::exe_dir()?;
        DataDir::resolve(&app_dir, data_dir).map_err(|e| e.to_string())
    }) else {
        return ExitCode::FAILURE;
    };
    let mut ok = true;
    ok &= check("logging", || {
        let logs = data.subdir("logs").map_err(|e| e.to_string())?;
        let log = zenith_log::init(&logs, LogConfig::default(), startup::offset_source())
            .map_err(|e| e.to_string())?;
        let marker = format!("self-test marker {}", std::process::id());
        tracing::info!(target: "activity", "{marker}");
        if !log.flush(Duration::from_secs(5)) {
            return Err("the log thread did not answer within 5 s".into());
        }
        let written =
            std::fs::read_to_string(logs.join("activity.log")).map_err(|e| e.to_string())?;
        if written.contains(&marker) {
            Ok(())
        } else {
            Err(format!(
                "{} has no self-test line",
                logs.join("activity.log").display()
            ))
        }
    })
    .is_some();
    ok &= check("config and layout", || {
        // A file that is not there is the defaults; one that can't be
        // read fails, naming itself and the line. Warnings are printed
        // and pass.
        use zenith_core::{config, layout};
        let loaded =
            config::load(&data.root().join(config::CONFIG_FILE)).map_err(|e| e.to_string())?;
        let placed =
            layout::load(&data.root().join(layout::LAYOUT_FILE)).map_err(|e| e.to_string())?;
        let placed = placed.unwrap_or_default();
        for warning in loaded.warnings.iter().chain(&placed.warnings) {
            println!("self-test: warning: {warning}");
        }
        // The current skin's look and layout, when it is one of the
        // user's (docs/specs/skins-hold-the-look.md §4.1). The app shows
        // the built-in skin for one that is gone, so that passes with a
        // warning; a file of it that can't be read fails.
        use zenith_skin::store;
        let Some(id) = loaded.skin.filter(|id| !store::is_read_only(id)) else {
            return Ok(());
        };
        let skins = data.root().join(store::SKINS_FOLDER);
        let Some(folder) = store::folder(&skins, &id).filter(|folder| folder.is_dir()) else {
            println!("self-test: warning: the current skin {id} is not in the skins folder");
            return Ok(());
        };
        let said = |e: config::ConfigError| format!("{}/{id}/{e}", store::SKINS_FOLDER);
        let look = config::load(&folder.join(config::LOOK_FILE)).map_err(said)?;
        let placed = layout::load(&folder.join(layout::LAYOUT_FILE)).map_err(said)?;
        let placed = placed.unwrap_or_default();
        for warning in look.warnings.iter().chain(&placed.warnings) {
            println!("self-test: warning: {}/{id}/{warning}", store::SKINS_FOLDER);
        }
        Ok(())
    })
    .is_some();
    ok &= check("time provider", || {
        // Every built-in provider samples once; Unavailable would pass, an
        // error fails (DESIGN §3, M1 exit criteria).
        use zenith_core::provider::{Provider, SampleCtx};
        let mut p = zenith_providers::time::TimeProvider::new(
            zenith_platform_win::system::utc_offset_minutes,
        );
        let mut ctx = SampleCtx {
            now: std::time::SystemTime::now(),
        };
        match p.sample(&mut ctx).map_err(|e| e.to_string())?.first() {
            Some((
                _,
                zenith_core::value::Value::Time(_) | zenith_core::value::Value::Unavailable(_),
            )) => Ok(()),
            other => Err(format!("unexpected sample {other:?}")),
        }
    })
    .is_some();
    let sampled = check("system providers", || {
        // Twice, a second apart: rates (cpu, disk I/O, network) need two
        // readings. Hardware this PC lacks must come back as Unavailable.
        use zenith_core::provider::SampleCtx;
        use zenith_core::value::Value;
        let mut sources = crate::providers::system(&Default::default(), None);
        let mut seen = std::collections::BTreeMap::new();
        for pass in 0..2 {
            if pass == 1 {
                std::thread::sleep(Duration::from_millis(1100));
            }
            for source in &mut sources {
                let mut ctx = SampleCtx {
                    now: std::time::SystemTime::now(),
                };
                let values = source
                    .provider
                    .sample(&mut ctx)
                    .map_err(|e| format!("{}: {e}", source.key))?;
                seen.extend(values);
            }
        }
        let mut lacking = Vec::new();
        for source in &sources {
            for key in &source.keys {
                match seen.get(key) {
                    None => return Err(format!("{} never published {key}", source.key)),
                    Some(Value::Unavailable(why)) => lacking.push(format!("{key} ({why})")),
                    Some(_) => {}
                }
            }
        }
        tracing::info!(
            target: "provider",
            "self-test: {} values from {} providers; unavailable here: {}",
            seen.len(),
            sources.len(),
            if lacking.is_empty() { "none".to_owned() } else { lacking.join(", ") }
        );
        Ok(seen)
    });
    ok &= sampled.is_some();
    ok &= check("built-in widgets", || {
        // Each one drawn off-screen from what the providers just gave, as
        // the host would. A key no provider published would stay "--" for
        // ever, so it fails.
        use zenith_core::value::Value;
        let Some(mut seen) = sampled else {
            return Err("the providers gave nothing to draw".into());
        };
        // A scroller's lines and a dock's items come from the host, not a
        // provider.
        for lines in ["log.lines", "code.lines", "terminal.lines", "dock.items"] {
            if let Some(rows) = zenith_render::widgets::sample("normal", lines) {
                seen.insert(lines.into(), rows);
            }
        }
        let mut fonts = zenith_render::Fonts::bundled();
        let theme = zenith_render::Theme::nova();
        let locale = crate::definition_widget::windows_locale();
        let volume = crate::providers::system_volume().to_string();
        if let Some(why) = crate::skins::load_error() {
            return Err(format!("the built-in skin did not load: {why}"));
        }
        let letters =
            |key: &str| (key == zenith_providers::disks::LETTERS).then(|| volume.to_uppercase());
        for type_id in crate::skins::types() {
            let none = zenith_core::widget::Settings::new();
            let Some(definition) = crate::skins::definition_with(&type_id, &none, &letters) else {
                return Err(format!("{type_id} is in no skin"));
            };
            let id = definition.widget.id.clone();
            // The weather and the prayer times are asked of the internet
            // for a place, which a self-test does not do, and a map's
            // place is the host's to tell: drawn from made-up ones.
            let asked = [
                zenith_providers::weather::PREFIX,
                zenith_providers::prayer::provider::PREFIX,
                crate::place::PREFIX,
                "public_ip.",
                crate::feed::PREFIX,
            ];
            for key in definition.root.keys() {
                if let Some(made_up) = asked
                    .iter()
                    .find(|prefix| key.starts_with(**prefix))
                    .and_then(|_| zenith_render::widgets::sample("normal", &key))
                {
                    seen.insert(key, made_up);
                }
            }
            if let Some(key) = definition
                .root
                .keys()
                .iter()
                .find(|k| !seen.contains_key(*k))
            {
                return Err(format!("{id} shows {key}, which no provider published"));
            }
            let mut scene = zenith_render::Scene::new(
                definition.root,
                &mut fonts,
                &zenith_core::fonts::UserFonts::default(),
            )
            .shaped((definition.shape, definition.flip), definition.radius);
            let values = |key: &str| -> Option<Value> { seen.get(key).cloned() };
            let (width, height) = definition.size;
            let drawn = scene
                .render(
                    &mut fonts,
                    &zenith_render::Frame {
                        theme: &theme,
                        locale: &locale,
                        values: &values,
                        scale: 1.0,
                        background: theme.color(zenith_render::Token::Bg),
                        radius: definition.radius,
                        now: Duration::ZERO,
                        animations: false,
                        picture: None,
                        halo: false,
                        effects: false,
                        turning: false,
                        scrolling: false,
                    },
                    width as u32,
                    height as u32,
                )
                .ok_or_else(|| format!("{id} could not be drawn"))?;
            let inked = drawn
                .pixmap
                .pixels()
                .iter()
                .filter(|p| p.alpha() > 200)
                .count();
            if inked < 100 {
                return Err(format!("{id} drew only {inked} opaque pixels"));
            }
        }
        Ok(())
    })
    .is_some();
    ok &= check("settings pipe", || {
        // Every message the host and the window exchange crosses a real
        // local pipe and comes back as it was sent; no window is opened.
        use zenith_core::ipc::{self, Frame};
        use zenith_platform_win::ipc::Pipe;
        let name = format!("ZenithDesklet.SelfTest.{}", std::process::id());
        let server = std::sync::Arc::new(Pipe::create(&name).map_err(|e| e.to_string())?);
        let host = std::sync::Arc::clone(&server);
        let echo = std::thread::spawn(move || -> Result<(), String> {
            host.accept().map_err(|e| e.to_string())?;
            for _ in ipc::samples() {
                match ipc::read_frame(&mut &*host).map_err(|e| e.to_string())? {
                    Frame::Message(m) => {
                        ipc::write_message(&mut &*host, &m).map_err(|e| e.to_string())?
                    }
                    Frame::Snapshot(_) => return Err("an unexpected snapshot".into()),
                }
            }
            Ok(())
        });
        let client = Pipe::connect(&name).map_err(|e| e.to_string())?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        if !client.peer_runs(&exe) {
            return Err("the pipe's server is not this exe".into());
        }
        for message in ipc::samples() {
            ipc::write_message(&mut &client, &message).map_err(|e| e.to_string())?;
            match ipc::read_frame(&mut &client).map_err(|e| e.to_string())? {
                Frame::Message(back) if back == message => {}
                other => return Err(format!("sent {message:?}, got back {other:?}")),
            }
        }
        echo.join()
            .map_err(|_| "the echo thread panicked".to_string())?
    })
    .is_some();
    ok &= check("crash folder", || {
        data.subdir("crash").map(|_| ()).map_err(|e| e.to_string())
    })
    .is_some();
    println!(
        "self-test: {} ({})",
        if ok { "passed" } else { "FAILED" },
        data.root().display()
    );
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
