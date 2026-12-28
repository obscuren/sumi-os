use super::Shortcut;
use sumi_proto::screen::mods::{ALL, ALT, CTRL, SHIFT, SUPER};

impl Shortcut {
    /// What a menu shows, using the US names of the physical keys.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for (bit, name) in [
            (CTRL, "Ctrl+"),
            (ALT, "Alt+"),
            (SUPER, "Super+"),
            (SHIFT, "Shift+"),
        ] {
            if self.modifiers & bit != 0 {
                text.push_str(name);
            }
        }
        text.push_str(name(self.key).unwrap_or("Unknown"));
        text
    }

    pub(super) fn available(&self) -> bool {
        let Self { key, modifiers } = *self;
        if modifiers & !ALL != 0 || name(key).is_none() {
            return false;
        }
        const SUPER_SHIFT: u16 = SUPER | SHIFT;
        const CTRL_ALT: u16 = CTRL | ALT;
        let ctrl_alt = modifiers & CTRL_ALT == CTRL_ALT;
        match (modifiers, key) {
            // windowd::spaces::shortcut checks for these exact modifiers.
            // M, workspaces, Return, Escape, Tab, Space and the four arrows.
            (SUPER, 0x10 | 0x1e..=0x21 | 0x28 | 0x29 | 0x2b | 0x2c | 0x4f..=0x52) => false,
            // Full screen, send to a workspace, previous and next workspace.
            (SUPER_SHIFT, 0x09 | 0x1e..=0x21 | 0x4f | 0x50) => false,
            // dispd takes Ctrl+Alt+G, L and Q for the login session. Stop,
            // take-back and screen switches work with extra modifiers too.
            (CTRL_ALT, 0x0a | 0x0f | 0x14) => false,
            (_, 0x29 | 0x2a) if ctrl_alt => false,
            (_, 0x3a..=0x3f | 0x45) if ctrl_alt || modifiers & SUPER != 0 => false,
            _ => true,
        }
    }
}

/// Keyboard usages (USB page 7) that the PS/2 and VirtIO drivers can send.
/// A modifier belongs in the mask, never in the place of the key.
fn name(key: u16) -> Option<&'static str> {
    Some(match key {
        0x04..=0x27 => {
            let i = usize::from(key - 0x04);
            &"ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890"[i..=i]
        }
        0x28 => "Return",
        0x29 => "Escape",
        0x2a => "Backspace",
        0x2b => "Tab",
        0x2c => "Space",
        0x2d => "-",
        0x2e => "=",
        0x2f => "[",
        0x30 => "]",
        0x31 => "\\",
        0x33 => ";",
        0x34 => "'",
        0x35 => "`",
        0x36 => ",",
        0x37 => ".",
        0x38 => "/",
        0x39 => "Caps Lock",
        0x3a..=0x45 => [
            "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
        ][usize::from(key - 0x3a)],
        0x46 => "Print Screen",
        0x47 => "Scroll Lock",
        0x48 => "Pause",
        0x49 => "Insert",
        0x4a => "Home",
        0x4b => "Page Up",
        0x4c => "Delete",
        0x4d => "End",
        0x4e => "Page Down",
        0x4f => "Right",
        0x50 => "Left",
        0x51 => "Down",
        0x52 => "Up",
        0x53 => "Num Lock",
        0x54 => "Keypad /",
        0x55 => "Keypad *",
        0x56 => "Keypad -",
        0x57 => "Keypad +",
        0x58 => "Keypad Enter",
        0x59..=0x62 => [
            "Keypad 1", "Keypad 2", "Keypad 3", "Keypad 4", "Keypad 5", "Keypad 6",
            "Keypad 7", "Keypad 8", "Keypad 9", "Keypad 0",
        ][usize::from(key - 0x59)],
        0x63 => "Keypad .",
        0x64 => "Non-US \\",
        0x65 => "Menu",
        0x66 => "Power",
        0x7f => "Mute",
        0x80 => "Volume Up",
        0x81 => "Volume Down",
        0x87 => "Ro",
        0x88 => "Katakana/Hiragana",
        0x89 => "Yen",
        0x8a => "Henkan",
        0x8b => "Muhenkan",
        _ => return None,
    })
}
