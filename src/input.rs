use gilrs::{Axis, Button, EventType, Gilrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavEvent {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Favorite,
    Search,
    TabPrev,
    TabNext,
    PagePrev,
    PageNext,
    ToggleImmersive,
    QuickMenu,
}

pub struct GamepadInput {
    gilrs: Option<Gilrs>,
    dir_held: Option<NavEvent>,
    dir_next_fire: Instant,
    connected_name: Option<String>,
}

impl GamepadInput {
    pub fn new() -> Self {
        let gilrs = Gilrs::new().ok();
        let connected_name = gilrs.as_ref().and_then(|g| {
            g.gamepads()
                .find(|(_, gp)| gp.is_connected())
                .map(|(_, gp)| gp.name().to_string())
        });
        Self {
            gilrs,
            dir_held: None,
            dir_next_fire: Instant::now(),
            connected_name,
        }
    }

    pub fn connected_name(&self) -> Option<&str> {
        self.connected_name.as_deref()
    }

    pub fn poll(&mut self, enabled: bool, window_focused: bool) -> Vec<NavEvent> {
        let mut events = Vec::new();
        let Some(ref mut gilrs) = self.gilrs else {
            return events;
        };
        let active = enabled && window_focused;

        while let Some(ev) = gilrs.next_event() {
            match ev.event {
                EventType::Connected => {
                    let gp = gilrs.gamepad(ev.id);
                    self.connected_name = Some(gp.name().to_string());
                }
                EventType::Disconnected => {
                    self.connected_name = gilrs
                        .gamepads()
                        .find(|(_, gp)| gp.is_connected())
                        .map(|(_, gp)| gp.name().to_string());
                    self.dir_held = None;
                }
                EventType::ButtonPressed(btn, _) if active => {
                    let mapped = match btn {
                        Button::DPadUp => Some(NavEvent::Up),
                        Button::DPadDown => Some(NavEvent::Down),
                        Button::DPadLeft => Some(NavEvent::Left),
                        Button::DPadRight => Some(NavEvent::Right),
                        Button::South => Some(NavEvent::Confirm),
                        Button::East => Some(NavEvent::Back),
                        Button::West => Some(NavEvent::Favorite),
                        Button::North => Some(NavEvent::Search),
                        Button::LeftTrigger => Some(NavEvent::TabPrev),
                        Button::RightTrigger => Some(NavEvent::TabNext),
                        Button::LeftTrigger2 => Some(NavEvent::PagePrev),
                        Button::RightTrigger2 => Some(NavEvent::PageNext),
                        Button::Select => Some(NavEvent::ToggleImmersive),
                        Button::Start => Some(NavEvent::QuickMenu),
                        _ => None,
                    };
                    if let Some(m) = mapped {
                        if matches!(
                            m,
                            NavEvent::Up | NavEvent::Down | NavEvent::Left | NavEvent::Right
                        ) {
                            self.dir_held = Some(m);
                            self.dir_next_fire = Instant::now() + Duration::from_millis(320);
                        }
                        events.push(m);
                    }
                }
                EventType::ButtonReleased(btn, _) => {
                    let released = match btn {
                        Button::DPadUp => Some(NavEvent::Up),
                        Button::DPadDown => Some(NavEvent::Down),
                        Button::DPadLeft => Some(NavEvent::Left),
                        Button::DPadRight => Some(NavEvent::Right),
                        _ => None,
                    };
                    if released.is_some() && released == self.dir_held {
                        self.dir_held = None;
                    }
                }
                _ => {}
            }
        }

        if !active {
            self.dir_held = None;
            return events;
        }

        // Determine currently held direction from stick or D-pad
        let mut active_dir = None;
        for (_, gp) in gilrs.gamepads() {
            if !gp.is_connected() {
                continue;
            }
            if gp.is_pressed(Button::DPadLeft) {
                active_dir = Some(NavEvent::Left);
            } else if gp.is_pressed(Button::DPadRight) {
                active_dir = Some(NavEvent::Right);
            } else if gp.is_pressed(Button::DPadUp) {
                active_dir = Some(NavEvent::Up);
            } else if gp.is_pressed(Button::DPadDown) {
                active_dir = Some(NavEvent::Down);
            } else {
                let x = gp.value(Axis::LeftStickX);
                let y = gp.value(Axis::LeftStickY);
                if x.abs() > 0.55 || y.abs() > 0.55 {
                    active_dir = Some(if x.abs() >= y.abs() {
                        if x > 0.0 {
                            NavEvent::Right
                        } else {
                            NavEvent::Left
                        }
                    } else if y > 0.0 {
                        NavEvent::Up
                    } else {
                        NavEvent::Down
                    });
                }
            }
            if active_dir.is_some() {
                break;
            }
        }

        match active_dir {
            Some(dir) if self.dir_held != Some(dir) => {
                self.dir_held = Some(dir);
                self.dir_next_fire = Instant::now() + Duration::from_millis(320);
                // Avoid doubling a D-pad ButtonPressed emitted in the same poll cycle
                if !events.contains(&dir) {
                    events.push(dir);
                }
            }
            Some(dir) if Instant::now() >= self.dir_next_fire => {
                self.dir_next_fire = Instant::now() + Duration::from_millis(120);
                events.push(dir);
            }
            None => {
                self.dir_held = None;
            }
            _ => {}
        }

        events
    }
}
