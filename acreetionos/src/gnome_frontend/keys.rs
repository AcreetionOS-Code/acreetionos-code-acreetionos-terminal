//! Keyboard encoding for the GTK4 frontend.
//!
//! Why a separate, pure module: MATE Terminal's behaviour is what we are
//! matching (Ctrl/Alt combinations, modified arrows/Home/End/F-keys, application
//! cursor mode). Keeping it free of any GTK window state makes it testable
//! without a display server, so a regression is caught by `cargo test` instead
//! of only when someone notices typing is broken.

use acreetionos_terminal::term::TermMode;
use gtk4::gdk::{Key, ModifierType};

/// Return whether a key event belongs to the MATE-style application shortcut
/// set and must not be sent to the PTY.
///
/// Why the whole `Ctrl+Shift` space: MATE Terminal reserves `Ctrl+Shift+<key>`
/// for its own actions (copy, paste, new tab, zoom, ...). Unbound combos in
/// that space are swallowed instead of being passed through as control codes;
/// `Ctrl+<letter>` without shift stays terminal input so Ctrl+C is still
/// SIGINT.
pub fn is_reserved_shortcut(key: Key, modifiers: ModifierType) -> bool {
    is_app_shortcut(key, modifiers)
}

/// Whether a key event is bound to a window/menu action and must bubble up to
/// the application accelerators instead of being written to the PTY.
pub fn is_app_shortcut(key: Key, modifiers: ModifierType) -> bool {
    let ctrl = modifiers.contains(ModifierType::CONTROL_MASK);
    let shift = modifiers.contains(ModifierType::SHIFT_MASK);
    let alt = modifiers.contains(ModifierType::ALT_MASK);

    // All Ctrl+Shift combos belong to the MATE shortcut set.
    if ctrl && shift {
        return true;
    }

    if !ctrl && !alt {
        if matches!(key, Key::F3 | Key::F11) {
            return true;
        }
        // Shift+Insert = paste.
        if shift && matches!(key, Key::Insert) {
            return true;
        }
    }

    if ctrl && !alt {
        if matches!(
            key,
            Key::q
                | Key::Page_Up
                | Key::Page_Down
                | Key::plus
                | Key::equal
                | Key::minus
                | Key::KP_Add
                | Key::KP_Subtract
                | Key::Insert
                | Key::_0
                | Key::KP_0
        ) {
            return true;
        }
    }

    false
}

