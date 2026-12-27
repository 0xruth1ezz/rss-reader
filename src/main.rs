#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(any(windows, test))]
mod db;
#[cfg(any(windows, test))]
mod feedly;
#[cfg(any(windows, test))]
mod local;
#[cfg(any(windows, test))]
mod state;
#[cfg(any(windows, test))]
mod ui;

#[cfg(windows)]
fn main() -> impl std::process::Termination {
    use nsh_platform_windows as platform;
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<ui::App>()),
        platform::AppOptions {
            title: "NetNewsWire · Windows".into(),
            app_id: "io.github.0xruth1ezz.rssreader".into(),
            size: (1260, 820),
            ..Default::default()
        },
    )
}
#[cfg(not(windows))]
fn main() {
    eprintln!("This desktop app requires Windows. Run cargo test for headless testing.");
}
#[cfg(test)]
mod tests;
