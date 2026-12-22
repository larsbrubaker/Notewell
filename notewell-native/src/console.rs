//! Terminal output for the windowed Windows build, called first thing in `main.rs`.
//!
//! `notewell.exe` is a windowed program so that starting it from the Start menu or Explorer
//! opens no console window. The price is that Windows also gives it no console when it is
//! started from a terminal, so what it prints (`AGG_GUI_TRACE_STARTUP`'s lines, errors) would
//! be lost there. Joining the console of the program that started it brings that back.
//!
//! Only the runs made for their output join it (`wants_console`). A program in a console gets
//! that console's signals: Ctrl+C meant for another command, or closing the terminal, would end
//! Notewell on the spot and lose the text typed since the session was last saved. An everyday
//! run stays out of the terminal, and prints only where its output is redirected.

use win32console::console::{HandleType, WinConsole};

/// `ATTACH_PARENT_PROCESS`: the console of whichever process started this one.
const PARENT_PROCESS: u32 = u32::MAX;

/// The environment variables of the runs made for their output: startup timing and screenshots.
const OUTPUT_RUNS: [&str; 2] = ["AGG_GUI_TRACE_STARTUP", "NOTEWELL_SCREENSHOT"];

/// Whether this run should join the terminal, given which environment variables are set.
fn wants_console(is_set: impl Fn(&str) -> bool) -> bool {
    OUTPUT_RUNS.into_iter().any(is_set)
}

/// Joins the parent's console, if it has one and this run is made for its output. This never
/// opens a console, and output that is redirected to a file or a pipe still goes there.
pub fn attach_to_parent() {
    if !wants_console(|name| std::env::var_os(name).is_some()) {
        return;
    }
    // Joining can point the standard streams at the console even when they were redirected
    // (cmd's `2> log.txt` and `|`), so remember where they went.
    let before = [HandleType::Output, HandleType::Error]
        .map(|stream| (stream, WinConsole::get_std_handle(stream)));
    // Failing is normal: Explorer and the Start menu have no console to join. Nothing has
    // changed then, and there is nowhere to print to.
    if WinConsole::attach_console(PARENT_PROCESS).is_err() {
        return;
    }
    for (stream, handle) in before {
        let Ok(handle) = handle else { continue };
        // Null: the program was started without this stream. A handle with a console mode is
        // the console itself. In both cases the one from joining is right.
        let redirected =
            !handle.is_null() && WinConsole::with_handle(handle.clone()).get_mode().is_err();
        if redirected {
            // If this fails the output shows in the console instead, which is harmless.
            let _ = WinConsole::set_std_handle(stream, handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::wants_console;

    #[test]
    fn only_runs_made_for_their_output_join_the_terminal() {
        assert!(wants_console(|name| name == "AGG_GUI_TRACE_STARTUP"));
        assert!(wants_console(|name| name == "NOTEWELL_SCREENSHOT"));
        assert!(!wants_console(|_| false), "an everyday run");
        assert!(!wants_console(|name| name == "PATH"), "unrelated variables");
    }
}
