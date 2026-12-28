//! The sandbox a skin's script runs in (docs/specs/scripts-and-permissions.md,
//! ADR-036): a Rhai engine with limits, and no way to the machine but the
//! functions a [`ScriptHost`] gives. A script is the body of one sample: it
//! is run each time, its last expression is the map of what it publishes,
//! and the map `state` is kept between runs.

use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rhai::{AST, Dynamic, Engine, EvalAltResult, Scope};
use zenith_core::value::{Key, Table, Value};

/// The limits of the spec's §4.3.
pub const MAX_OPERATIONS: u64 = 50_000;
pub const MAX_CALL_DEPTH: usize = 32;
pub const MAX_EXPR_DEPTH: usize = 64;
pub const MAX_STRING: usize = 16 * 1024;
pub const MAX_ENTRIES: usize = 4096;
pub const MAX_VARIABLES: usize = 256;
/// What `state` may hold from one sample to the next, in bytes of its
/// texts and names, with 16 for each other value. Rhai checks a value's
/// size where it is made, not a map as it gains a key, so this is ours.
pub const MAX_STATE: usize = 256 * 1024;
/// How long one sample may run, and how long once it has called `http_get`.
pub const MAX_TIME: Duration = Duration::from_millis(250);
pub const MAX_TIME_FETCHING: Duration = Duration::from_secs(10);
/// The largest script file.
pub const MAX_SCRIPT: usize = 64 * 1024;
/// The largest file `read_asset` gives.
pub const MAX_ASSET: u64 = 256 * 1024;
/// What one sample may publish.
pub const MAX_VALUES: usize = 32;
pub const MAX_NAME: usize = 48;
pub const MAX_TEXT: usize = 4 * 1024;
pub const MAX_SERIES: usize = 512;
/// The most rows of a table a script publishes, and the longest text in
/// one of its cells, in characters.
pub const MAX_ROWS: usize = 256;
pub const MAX_CELL: usize = 512;
/// `log` lines: their length, and how many a minute.
pub const MAX_LOG_LINE: usize = 200;
pub const MAX_LOG_LINES: u32 = 10;

/// What the app gives a script. Every call is the host's to refuse: it
/// knows what the skin declared and what the user approved.
pub trait ScriptHost: Send + Sync {
    /// Seconds since 1970-01-01 UTC.
    fn now(&self) -> f64;
    /// Seconds since Windows started.
    fn uptime_seconds(&self) -> f64;
    /// The bus's value of `key`, if the skin may read it.
    fn value(&self, key: &str) -> Option<Value>;
    /// The text of a file under the skin's `assets/` ([`read_asset`]).
    fn read_asset(&self, path: &str) -> Result<String, String>;
    /// The body of an HTTPS GET, after [`check_url`].
    fn http_get(&self, url: &str) -> Result<String, String>;
    /// One line for `logs/skin.log`, already cut to length and rate.
    fn log(&self, line: &str);
}

/// Why a script did not compile or a sample gave nothing.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ScriptError {
    /// The line of the script, from 1; 0 when there is none to name.
    pub line: usize,
    pub message: String,
}

impl ScriptError {
    fn plain(message: impl Into<String>) -> Self {
        Self {
            line: 0,
            message: message.into(),
        }
    }
}

/// A percentage a script made with `percent(x)`.
#[derive(Clone, Copy)]
struct Percent(f32);

/// What the engine's functions share with [`Script::sample`].
struct Shared {
    /// When the running sample is stopped.
    deadline: Mutex<Instant>,
    /// Whether the running sample called `http_get`.
    fetched: AtomicBool,
    /// The minute being counted and the `log` lines in it.
    logged: Mutex<(Instant, u32)>,
}

/// A compiled script, ready to sample.
pub struct Script {
    engine: Engine,
    ast: AST,
    scope: Scope<'static>,
    shared: Arc<Shared>,
}

