// How long Windows has been up, how many times this ran, and the CPU load.
state.samples = (state.samples ?? 0) + 1;
if state.samples == 1 { log("first sample; greeting: " + read_asset("greeting.txt")); }
#{ seconds: uptime_seconds(), samples: state.samples, load: value("cpu.total") }
