//! Keeps every Rust source file in the workspace at or below 800 lines (CLAUDE.md): split real
//! modules out instead of growing a file past it.

use std::path::Path;

const LIMIT: usize = 800;

fn check_dir(dir: &Path, offenders: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if name != "target" && name != "node_modules" && !name.starts_with('.') {
                check_dir(&path, offenders);
            }
        } else if name.ends_with(".rs") {
            let lines = std::fs::read_to_string(&path)
                .map(|s| s.lines().count())
                .unwrap_or(0);
            if lines > LIMIT {
                offenders.push(format!("{} has {lines} lines", path.display()));
            }
        }
    }
}

#[test]
fn source_files_stay_under_the_line_limit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut offenders = Vec::new();
    for crate_dir in ["notewell-core", "notewell-native", "notewell-web"] {
        check_dir(&root.join(crate_dir), &mut offenders);
    }
    assert!(
        offenders.is_empty(),
        "files over {LIMIT} lines:\n{}",
        offenders.join("\n")
    );
}
