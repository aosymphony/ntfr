//! `aoex-ntfr` — the OPEN binary: the command (`aoex_ntfr`) with no service
//! desk registered. The add-on's binary (cl/ntfr, the same name) runs the same
//! command with them.

fn main() -> std::process::ExitCode {
    // the release this binary was built from: `--version`, `info`, the GUI
    command_spec::release_main!();
    aoex_ntfr::main_with(&[])
}
