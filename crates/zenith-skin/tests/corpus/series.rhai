let history = state.history ?? [];
history.push(value("cpu.total") ?? 0.0);
if history.len() > 30 { history.remove(0); }
state.history = history;
fn label(n) { if n > 0.8 { "busy" } else { "idle" } }
let last = history[history.len() - 1];
let body = http_get("https://api.example.com/v1/now?unit=c");
#{ history: history, label: label(last), at: now(), text: "cpu " + last.to_string(), body: body }
