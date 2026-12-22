//! Keeps the Windows build of `notewell.exe` a windowed (GUI subsystem) program.
//!
//! Windows gives a console-subsystem program a console window of its own whenever it is started
//! from outside a terminal, so the Start menu or Explorer would open a black window behind the
//! app. The subsystem is a linker setting made by an attribute in `src/main.rs`, which no unit
//! test can see, so this reads it from the header of the executable Cargo built.
#![cfg(windows)]

/// `IMAGE_SUBSYSTEM_WINDOWS_GUI`: Windows opens no console for the program.
const WINDOWED: u16 = 2;

/// Where the PE header's file offset (`e_lfanew`) is stored in the DOS header.
const E_LFANEW: usize = 0x3c;

/// The `Subsystem` field, from the start of the PE header: the 4-byte signature, the 20-byte
/// file header, then 68 bytes into the optional header (the same in 32- and 64-bit files).
const SUBSYSTEM: usize = 4 + 20 + 68;

#[test]
fn the_executable_is_windowed_so_no_console_opens_behind_it() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_notewell")).unwrap();
    let pe = u32::from_le_bytes(exe[E_LFANEW..E_LFANEW + 4].try_into().unwrap()) as usize;
    assert_eq!(&exe[pe..pe + 4], b"PE\0\0", "not a PE executable");
    let at = pe + SUBSYSTEM;
    let subsystem = u16::from_le_bytes(exe[at..at + 2].try_into().unwrap());
    assert_eq!(
        subsystem, WINDOWED,
        "notewell.exe must be windowed (2); 3 is a console program"
    );
}
