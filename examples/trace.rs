//! Loads a ROM, prints its header, then traces the first 68000 instructions.
//!
//! ```sh
//! cargo run --release --example trace -- game.bin [instructions] [frames]
//! ```
//!
//! With `frames`, the console first runs that many frames silently, so the
//! trace starts later in the game.

use megadrive::{Megadrive, Region};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: trace <rom> [instructions] [frames]");
        std::process::exit(2);
    };
    let steps: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(100);
    let frames: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);

    let rom = std::fs::read(&path).expect("cannot read the ROM");
    let mut console = Megadrive::new(rom, Region::Usa).expect("not a cartridge");
    let cartridge = console.cartridge();
    println!("System:   {}", cartridge.system());
    println!("Title:    {}", cartridge.overseas_title());
    println!("Serial:   {}", cartridge.serial());
    println!("Regions:  {}", cartridge.regions());
    println!(
        "Checksum: {:04x} (computed {:04x})",
        cartridge.header_checksum(),
        cartridge.computed_checksum()
    );

    for _ in 0..frames {
        console.run_frame();
    }

    for _ in 0..steps {
        let cpu = &console.m68k;
        let opcode = cpu.prefetch[0];
        let regs = &cpu.regs;
        println!(
            "{:06x}  {opcode:04x}  {:<40} d0={:08x} d1={:08x} a0={:08x} a7={:08x} sr={:04x} line={}",
            regs.pc,
            format!("{:?}", cpu_m68k::decode(opcode)),
            regs.d[0],
            regs.d[1],
            regs.a[0],
            regs.sp(),
            regs.sr,
            console.vdp().line(),
        );
        console.step();
    }
}
