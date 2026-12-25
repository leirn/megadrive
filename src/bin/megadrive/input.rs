//! Keyboard and game controllers (PS4, PS5, Xbox, Switch Pro...).
//!
//! SDL's game controller API gives every supported pad the same layout.
//! The first pad plugged in is player 1, the second player 2; the keyboard
//! is always player 1. On a PS4 pad, the three face buttons Square, Cross
//! and Circle sit in a row like A, B and C.
//!
//! | Mega Drive | Keyboard | PS4 controller       |
//! |------------|----------|----------------------|
//! | D-pad      | arrows   | D-pad or left stick  |
//! | A          | A        | Square               |
//! | B          | S        | Cross                |
//! | C          | D        | Circle               |
//! | Start      | Return   | Options              |

use megadrive::Buttons;
use sdl2::GameControllerSubsystem;
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;

/// Stick position beyond which it counts as a direction (out of 32767).
const STICK_THRESHOLD: i16 = 16000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    C,
    Start,
}

fn press(buttons: &mut Buttons, control: Control, pressed: bool) {
    let field = match control {
        Control::Up => &mut buttons.up,
        Control::Down => &mut buttons.down,
        Control::Left => &mut buttons.left,
        Control::Right => &mut buttons.right,
        Control::A => &mut buttons.a,
        Control::B => &mut buttons.b,
        Control::C => &mut buttons.c,
        Control::Start => &mut buttons.start,
    };
    *field = pressed;
}

fn merge(a: Buttons, b: Buttons) -> Buttons {
    Buttons {
        up: a.up || b.up,
        down: a.down || b.down,
        left: a.left || b.left,
        right: a.right || b.right,
        a: a.a || b.a,
        b: a.b || b.b,
        c: a.c || b.c,
        start: a.start || b.start,
    }
}

fn button(button: Button) -> Option<Control> {
    Some(match button {
        Button::X => Control::A,
        Button::A => Control::B,
        Button::B => Control::C,
        Button::Start => Control::Start,
        Button::DPadUp => Control::Up,
        Button::DPadDown => Control::Down,
        Button::DPadLeft => Control::Left,
        Button::DPadRight => Control::Right,
        _ => return None,
    })
}

fn key(key: Keycode) -> Option<Control> {
    Some(match key {
        Keycode::A => Control::A,
        Keycode::S => Control::B,
        Keycode::D => Control::C,
        Keycode::Return => Control::Start,
        Keycode::Up => Control::Up,
        Keycode::Down => Control::Down,
        Keycode::Left => Control::Left,
        Keycode::Right => Control::Right,
        _ => return None,
    })
}

struct Pad {
    controller: GameController,
    buttons: Buttons,
    stick: Buttons,
}

pub struct Input {
    subsystem: GameControllerSubsystem,
    /// Index = player
    pads: Vec<Pad>,
    keyboard: Buttons,
}

impl Input {
    pub fn new(sdl: &sdl2::Sdl) -> Result<Input, String> {
        // Pads already plugged in arrive as ControllerDeviceAdded events
        Ok(Input {
            subsystem: sdl.game_controller()?,
            pads: Vec::new(),
            keyboard: Buttons::default(),
        })
    }

    fn pad(&mut self, instance: u32) -> Option<&mut Pad> {
        self.pads
            .iter_mut()
            .find(|pad| pad.controller.instance_id() == instance)
    }

    /// Takes the events it knows; returns false for the others.
    pub fn handle(&mut self, event: &Event) -> bool {
        match *event {
            Event::KeyDown {
                keycode: Some(k),
                repeat: false,
                ..
            } if key(k).is_some() => {
                press(&mut self.keyboard, key(k).unwrap(), true);
            }
            Event::KeyUp {
                keycode: Some(k), ..
            } if key(k).is_some() => {
                press(&mut self.keyboard, key(k).unwrap(), false);
            }
            Event::ControllerDeviceAdded { which, .. } => match self.subsystem.open(which) {
                Ok(controller) => {
                    println!("{} -> player {}", controller.name(), self.pads.len() + 1);
                    self.pads.push(Pad {
                        controller,
                        buttons: Buttons::default(),
                        stick: Buttons::default(),
                    });
                }
                Err(err) => eprintln!("Cannot open controller {which}: {err}"),
            },
            Event::ControllerDeviceRemoved { which, .. } => {
                self.pads
                    .retain(|pad| pad.controller.instance_id() != which);
            }
            Event::ControllerButtonDown {
                which, button: b, ..
            } => {
                if let (Some(pad), Some(control)) = (self.pad(which), button(b)) {
                    press(&mut pad.buttons, control, true);
                }
            }
            Event::ControllerButtonUp {
                which, button: b, ..
            } => {
                if let (Some(pad), Some(control)) = (self.pad(which), button(b)) {
                    press(&mut pad.buttons, control, false);
                }
            }
            Event::ControllerAxisMotion {
                which, axis, value, ..
            } => {
                if let Some(pad) = self.pad(which) {
                    let (negative, positive) = match axis {
                        Axis::LeftX => (Control::Left, Control::Right),
                        Axis::LeftY => (Control::Up, Control::Down),
                        _ => return true,
                    };
                    press(&mut pad.stick, negative, value < -STICK_THRESHOLD);
                    press(&mut pad.stick, positive, value > STICK_THRESHOLD);
                }
            }
            _ => return false,
        }
        true
    }

    /// Buttons of player 1 (0) or 2 (1). Opposite directions cancel out,
    /// as a real D-pad cannot press both.
    pub fn buttons(&self, player: usize) -> Buttons {
        let mut buttons = self
            .pads
            .get(player)
            .map_or(Buttons::default(), |pad| merge(pad.buttons, pad.stick));
        if player == 0 {
            buttons = merge(buttons, self.keyboard);
        }
        if buttons.up && buttons.down {
            buttons.up = false;
            buttons.down = false;
        }
        if buttons.left && buttons.right {
            buttons.left = false;
            buttons.right = false;
        }
        buttons
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps4_face_buttons_in_a_row() {
        // SDL names buttons by position: X = Square, A = Cross, B = Circle
        assert_eq!(button(Button::X), Some(Control::A));
        assert_eq!(button(Button::A), Some(Control::B));
        assert_eq!(button(Button::B), Some(Control::C));
        assert_eq!(button(Button::Start), Some(Control::Start));
        assert_eq!(button(Button::Guide), None);
    }
}
