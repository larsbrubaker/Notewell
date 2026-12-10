//! The web build claims Notewell's shortcuts from the browser: `notewell-web` calls
//! `web_keys::claim_web_keys` before the keyboard listeners go in, and agg-gui's web keyboard
//! bridge then cancels the browser's own action for every claimed key (Ctrl+F opening the
//! browser's find bar over Notewell's, F3 its page search). This checks the claims land in
//! agg-gui's key policy, and that every key `handle_shortcut` acts on is either claimed or
//! listed, with its reason, as one the browser keeps (`web_keys::LEFT_TO_THE_BROWSER`), so a
//! new shortcut cannot be added without deciding which.

mod common;

use agg_gui::{Key, Modifiers};
use common::{command, Harness, DESKTOP};
use notewell_core::samples::demo_path;
use notewell_core::ui::handle_shortcut;
use notewell_core::web_keys::{
    claim_web_keys, LEFT_TO_THE_BROWSER, WEB_CLAIMED_KEYS, WEB_CLAIMED_KEY_CHORDS,
    WEB_CLAIMED_SHORTCUTS,
};

#[test]
fn the_web_build_claims_find_replace_go_to_line_save_open_zoom_and_f3() {
    claim_web_keys();
    for c in [
        'f', 'h', 'g', 's', 'o', 'b', 'n', 'w', '=', '+', '-', '_', '0',
    ] {
        assert!(WEB_CLAIMED_SHORTCUTS.contains(&c), "Ctrl+{c} listed");
        assert!(agg_gui::is_web_shortcut_claimed(c), "Ctrl+{c} claimed");
        assert!(agg_gui::is_web_shortcut_claimed(c.to_ascii_uppercase()));
    }
    for key in [Key::PageDown, Key::PageUp, Key::Tab] {
        assert!(agg_gui::is_web_key_chord_claimed(&key), "Ctrl+{key:?}");
    }
    assert!(agg_gui::is_web_key_claimed(&Key::F(3)), "F3 / Shift+F3");
    // Not Notewell's, so the browser keeps them: print, new browser tab, reload.
    for c in ['p', 't', 'r', 'l'] {
        assert!(
            !agg_gui::is_web_shortcut_claimed(c),
            "Ctrl+{c} stays the browser's"
        );
    }
    for n in [5, 6, 11, 12] {
        assert!(
            !agg_gui::is_web_key_claimed(&Key::F(n)),
            "F{n} stays the browser's"
        );
    }
}

/// Whether `key` with `mods` is claimed by what `claim_web_keys` installed (Alt is never
/// claimable).
fn claimed(key: &Key, mods: Modifiers) -> bool {
    if mods.alt {
        return false;
    }
    if mods.ctrl || mods.meta {
        return match key {
            Key::Char(c) => WEB_CLAIMED_SHORTCUTS.contains(&c.to_ascii_lowercase()),
            _ => WEB_CLAIMED_KEY_CHORDS.contains(key),
        };
    }
    WEB_CLAIMED_KEYS.contains(key)
}

fn left_to_the_browser(key: &Key, mods: Modifiers) -> bool {
    LEFT_TO_THE_BROWSER
        .iter()
        .any(|k| k.key == *key && k.shift == mods.shift && k.command == (mods.ctrl || mods.meta))
}

#[test]
fn every_shortcut_notewell_handles_is_claimed_or_left_to_the_browser_on_purpose() {
    let mut keys: Vec<Key> = ('a'..='z')
        .chain('0'..='9')
        .chain(['=', '+', '-', '_'])
        .map(Key::Char)
        .collect();
    keys.extend((1..=12).map(Key::F));
    keys.extend([Key::PageDown, Key::PageUp, Key::Tab, Key::Escape]);
    let plain = Modifiers::default();
    let h = Harness::new(DESKTOP);
    let mut handled = 0;
    for key in &keys {
        for base in [command(false), plain] {
            for (shift, alt) in [(false, false), (true, false), (false, true)] {
                let mods = Modifiers { shift, alt, ..base };
                // Two tabs (Ctrl+Tab needs them) and the find bar open (so Esc counts too),
                // whatever the previous shortcut closed.
                h.state
                    .open_paths(&[demo_path("README.md"), demo_path("Cargo.toml")]);
                h.state.open_find(false);
                if !handle_shortcut(&h.state, key, mods) {
                    continue;
                }
                handled += 1;
                // Esc is never a browser action on the page worth cancelling.
                if *key == Key::Escape {
                    continue;
                }
                // No Alt combination is claimable (see `LEFT_TO_THE_BROWSER`).
                assert!(
                    claimed(key, mods) || mods.alt || left_to_the_browser(key, mods),
                    "{key:?} with {mods:?} is a Notewell shortcut: claim it in web_keys or \
                     list why the browser keeps it"
                );
            }
        }
    }
    assert!(handled > 20, "the shortcuts were reached ({handled})");
}