impl Script {
    /// Compiles `text`. Nothing of it runs until [`Script::sample`].
    pub fn compile(text: &str, host: Arc<dyn ScriptHost>) -> Result<Self, ScriptError> {
        if text.len() > MAX_SCRIPT {
            return Err(ScriptError::plain(format!(
                "the script is larger than {} KiB",
                MAX_SCRIPT / 1024
            )));
        }
        let now = Instant::now();
        let shared = Arc::new(Shared {
            deadline: Mutex::new(now),
            fetched: AtomicBool::new(false),
            logged: Mutex::new((now, 0)),
        });
        let engine = engine(host, &shared);
        let ast = engine.compile(text).map_err(|e| ScriptError {
            line: e.position().line().unwrap_or(0),
            message: e.to_string(),
        })?;
        let mut scope = Scope::new();
        scope.push("state", rhai::Map::new());
        Ok(Self {
            engine,
            ast,
            scope,
            shared,
        })
    }

    /// Runs the script once and gives what it publishes, by name. An error
    /// leaves `state` as the script left it.
    pub fn sample(&mut self) -> Result<Vec<(String, Value)>, ScriptError> {
        self.shared.fetched.store(false, Ordering::SeqCst);
        *lock(&self.shared.deadline) = Instant::now() + MAX_TIME;
        let result = self
            .engine
            .eval_ast_with_scope::<Dynamic>(&mut self.scope, &self.ast);
        // Only `state` outlives a run, and only so much of it.
        self.scope.rewind(1);
        let kept = self.scope.get("state").map_or(0, size_of);
        if kept > MAX_STATE {
            self.scope.set_value("state", rhai::Map::new());
            return Err(ScriptError::plain(format!(
                "kept more than {} KiB in state; state was emptied",
                MAX_STATE / 1024
            )));
        }
        let map = result.map_err(|e| error_of(&e))?;
        let Some(map) = map.try_cast::<rhai::Map>() else {
            return Err(ScriptError::plain(
                "the script must end with a map of what it publishes, like #{ text: \"…\" }",
            ));
        };
        if map.len() > MAX_VALUES {
            return Err(ScriptError::plain(format!(
                "a sample publishes {MAX_VALUES} values at most; this one has {}",
                map.len()
            )));
        }
        map.into_iter()
            .map(|(name, value)| {
                if !valid_name(&name) {
                    return Err(ScriptError::plain(format!(
                        "{name:?} is not a name a value can have: a-z, 0-9, _ and ., {MAX_NAME} characters at most"
                    )));
                }
                let value = value_of(value).map_err(|why| {
                    ScriptError::plain(format!("the value of {name} {why}"))
                })?;
                Ok((name.to_string(), value))
            })
            .collect()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The engine with its limits and the host's functions, and nothing else.
fn engine(host: Arc<dyn ScriptHost>, shared: &Arc<Shared>) -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_OPERATIONS);
    engine.set_max_call_levels(MAX_CALL_DEPTH);
    engine.set_max_expr_depths(MAX_EXPR_DEPTH, MAX_EXPR_DEPTH);
    engine.set_max_string_size(MAX_STRING);
    engine.set_max_array_size(MAX_ENTRIES);
    engine.set_max_map_size(MAX_ENTRIES);
    engine.set_max_variables(MAX_VARIABLES);
    engine.disable_symbol("eval");
    // `print` and `debug` would write to the console.
    engine.on_print(|_| {});
    engine.on_debug(|_, _, _| {});

    let timed = Arc::clone(shared);
    engine.on_progress(move |operations| {
        // The clock is read every 256 operations, not at each one.
        if operations % 256 == 0 && Instant::now() > *lock(&timed.deadline) {
            let limit = if timed.fetched.load(Ordering::SeqCst) {
                MAX_TIME_FETCHING
            } else {
                MAX_TIME
            };
            return Some(format!("ran longer than {} ms", limit.as_millis()).into());
        }
        None
    });

    engine.register_type_with_name::<Percent>("percent");
    engine.register_fn("percent", |x: f64| Percent(x.clamp(0.0, 1.0) as f32));
    engine.register_fn("percent", |x: i64| {
        Percent((x as f64).clamp(0.0, 1.0) as f32)
    });

