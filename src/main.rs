use local_chaos::tui;

fn main() -> anyhow::Result<()> {
    let _tracing_guard = tui::init_file_tracing()?;
    tui::install_panic_hook();
    tui::run()
}
