//! Runs a ROM for a number of frames and saves the last one as a PPM image.
//!
//! ```sh
//! cargo run --release --example screenshot -- game.bin 120 shot.ppm
//! ```

use megadrive::vdp::{SCREEN_HEIGHT, SCREEN_WIDTH};
use megadrive::{Megadrive, Region};
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [path, frames, output] = &args[..] else {
        eprintln!("usage: screenshot <rom> <frames> <output.ppm>");
        std::process::exit(2);
    };
    let rom = std::fs::read(path).expect("cannot read the ROM");
    let mut console = Megadrive::new(rom, Region::Usa).expect("not a cartridge");
    for _ in 0..frames.parse::<usize>().expect("frames: a number") {
        console.run_frame();
    }

    let width = console.screen_width();
    let mut image = format!("P6\n{width} {SCREEN_HEIGHT}\n255\n").into_bytes();
    for row in console.frame_buffer().chunks(SCREEN_WIDTH) {
        for pixel in &row[..width] {
            image.extend_from_slice(&pixel.to_be_bytes()[1..]);
        }
    }
    let mut file = std::fs::File::create(output).expect("cannot create the image");
    file.write_all(&image).expect("cannot write the image");
    println!("{width}x{SCREEN_HEIGHT} after {frames} frames -> {output}");
}