    let h = Arc::clone(&host);
    engine.register_fn("now", move || h.now());
    let h = Arc::clone(&host);
    engine.register_fn("uptime_seconds", move || h.uptime_seconds());
    let h = Arc::clone(&host);
    engine.register_fn("value", move |key: &str| {
        h.value(key).map_or(Dynamic::UNIT, dynamic_of)
    });
    let h = Arc::clone(&host);
    engine.register_fn(
        "read_asset",
        move |path: &str| -> Result<String, Box<EvalAltResult>> {
            h.read_asset(path).map_err(Into::into)
        },
    );
    let h = Arc::clone(&host);
    let fetching = Arc::clone(shared);
    engine.register_fn(
        "http_get",
        move |url: &str| -> Result<String, Box<EvalAltResult>> {
            // The first fetch gives the sample the network's time. The rest
            // share it: a script that asks again and again still ends.
            if !fetching.fetched.swap(true, Ordering::SeqCst) {
                *lock(&fetching.deadline) = Instant::now() + MAX_TIME_FETCHING;
            }
            let mut body = h.http_get(url)?;
            if body.len() > MAX_STRING {
                let mut end = MAX_STRING;
                while !body.is_char_boundary(end) {
                    end -= 1;
                }
                body.truncate(end);
            }
            Ok(body)
        },
    );
    let logging = Arc::clone(shared);
    engine.register_fn("log", move |text: &str| {
        let mut logged = lock(&logging.logged);
        if logged.0.elapsed() >= Duration::from_secs(60) {
            *logged = (Instant::now(), 0);
        }
        if logged.1 < MAX_LOG_LINES {
            logged.1 += 1;
            let line: String = text.chars().take(MAX_LOG_LINE).collect();
            host.log(&line);
        }
    });
    engine
}

/// How much `value` holds, as [`MAX_STATE`] counts it.
fn size_of(value: &Dynamic) -> usize {
    if let Some(map) = value.read_lock::<rhai::Map>() {
        return map
            .iter()
            .map(|(name, value)| name.len() + size_of(value))
            .sum::<usize>()
            + 16;
    }
    if let Some(array) = value.read_lock::<rhai::Array>() {
        return array.iter().map(size_of).sum::<usize>() + 16;
    }
    if let Some(text) = value.read_lock::<rhai::ImmutableString>() {
        return text.len() + 16;
    }
    16
}

/// A script's error, with its line and without Rhai's own type names.
fn error_of(error: &EvalAltResult) -> ScriptError {
    let message = match error {
        EvalAltResult::ErrorTooManyOperations(_) => {
            format!("did more than {MAX_OPERATIONS} operations in one sample")
        }
        EvalAltResult::ErrorStackOverflow(_) => {
            format!("called functions more than {MAX_CALL_DEPTH} deep")
        }
        EvalAltResult::ErrorTerminated(why, _) => why.to_string(),
        other => other.to_string(),
    };
    ScriptError {
        line: error.position().line().unwrap_or(0),
        message,
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'.')
}

/// What a script returned for one name, as a bus value.
fn value_of(value: Dynamic) -> Result<Value, String> {
    if value.is_unit() {
        return Ok(Value::Unavailable(Arc::from("no value")));
    }
    if let Ok(n) = value.as_int() {
        return Ok(Value::Number(n as f64));
    }
    if let Ok(n) = value.as_float() {
        return Ok(Value::Number(n));
    }
    if let Ok(on) = value.as_bool() {
        return Ok(Value::Number(if on { 1.0 } else { 0.0 }));
    }
    if value.is_string() {
        let text = value.into_string().unwrap_or_default();
        if text.len() > MAX_TEXT {
            return Err(format!("is longer than {} KiB", MAX_TEXT / 1024));
        }
        return Ok(Value::Text(Arc::from(text)));
    }
    if value.is_array() {
        let array = value.into_array().unwrap_or_default();
        // Rows, each a map of its cells; an empty array stays a series.
        if array.first().is_some_and(Dynamic::is_map) {
            return table_of(array);
        }
        if array.len() > MAX_SERIES {
            return Err(format!("has more than {MAX_SERIES} numbers"));
        }
        let numbers: Option<Vec<f32>> = array
            .iter()
            .map(|n| {
                n.as_float()
                    .ok()
                    .or_else(|| n.as_int().ok().map(|n| n as f64))
                    .map(|n| n as f32)
            })
            .collect();
        return numbers
            .map(|numbers| Value::Series(Arc::from(numbers)))
            .ok_or_else(|| "is an array that holds something other than numbers".to_owned());
    }
    match value.try_cast::<Percent>() {
        Some(Percent(part)) => Ok(Value::Percent(part)),
        None => Err("is not a number, a text, a list of numbers or a percent".to_owned()),
    }
}

