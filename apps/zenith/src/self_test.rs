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
    ok &= check("system providers", || {
        // Twice, a second apart: rates (cpu, disk I/O, network) need two
        // readings. Hardware this PC lacks must come back as Unavailable.
        use zenith_core::provider::SampleCtx;
        use zenith_core::value::Value;
        let mut sources = crate::providers::system();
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
        Ok(())
    })
    .is_some();
    ok &= check("clock widget", || {
        // Rendered off-screen, as the host would, in Windows' time format.
        let format = crate::clock_widget::windows_time_format();
        let mut fonts = zenith_render::Fonts::bundled();
        let face = fonts.face(
            &zenith_core::fonts::FontId::Default,
            zenith_core::fonts::Role::WidgetDisplay,
        );
        let theme = zenith_render::Theme::nova();
        let mut clock =
            zenith_render::ClockRenderer::new(&mut fonts, &theme, 1.0, &format.widest(), &face);
        let frame = clock.render(
            &mut fonts,
            &theme,
            &format.format(12, 34, 56),
            zenith_render::Token::Accent,
        );
        let inked = frame.pixels().iter().filter(|p| p.alpha() > 200).count();
        if inked > 100 {
            Ok(())
        } else {
            Err(format!("the clock drew only {inked} opaque pixels"))
        }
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
