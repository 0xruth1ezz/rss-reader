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
    let components = platform::Components::default();
    components.register(
        feedly::LOGIN_COMPONENT,
        std::rc::Rc::new(feedly::login::create),
    );
    components.register(
        feedly::WEB_COMPONENT,
        std::rc::Rc::new(feedly::login::create_reader),
    );
    platform::set_ui_sets(ui::sets());
    platform::run_app(
        platform::AppSource::Bundle(ui::bundle()),
        platform::AppOptions {
            components,
            title: "NetNewsWire · Windows".into(),
            app_id: "io.github.0xruth1ezz.rssreader".into(),
            single_instance: true,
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