/// An array of maps as a table: the first row's keys are the columns, and
/// a key a later row lacks is an empty cell.
fn table_of(rows: rhai::Array) -> Result<Value, String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("has more than {MAX_ROWS} rows"));
    }
    let mut table = Table::default();
    for (n, row) in rows.into_iter().enumerate() {
        let Some(mut cells) = row.try_cast::<rhai::Map>() else {
            return Err("is an array that holds maps and something else".to_owned());
        };
        if n == 0 {
            if cells.len() > Table::MAX_COLUMNS {
                return Err(format!("has more than {} columns", Table::MAX_COLUMNS));
            }
            table.columns = cells.keys().map(|key| Key::from(key.as_str())).collect();
        }
        let mut row = Vec::with_capacity(table.columns.len());
        for column in &table.columns {
            let cell = match cells.remove(&**column) {
                None => Value::Text(Arc::from("")),
                Some(cell) if cell.is_array() || cell.is_map() => {
                    return Err(format!("has a list or a map in the cell {column}"));
                }
                Some(cell) => value_of(cell)?,
            };
            if matches!(&cell, Value::Text(text) if text.chars().count() > MAX_CELL) {
                return Err(format!("has a cell of more than {MAX_CELL} characters"));
            }
            row.push(cell);
        }
        table.rows.push(row);
    }
    Ok(Value::Table(Arc::new(table)))
}

/// A bus value as a script sees it; what it cannot hold is `()`.
fn dynamic_of(value: Value) -> Dynamic {
    match value {
        Value::Number(n) => n.into(),
        Value::Percent(part) => f64::from(part).into(),
        Value::Text(text) => text.to_string().into(),
        Value::Series(series) => series
            .iter()
            .map(|n| Dynamic::from(f64::from(*n)))
            .collect::<rhai::Array>()
            .into(),
        Value::Image(_)
        | Value::Time(_)
        | Value::Record(_)
        | Value::Table(_)
        | Value::Unavailable(_) => Dynamic::UNIT,
    }
}

/// The text of `path` under `assets`, a skin's `assets/` folder: a
/// relative path with `/`, to a regular file, through no link and never
/// out of the folder.
pub fn read_asset(assets: &Path, path: &str) -> Result<String, String> {
    let refused = || format!("{path:?} is not a path inside the skin's assets folder");
    if path.is_empty() || path.contains(['\\', ':']) {
        return Err(refused());
    }
    let mut file = assets.to_path_buf();
    for part in Path::new(path).components() {
        let Component::Normal(name) = part else {
            return Err(refused());
        };
        file.push(name);
        // A link anywhere on the way could lead out of the folder.
        let meta =
            std::fs::symlink_metadata(&file).map_err(|_| format!("assets/{path} is not there"))?;
        if meta.file_type().is_symlink() {
            return Err(refused());
        }
    }
    let meta = std::fs::metadata(&file).map_err(|e| format!("assets/{path}: {e}"))?;
    if !meta.is_file() {
        return Err(format!("assets/{path} is not a file"));
    }
    if meta.len() > MAX_ASSET {
        return Err(format!(
            "assets/{path} is larger than {} KiB",
            MAX_ASSET / 1024
        ));
    }
    std::fs::read_to_string(&file).map_err(|e| format!("assets/{path}: {e}"))
}