/// Encode a GDK key event into the bytes that go to the PTY.
///
/// Returns `None` for keys we must not send (modifier-only presses, dead keys,
/// reserved shortcuts handled by the window actions).
pub fn encode_key(key: Key, modifiers: ModifierType, mode: TermMode) -> Option<Vec<u8>> {
    let ctrl = modifiers.contains(ModifierType::CONTROL_MASK);
    let alt = modifiers.contains(ModifierType::ALT_MASK);
    let shift = modifiers.contains(ModifierType::SHIFT_MASK);

    if is_reserved_shortcut(key, modifiers) {
        return None;
    }

    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    // xterm modifier parameter: 1 + shift + 2*alt + 4*ctrl.
    let param = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let has_mods = shift || alt || ctrl;

    // Cursor/keypad keys that switch between CSI and SS3 depending on the
    // application cursor mode.
    let cursor_key = |final_: u8| -> Vec<u8> {
        if has_mods {
            format!("\x1b[1;{param}{}", final_ as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', final_]
        } else {
            vec![0x1b, b'[', final_]
        }
    };

    // Tilde-terminated keys (Insert, Delete, PageUp/Down, F5-F12).
    let tilde_key = |code: u8| -> Vec<u8> {
        if has_mods {
            format!("\x1b[{code};{param}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };

    // F1-F4 use SS3 in normal mode.
    let function_key = |final_: u8| -> Vec<u8> {
        if has_mods {
            format!("\x1b[1;{param}{}", final_ as char).into_bytes()
        } else {
            vec![0x1b, b'O', final_]
        }
    };

    let with_alt = |bytes: Vec<u8>| -> Vec<u8> {
        if alt {
            let mut out = Vec::with_capacity(bytes.len() + 1);
            out.push(0x1b);
            out.extend_from_slice(&bytes);
            out
        } else {
            bytes
        }
    };

    let bytes = match key {
        Key::Return | Key::KP_Enter => with_alt(b"\r".to_vec()),
        Key::Tab => {
            if shift {
                b"\x1b[Z".to_vec()
            } else {
                with_alt(b"\t".to_vec())
            }
        },
        Key::ISO_Left_Tab => b"\x1b[Z".to_vec(),
        Key::BackSpace => {
            if ctrl {
                vec![0x08]
            } else {
                with_alt(vec![0x7f])
            }
        },
        Key::Escape => with_alt(vec![0x1b]),
        Key::Delete => tilde_key(3),
        Key::Insert => tilde_key(2),
        Key::Home => cursor_key(b'H'),
        Key::End => cursor_key(b'F'),
        Key::Page_Up => tilde_key(5),
        Key::Page_Down => tilde_key(6),
        Key::Up => cursor_key(b'A'),
        Key::Down => cursor_key(b'B'),
        Key::Right => cursor_key(b'C'),
        Key::Left => cursor_key(b'D'),
        Key::F1 => function_key(b'P'),
        Key::F2 => function_key(b'Q'),
        Key::F3 => function_key(b'R'),
        Key::F4 => function_key(b'S'),
        Key::F5 => tilde_key(15),
        Key::F6 => tilde_key(17),
        Key::F7 => tilde_key(18),
        Key::F8 => tilde_key(19),
        Key::F9 => tilde_key(20),
        Key::F10 => tilde_key(21),
        Key::F11 => tilde_key(23),
        Key::F12 => tilde_key(24),
        _ => {
            let ch = key.to_unicode()?;

            if ctrl {
                // Control characters: Ctrl+A..Ctrl+Z, plus the punctuation
                // controls xterm and MATE Terminal both produce.
                let lower = ch.to_ascii_lowercase();
                let code = match lower {
                    'a'..='z' => Some(lower as u8 - b'a' + 1),
                    '@' | ' ' | '2' => Some(0x00),
                    '[' | '3' => Some(0x1b),
                    '\\' | '4' => Some(0x1c),
                    ']' | '5' => Some(0x1d),
                    '^' | '6' => Some(0x1e),
                    '_' | '/' | '7' => Some(0x1f),
                    '?' | '8' => Some(0x7f),
                    _ => None,
                }?;
                with_alt(vec![code])
            } else {
                let mut buf = [0u8; 4];
                with_alt(ch.encode_utf8(&mut buf).as_bytes().to_vec())
            }
        },
    };

    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_mods() -> ModifierType {
        ModifierType::empty()
    }

    fn mode() -> TermMode {
        TermMode::empty()
    }

    #[test]
    fn plain_text_is_utf8() {
        assert_eq!(encode_key(Key::a, no_mods(), mode()), Some(b"a".to_vec()));
        assert_eq!(encode_key(Key::A, no_mods(), mode()), Some(b"A".to_vec()));
        assert_eq!(encode_key(Key::eacute, no_mods(), mode()), Some("é".as_bytes().to_vec()));
    }

    #[test]
    fn alt_prefixes_escape_on_text() {
        let bytes = encode_key(Key::b, ModifierType::ALT_MASK, mode());
        assert_eq!(bytes, Some(vec![0x1b, b'b']));
    }

    #[test]
    fn ctrl_letters_become_control_codes() {
        assert_eq!(encode_key(Key::c, ModifierType::CONTROL_MASK, mode()), Some(vec![0x03]));
        assert_eq!(encode_key(Key::at, ModifierType::CONTROL_MASK, mode()), Some(vec![0x00]));
        assert_eq!(encode_key(Key::bracketleft, ModifierType::CONTROL_MASK, mode()), Some(vec![0x1b]));
        assert_eq!(encode_key(Key::question, ModifierType::CONTROL_MASK, mode()), Some(vec![0x7f]));
    }

    #[test]
    fn ctrl_shift_c_is_reserved_not_sigint() {
        let mods = ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK;
        assert_eq!(encode_key(Key::C, mods, mode()), None);
        // Ctrl+Shift+<unbound letter> also stays out of the PTY.
        assert_eq!(encode_key(Key::z, mods, mode()), None);
    }

    #[test]
    fn window_shortcuts_are_left_for_accelerators() {
        let ctrl = ModifierType::CONTROL_MASK;
        assert_eq!(encode_key(Key::Page_Up, ctrl, mode()), None);
        assert_eq!(encode_key(Key::Page_Down, ctrl, mode()), None);
        assert_eq!(encode_key(Key::minus, ctrl, mode()), None);
        assert_eq!(encode_key(Key::Insert, ctrl, mode()), None);
        assert_eq!(encode_key(Key::Insert, ModifierType::SHIFT_MASK, mode()), None);
        assert_eq!(encode_key(Key::F11, no_mods(), mode()), None);
        // Ctrl+C without shift must still be SIGINT.
        assert_eq!(encode_key(Key::c, ctrl, mode()), Some(vec![0x03]));
    }

    #[test]
    fn arrows_use_csi_normally_and_ss3_in_app_cursor() {
        assert_eq!(encode_key(Key::Up, no_mods(), mode()), Some(b"\x1b[A".to_vec()));
        assert_eq!(
            encode_key(Key::Up, no_mods(), TermMode::APP_CURSOR),
            Some(b"\x1bOA".to_vec())
        );
        // Modifiers always force CSI.
        assert_eq!(
            encode_key(Key::Up, ModifierType::SHIFT_MASK, TermMode::APP_CURSOR),
            Some(b"\x1b[1;2A".to_vec())
        );
    }

    #[test]
    fn modified_special_keys_use_param() {
        assert_eq!(
            encode_key(Key::Page_Down, ModifierType::SHIFT_MASK, mode()),
            Some(b"\x1b[6;2~".to_vec())
        );
        assert_eq!(
            encode_key(Key::F5, ModifierType::SHIFT_MASK, mode()),
            Some(b"\x1b[15;2~".to_vec())
        );
        assert_eq!(
            encode_key(Key::F1, no_mods(), mode()),
            Some(b"\x1bOP".to_vec())
        );
    }

    #[test]
    fn tab_and_backtab() {
        assert_eq!(encode_key(Key::Tab, no_mods(), mode()), Some(b"\t".to_vec()));
        assert_eq!(
            encode_key(Key::Tab, ModifierType::SHIFT_MASK, mode()),
            Some(b"\x1b[Z".to_vec())
        );
    }

    #[test]
    fn backspace_variants() {
        assert_eq!(encode_key(Key::BackSpace, no_mods(), mode()), Some(vec![0x7f]));
        assert_eq!(
            encode_key(Key::BackSpace, ModifierType::CONTROL_MASK, mode()),
            Some(vec![0x08])
        );
        assert_eq!(
            encode_key(Key::BackSpace, ModifierType::ALT_MASK, mode()),
            Some(vec![0x1b, 0x7f])
        );
    }

    #[test]
    fn modifiers_alone_are_ignored() {
        assert_eq!(encode_key(Key::Shift_L, ModifierType::SHIFT_MASK, mode()), None);
        assert_eq!(encode_key(Key::Control_L, ModifierType::CONTROL_MASK, mode()), None);
    }
}
