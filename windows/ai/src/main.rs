#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod check;
#[cfg(windows)]
mod decider;
#[cfg(windows)]
mod lexicon;
#[cfg(windows)]
mod model;
#[cfg(windows)]
mod server;

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [mode, dir, input, output, seconds] = &args[..]
        && mode == "score"
    {
        if let Err(e) = check::score(dir.as_ref(), input, output, seconds.parse().unwrap_or(60)) {
            let _ = std::fs::write(format!("{output}.err"), e.to_string());
        }
        return;
    }
    let _ = server::run();
}

#[cfg(not(windows))]
fn main() {}
