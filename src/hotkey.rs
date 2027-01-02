//! User-configurable global hotkeys: parsing, formatting and an egui capture button.
//!
//! Hotkeys are stored as text such as `"Ctrl+Shift+O"`. Modifier bit values match the
//! Win32 `MOD_*` constants so they can be passed to `RegisterHotKey` directly.

use eframe::egui::{self, Key, Ui};

pub const MOD_ALT_BIT: u32 = 0x1;
pub const MOD_CTRL_BIT: u32 = 0x2;
pub const MOD_SHIFT_BIT: u32 = 0x4;
pub const MOD_WIN_BIT: u32 = 0x8;

const ACTIVE_CAPTURE_KEY: &str = "olauncher_hotkey_capture_active_id";

/// Returns true while any hotkey capture button is actively listening for a key press.
pub fn is_capturing_hotkey(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<Option<egui::Id>>(egui::Id::unique(ACTIVE_CAPTURE_KEY))
            .flatten()
            .is_some()
    })
}

fn set_active_capture(ctx: &egui::Context, id: Option<egui::Id>) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(ACTIVE_CAPTURE_KEY), id);
    });
}

fn active_capture_id(ctx: &egui::Context) -> Option<egui::Id> {
    ctx.data(|d| {
        d.get_temp::<Option<egui::Id>>(egui::Id::unique(ACTIVE_CAPTURE_KEY))
            .flatten()
    })
}

/// Parse `"Ctrl+Shift+O"` into `(modifier bits, virtual key code)`.
pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk: Option<u32> = None;
    for part in s.split('+') {
        let p = part.trim();
        if p.is_empty() {
            return None;
        }
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CTRL_BIT,
            "shift" => mods |= MOD_SHIFT_BIT,
            "alt" => mods |= MOD_ALT_BIT,
            "win" | "super" | "meta" => mods |= MOD_WIN_BIT,
            other => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(token_to_vk(other)?);
            }
        }
    }
    let vk = vk?;
    // Bare letters/digits would break typing; only function & special keys may go without a modifier.
    let is_unmodified_ok =
        (0x70..=0x87).contains(&vk) || matches!(vk, 0x13 | 0x2C | 0x91);
    if mods == 0 && !is_unmodified_ok {
        return None;
    }
    Some((mods, vk))
}

fn token_to_vk(t: &str) -> Option<u32> {
    let b = t.as_bytes();
    if b.len() == 1 {
        let c = b[0].to_ascii_uppercase();
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
        return Some(match c {
            b'-' => 0xBD, // VK_OEM_MINUS
            b'=' => 0xBB, // VK_OEM_PLUS
            b'[' => 0xDB, // VK_OEM_4
            b']' => 0xDD, // VK_OEM_6
            b'\\' => 0xDC, // VK_OEM_5
            b';' => 0xBA, // VK_OEM_1
            b'\'' => 0xDE, // VK_OEM_7
            b',' => 0xBC, // VK_OEM_COMMA
            b'.' => 0xBE, // VK_OEM_PERIOD
            b'/' => 0xBF, // VK_OEM_2
            b'`' => 0xC0, // VK_OEM_3
            _ => return None,
        });
    }
    if let Some(n) = t.strip_prefix('f')
        && let Ok(n) = n.parse::<u32>()
        && (1..=24).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    if let Some(n) = t.strip_prefix("num")
        && let Ok(n) = n.parse::<u32>()
        && n <= 9
    {
        return Some(0x60 + n);
    }
    Some(match t {
        "space" => 0x20,
        "tab" => 0x09,
        "insert" => 0x2D,
        "delete" => 0x2E,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "pause" => 0x13,
        "printscreen" | "prtsc" => 0x2C,
        "scrolllock" => 0x91,
        "minus" => 0xBD,
        "plus" | "equals" => 0xBB,
        "comma" => 0xBC,
        "period" => 0xBE,
        "slash" => 0xBF,
        "backslash" => 0xDC,
        "semicolon" => 0xBA,
        "quote" => 0xDE,
        "backtick" | "grave" => 0xC0,
        "openbracket" => 0xDB,
        "closebracket" => 0xDD,
        _ => return None,
    })
}

/// Tray/overlay helper: packed `(mods << 8) | vk`, or 0 when the text is not a valid hotkey.
pub fn pack_hotkey(s: &str) -> u32 {
    parse_hotkey(s).map_or(0, |(m, vk)| (m << 8) | vk)
}