/// The host of `url` if `http_get` may fetch it: HTTPS, no user or
/// password, the default port, and a host among `allowed` (lower case).
pub fn check_url(url: &str, allowed: &[String]) -> Result<String, String> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err("http_get fetches https:// addresses only".to_owned());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err("an address with a user or a password in it is not fetched".to_owned());
    }
    let host = match authority.split_once(':') {
        None => authority,
        Some((host, "443")) => host,
        Some(_) => return Err("only the default port, 443, is fetched".to_owned()),
    };
    let host = host.to_ascii_lowercase();
    let named = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.');
    if !named {
        return Err(format!("{authority:?} is not a host name"));
    }
    if allowed.iter().any(|a| a.eq_ignore_ascii_case(&host)) {
        Ok(host)
    } else {
        Err(format!(
            "{host} is not a host this skin may reach: it must be listed under [permissions] network and approved"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A host that gives fixed answers and keeps what was logged.
    #[derive(Default)]
    struct Fixed {
        lines: Mutex<Vec<String>>,
    }

    impl ScriptHost for Fixed {
        fn now(&self) -> f64 {
            1_800_000_000.0
        }
        fn uptime_seconds(&self) -> f64 {
            725.0
        }
        fn value(&self, key: &str) -> Option<Value> {
            (key == "cpu.total").then_some(Value::Percent(0.25))
        }
        fn read_asset(&self, path: &str) -> Result<String, String> {
            Err(format!("no {path}"))
        }
        fn http_get(&self, url: &str) -> Result<String, String> {
            check_url(url, &["api.example.com".to_owned()])?;
            Err("the network arrives in milestone M4".to_owned())
        }
        fn log(&self, line: &str) {
            lock(&self.lines).push(line.to_owned());
        }
    }

    fn script(text: &str) -> Script {
        Script::compile(text, Arc::new(Fixed::default())).expect("compiles")
    }

    fn stopped(text: &str) -> ScriptError {
        match script(text).sample() {
            Err(e) => e,
            Ok(got) => panic!("not stopped: {text}: {got:?}"),
        }
    }

    #[test]
    fn a_sample_publishes_what_the_script_ends_with() {
        let mut s = script(
            r#"
            let up = uptime_seconds();
            #{ seconds: up, text: "up", load: percent(value("cpu.total") * 2.0),
               on: true, graph: [1, 2.5], nothing: value("gone") }
            "#,
        );
        let mut got = s.sample().expect("samples");
        got.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(
            got,
            vec![
                ("graph".to_owned(), Value::Series(Arc::from([1.0, 2.5]))),
                ("load".to_owned(), Value::Percent(0.5)),
                (
                    "nothing".to_owned(),
                    Value::Unavailable(Arc::from("no value"))
                ),
                ("on".to_owned(), Value::Number(1.0)),
                ("seconds".to_owned(), Value::Number(725.0)),
                ("text".to_owned(), Value::Text(Arc::from("up"))),
            ]
        );
    }

    #[test]
    fn an_array_of_maps_is_published_as_a_table() {
        let mut s = script(
            r#"
            #{ rows: [ #{ name: "svchost", load: percent(0.25), n: 3 },
                       #{ name: "explorer", extra: 1 } ],
               none: [] }
            "#,
        );
        let mut got = s.sample().expect("samples");
        got.sort_by(|a, b| a.0.cmp(&b.0));
        // An empty array stays an empty series.
        assert_eq!(got[0], ("none".to_owned(), Value::Series(Arc::from([]))));
        let (_, Value::Table(table)) = &got[1] else {
            panic!("{got:?}");
        };
        let text = |text: &str| Value::Text(Arc::from(text));
        // The first row's keys are the columns; a later row's missing one
        // is an empty cell and one it has besides is left out.
        let columns: Vec<&str> = table.columns.iter().map(|c| &**c).collect();
        assert_eq!(columns, ["load", "n", "name"]);
        assert_eq!(
            table.rows,
            [
                vec![Value::Percent(0.25), Value::Number(3.0), text("svchost")],
                vec![text(""), text(""), text("explorer")],
            ]
        );
        assert_eq!(table.column("name"), Some(2));

        let message = |text: &str| stopped(text).message;
        assert!(message("#{ rows: [ #{ a: 1 }, 2 ] }").contains("holds maps and something else"));
        assert!(message("#{ rows: [ #{ a: [1, 2] } ] }").contains("a list or a map in the cell a"));
        let many = "let rows = []; for n in 0..257 { rows.push(#{ n: n }); } #{ rows: rows }";
        assert!(message(many).contains("more than 256 rows"));
        let wide = "let row = #{}; for n in 0..17 { row[`c${n}`] = n; } #{ rows: [row] }";
        assert!(message(wide).contains("more than 16 columns"));
        let long = "let cell = \"\"; cell.pad(513, \"x\"); #{ rows: [ #{ a: cell } ] }";
        assert!(message(long).contains("a cell of more than 512 characters"));
        let fits = "let cell = \"\"; cell.pad(512, \"x\"); #{ rows: [ #{ a: cell } ] }";
        script(fits).sample().expect("512 characters are a cell");
        // A table is not something a script can read back.
        assert!(dynamic_of(got[1].1.clone()).is_unit());
    }

    #[test]
    fn state_is_kept_between_samples_and_nothing_else_is() {
        let mut s = script(
            r#"
            state.count = (state.count ?? 0) + 1;
            let once = 1;
            #{ count: state.count }
            "#,
        );
        for n in 1..=3 {
            assert_eq!(
                s.sample().expect("samples"),
                vec![("count".to_owned(), Value::Number(f64::from(n)))]
            );
        }
        assert_eq!(s.scope.len(), 1);
    }

    #[test]
    fn each_limit_stops_a_script_written_to_hit_it() {
        // Operations: a loop that never ends.
        let e = stopped("loop { }");
        assert!(e.message.contains("50000 operations"), "{e:?}");
        assert_eq!(e.line, 1);
        // Call depth.
        let e = stopped("fn down(n) { down(n + 1) }\ndown(0)");
        assert!(e.message.contains("32 deep"), "{e:?}");
        // String size: doubled past 16 KiB.
        let e = stopped("let s = \"x\"; for i in 0..20 { s += s; } #{ }");
        assert!(e.message.to_lowercase().contains("string"), "{e:?}");
        // Array size.
        let e = stopped("let a = []; for i in 0..5000 { a.push(i); } #{ }");
        assert!(e.message.to_lowercase().contains("array"), "{e:?}");
        // A map built a key at a time is not checked by Rhai; the
        // operations are what bound it inside one sample.
        let e = stopped("let m = #{}; for i in 0..100000 { m[`k${i}`] = i; } #{ }");
        assert!(e.message.contains("50000 operations"), "{e:?}");
    }

    #[test]
    fn state_that_grows_too_large_is_emptied_and_the_sample_stopped() {
        // Keys set one at a time are what Rhai does not count: about
        // 50 KiB more at each sample, as MAX_STATE counts it.
        let mut s = script(
            r#"
            let n = state["n"] ?? 0;
            for i in 0..2000 { state[`k${n}_${i}`] = i; }
            state["n"] = n + 1;
            #{ n: n }
            "#,
        );
        let mut samples = 0;
        let e = loop {
            match s.sample() {
                Ok(_) => samples += 1,
                Err(e) => break e,
            }
            assert!(samples < 20, "never stopped");
        };
        assert!(e.message.contains("256 KiB in state"), "{e:?}");
        assert!(samples >= 3, "stopped after {samples}");
        // Emptied: the next sample starts over and passes.
        assert_eq!(
            s.sample().expect("samples"),
            vec![("n".to_owned(), Value::Number(0.0))]
        );
    }

    #[test]
    fn a_sample_that_runs_too_long_is_stopped_by_the_clock() {
        let mut s = script("let n = 0; for i in 0..1000 { n += i; } #{ n: n }");
        // The deadline is set at each sample; one already past stops it.
        s.shared.fetched.store(false, Ordering::SeqCst);
        let ast = s.ast.clone();
        *lock(&s.shared.deadline) = Instant::now() - Duration::from_secs(1);
        let e = s
            .engine
            .eval_ast_with_scope::<Dynamic>(&mut s.scope, &ast)
            .expect_err("is stopped");
        assert!(error_of(&e).message.contains("ran longer than 250 ms"));
    }

    #[test]
    fn what_a_script_may_not_do_is_not_there() {
        for text in [
            "eval(\"1\")",
            "import \"x\" as x; #{ }",
            "open(\"C:/x\")",
            "system(\"cmd\")",
        ] {
            let compiled = Script::compile(text, Arc::new(Fixed::default()));
            let refused = match compiled {
                Err(_) => true,
                Ok(mut s) => s.sample().is_err(),
            };
            assert!(refused, "{text}");
        }
    }

    #[test]
    fn what_is_published_is_checked() {
        assert!(stopped("42").message.contains("must end with a map"));
        assert!(stopped("#{ Bad: 1 }").message.contains("not a name"));
        assert!(
            stopped("#{ m: #{ a: 1 } }")
                .message
                .contains("is not a number")
        );
        assert!(
            stopped("#{ a: [1, \"x\"] }")
                .message
                .contains("other than numbers")
        );
        let many: String = (0..40).map(|i| format!("k{i}: {i},")).collect();
        assert!(
            stopped(&format!("#{{ {many} }}"))
                .message
                .contains("32 values")
        );
        let e = Script::compile("let x = ;", Arc::new(Fixed::default()))
            .err()
            .expect("fails");
        assert_eq!(e.line, 1);
    }

    #[test]
    fn log_lines_are_cut_and_counted() {
        let host = Arc::new(Fixed::default());
        let mut s = Script::compile(
            &format!(
                "for i in 0..25 {{ log(\"{}\"); }} #{{ }}",
                "0123456789".repeat(30)
            ),
            Arc::clone(&host) as Arc<dyn ScriptHost>,
        )
        .expect("compiles");
        s.sample().expect("samples");
        let lines = lock(&host.lines);
        assert_eq!(lines.len(), MAX_LOG_LINES as usize);
        assert!(
            lines
                .iter()
                .all(|line| line.chars().count() == MAX_LOG_LINE)
        );
    }

    #[test]
    fn http_get_reaches_only_a_listed_host_over_https() {
        let allowed = ["api.example.com".to_owned()];
        assert_eq!(
            check_url("https://API.example.com/v1?x=1", &allowed).as_deref(),
            Ok("api.example.com")
        );
        assert!(check_url("https://api.example.com:443/", &allowed).is_ok());
        for refused in [
            "http://api.example.com/",
            "https://evil.example.com/",
            "https://api.example.com.evil.net/",
            "https://api.example.com@evil.net/",
            "https://user:pw@api.example.com/",
            "https://api.example.com:8443/",
            "https://[::1]/",
            "https:///x",
            "file:///C:/x",
        ] {
            assert!(check_url(refused, &allowed).is_err(), "{refused}");
        }
        // Through a script: a refusal names the host; an allowed address
        // says the network is not there yet.
        let e = stopped("http_get(\"https://evil.example.com/\")");
        assert!(
            e.message.contains("evil.example.com is not a host"),
            "{e:?}"
        );
        let e = stopped("http_get(\"https://api.example.com/\")");
        assert!(e.message.contains("milestone M4"), "{e:?}");
    }

    #[test]
    fn read_asset_stays_inside_the_assets_folder() {
        let skin = std::env::temp_dir().join(format!("zenith-assets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&skin);
        let assets = skin.join("assets");
        std::fs::create_dir_all(assets.join("data")).expect("made");
        std::fs::write(assets.join("data").join("names.txt"), "a\nb\n").expect("written");
        std::fs::write(skin.join("skin.toml"), "secret").expect("written");

        assert_eq!(
            read_asset(&assets, "data/names.txt").as_deref(),
            Ok("a\nb\n")
        );
        for refused in [
            "../skin.toml",
            "data/../../skin.toml",
            "/data/names.txt",
            "data\\names.txt",
            "C:/Windows/win.ini",
            "",
            "data",
            "gone.txt",
            "NUL:",
        ] {
            assert!(read_asset(&assets, refused).is_err(), "{refused}");
        }
        std::fs::write(assets.join("big.txt"), vec![b'x'; MAX_ASSET as usize + 1])
            .expect("written");
        assert!(
            read_asset(&assets, "big.txt")
                .expect_err("refused")
                .contains("larger")
        );
        let _ = std::fs::remove_dir_all(skin);
    }

    #[test]
    fn only_the_first_fetch_of_a_sample_gives_it_more_time() {
        let mut s = script("#{ n: 1 }");
        let get = "try { http_get(\"https://api.example.com/\"); } catch {}";
        s.sample().expect("samples");
        let ast = s.engine.compile(get).expect("compiles");
        let run = |s: &mut Script| {
            let _ = s.engine.eval_ast_with_scope::<Dynamic>(&mut s.scope, &ast);
            *lock(&s.shared.deadline)
        };
        let first = run(&mut s);
        assert!(first > Instant::now() + MAX_TIME);
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(run(&mut s), first);
    }
}
