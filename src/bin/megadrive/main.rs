//! Plays a cartridge in a window, with the keyboard or game controllers.
//!
//! ```sh
//! megadrive game.bin [--region us|eu|jp]
//! ```
//!
//! Keys besides the pad: P pause, R reset, Escape or Q quit.

mod input;
mod screen;

use megadrive::{Megadrive, Region};
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use std::time::{Duration, Instant};

fn usage() -> ! {
    eprintln!("usage: megadrive <rom> [--region us|eu|jp]");
    std::process::exit(2);
}

fn main() -> Result<(), String> {
    let mut rom_path = None;
    let mut region = Region::Usa;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--region" => {
                region = match args.next().as_deref() {
                    Some("us") => Region::Usa,
                    Some("eu") => Region::Europe,
                    Some("jp") => Region::Japan,
                    _ => usage(),
                }
            }
            _ if rom_path.is_none() => rom_path = Some(arg),
            _ => usage(),
        }
    }
    let Some(rom_path) = rom_path else { usage() };

    let rom = std::fs::read(&rom_path).map_err(|err| format!("{rom_path}: {err}"))?;
    let mut console = Megadrive::new(rom, region).map_err(|err| err.to_string())?;
    let title = match console.cartridge().overseas_title() {
        name if name.is_empty() => "Mega Drive".to_string(),
        name => name,
    };

    let sdl = sdl2::init()?;
    let mut screen = screen::Screen::new(&sdl, &title)?;
    let mut input = input::Input::new(&sdl)?;
    let mut events = sdl.event_pump()?;

    // 59.92 Hz in NTSC, 49.70 Hz in PAL
    let frame_time = if region.pal() {
        Duration::from_secs_f64(1.0 / 49.70)
    } else {
        Duration::from_secs_f64(1.0 / 59.92)
    };
    let mut next_frame = Instant::now();
    let mut paused = false;

    'running: loop {
        for event in events.poll_iter() {
            if input.handle(&event) {
                continue;
            }
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape | Keycode::Q),
                    ..
                } => break 'running,
                Event::KeyDown {
                    keycode: Some(Keycode::P),
                    repeat: false,
                    ..
                } => paused = !paused,
                Event::KeyDown {
                    keycode: Some(Keycode::R),
                    repeat: false,
                    ..
                } => console.reset(),
                Event::Window {
                    win_event: WindowEvent::SizeChanged(..),
                    ..
                } => screen.resize(),
                _ => {}
            }
        }

        if !paused {
            console.set_buttons(0, input.buttons(0));
            console.set_buttons(1, input.buttons(1));
            console.run_frame();
        }
        screen.present(console.frame_buffer(), console.screen_width());

        next_frame += frame_time;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep(next_frame - now);
        } else if now - next_frame > frame_time * 4 {
            // Too far behind (window moved, machine busy): start again
            next_frame = now;
        }
    }
    Ok(())
}