fn key_token(key: Key) -> Option<String> {
    let name = key.name();
    if name.len() == 1 {
        let c = name.chars().next()?;
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
    }
    if name.len() >= 2
        && name.starts_with('F')
        && name[1..].chars().all(|c| c.is_ascii_digit())
    {
        return Some(name.to_string());
    }
    Some(
        match key {
            Key::Space => "Space",
            Key::Tab => "Tab",
            Key::Insert => "Insert",
            Key::Delete => "Delete",
            Key::Home => "Home",
            Key::End => "End",
            Key::PageUp => "PageUp",
            Key::PageDown => "PageDown",
            Key::Minus => "Minus",
            Key::Equals => "Equals",
            Key::Plus => "Plus",
            Key::Comma => "Comma",
            Key::Period => "Period",
            Key::Slash => "Slash",
            Key::Backslash => "Backslash",
            Key::Semicolon => "Semicolon",
            Key::Quote => "Quote",
            Key::Backtick => "Backtick",
            Key::OpenBracket => "OpenBracket",
            Key::CloseBracket => "CloseBracket",
            _ => return None,
        }
        .to_string(),
    )
}

/// Build hotkey text from an egui key press, or `None` if it is not a valid combo.
pub fn hotkey_from_press(key: Key, m: egui::Modifiers) -> Option<String> {
    let token = key_token(key)?;
    let mut s = String::new();
    if m.ctrl {
        s.push_str("Ctrl+");
    }
    if m.alt {
        s.push_str("Alt+");
    }
    if m.shift {
        s.push_str("Shift+");
    }
    if m.mac_cmd || m.command && !m.ctrl {
        s.push_str("Win+");
    }
    s.push_str(&token);
    parse_hotkey(&s).map(|_| s)
}

/// A button that shows the current hotkey; click it, then press the new combination.
/// Esc or clicking outside cancels. Returns true when `value` changed.
pub fn hotkey_capture_button(ui: &mut Ui, id_salt: &str, value: &mut String, default: &str) -> bool {
    let id = ui.make_persistent_id(("hotkey_capture", id_salt));
    let hint_id = ui.make_persistent_id(("hotkey_capture_hint", id_salt));
    let capturing = active_capture_id(ui.ctx()) == Some(id);
    let mut changed = false;
    let mut button_rect = egui::Rect::NOTHING;

    ui.horizontal(|ui| {
        let label = if capturing {
            "Press new keys... (Esc cancels)".to_string()
        } else {
            value.clone()
        };
        let btn = egui::Button::new(label);
        let resp = ui.add(btn);
        button_rect = resp.rect;
        if resp.clicked() {
            if capturing {
                set_active_capture(ui.ctx(), None);
            } else {
                set_active_capture(ui.ctx(), Some(id));
            }
            ui.data_mut(|d| d.insert_temp::<Option<String>>(hint_id, None));
        }
        if ui.button("Reset").clicked() && value != default {
            *value = default.to_string();
            set_active_capture(ui.ctx(), None);
            ui.data_mut(|d| d.insert_temp::<Option<String>>(hint_id, None));
            changed = true;
        }
    });

    if capturing {
        let clicked_outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !button_rect.contains(p))
        });
        if clicked_outside {
            set_active_capture(ui.ctx(), None);
            ui.data_mut(|d| d.insert_temp::<Option<String>>(hint_id, None));
        } else {
            let events = ui.input(|i| i.events.clone());
            for ev in events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if key == Key::Escape {
                        set_active_capture(ui.ctx(), None);
                        ui.data_mut(|d| d.insert_temp::<Option<String>>(hint_id, None));
                        break;
                    }
                    if let Some(s) = hotkey_from_press(key, modifiers) {
                        *value = s;
                        changed = true;
                        set_active_capture(ui.ctx(), None);
                        ui.data_mut(|d| d.insert_temp::<Option<String>>(hint_id, None));
                        break;
                    } else if key_token(key).is_some() {
                        ui.data_mut(|d| {
                            d.insert_temp(
                                hint_id,
                                Some("Add Ctrl, Alt, Shift, or Win (or press F1-F24).".to_string()),
                            );
                        });
                    }
                }
            }
            ui.ctx().request_repaint();
        }
    }

    if let Some(hint) = ui.data(|d| d.get_temp::<Option<String>>(hint_id).flatten()) {
        ui.label(
            egui::RichText::new(hint)
                .size(10.5)
                .color(egui::Color32::from_rgb(246, 198, 86)),
        );
    }

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_rejects() {
        assert_eq!(
            parse_hotkey("Ctrl+Shift+O"),
            Some((MOD_CTRL_BIT | MOD_SHIFT_BIT, 'O' as u32))
        );
        assert_eq!(parse_hotkey("F9"), Some((0, 0x78)));
        assert_eq!(parse_hotkey("Pause"), Some((0, 0x13)));
        assert_eq!(parse_hotkey("PrintScreen"), Some((0, 0x2C)));
        assert_eq!(parse_hotkey("Win+Alt+G"), Some((MOD_WIN_BIT | MOD_ALT_BIT, 'G' as u32)));
        assert_eq!(parse_hotkey("Ctrl+Num1"), Some((MOD_CTRL_BIT, 0x61)));
        assert_eq!(parse_hotkey("Ctrl+Minus"), Some((MOD_CTRL_BIT, 0xBD)));
        assert_eq!(parse_hotkey("O"), None);
        assert_eq!(parse_hotkey("Ctrl+"), None);
        assert_eq!(parse_hotkey("Ctrl+A+B"), None);
    }
}
