//! Sega Mega Drive / Genesis emulator.
//!
//! The two processors come from their own crates: [`cpu_m68k`] runs the
//! game, [`cpu_z80`] usually drives the sound. This crate wires them to the
//! memory map, the VDP, the controller ports, and keeps them in step on the
//! master clock (53.69 MHz NTSC: 68000 at /7, Z80 at /15).
//!
//! ```no_run
//! use megadrive::{Megadrive, Region};
//!
//! let rom = std::fs::read("game.bin").unwrap();
//! let mut console = Megadrive::new(rom, Region::Usa).unwrap();
//! loop {
//!     console.run_frame();
//! }
//! ```

mod bus;
pub mod cartridge;
pub mod io;
pub mod vdp;

pub use cartridge::{Cartridge, CartridgeError};
pub use io::{Buttons, Region};

use bus::{System, Z80Bus};
use io::Io;
use vdp::Vdp;

/// Master clocks per 68000 clock.
const M68K_DIVIDER: u64 = 7;
/// Master clocks per Z80 clock.
const Z80_DIVIDER: u64 = 15;

/// The console.
#[derive(Debug)]
pub struct Megadrive {
    pub m68k: cpu_m68k::Cpu,
    pub z80: cpu_z80::Cpu,
    system: System,
    /// Master clocks run by the 68000, and by the Z80
    clock: u64,
    z80_clock: u64,
}

impl Megadrive {
    /// Powers on the console with a cartridge.
    pub fn new(rom: Vec<u8>, region: Region) -> Result<Self, CartridgeError> {
        let system = System {
            cartridge: Cartridge::new(rom)?,
            ram: Box::new([0; 0x10000]),
            z80_ram: Box::new([0; 0x2000]),
            z80_bank: 0,
            z80_busreq: false,
            // The Z80 starts held in reset; the game releases it
            z80_reset: true,
            z80_restart: false,
            vdp: Vdp::new(region.pal()),
            io: Io::new(region),
        };
        let mut console = Megadrive {
            m68k: cpu_m68k::Cpu::new(),
            z80: cpu_z80::Cpu::new(),
            system,
            clock: 0,
            z80_clock: 0,
        };
        console.reset();
        Ok(console)
    }

    /// Reset button: both processors start over, memory is kept.
    pub fn reset(&mut self) {
        self.system.z80_busreq = false;
        self.system.z80_reset = true;
        self.z80.reset();
        self.m68k.reset(&mut self.system);
    }

    pub fn cartridge(&self) -> &Cartridge {
        &self.system.cartridge
    }

    pub fn vdp(&self) -> &Vdp {
        &self.system.vdp
    }

    /// The last frame as 0RGB pixels, rows of [`vdp::SCREEN_WIDTH`] of which
    /// the first [`Megadrive::screen_width`] are used.
    pub fn frame_buffer(&self) -> &[u32] {
        self.system.vdp.frame_buffer()
    }

    /// 320 or 256 pixels, as the game selected.
    pub fn screen_width(&self) -> usize {
        self.system.vdp.screen_width()
    }

    /// 68000 work RAM.
    pub fn ram(&self) -> &[u8; 0x10000] {
        &self.system.ram
    }

    /// Z80 sound RAM.
    pub fn z80_ram(&self) -> &[u8; 0x2000] {
        &self.system.z80_ram
    }

    /// Master clocks since power-on.
    pub fn clock(&self) -> u64 {
        self.clock
    }

    /// Pad on port 0 or 1.
    pub fn set_buttons(&mut self, port: usize, buttons: Buttons) {
        self.system.io.pads[port] = buttons;
    }

    /// One 68000 instruction (or interrupt), then the Z80 and the VDP catch
    /// up. Returns the master clocks spent.
    pub fn step(&mut self) -> u32 {
        let clocks = u64::from(self.m68k.step(&mut self.system)) * M68K_DIVIDER;
        self.clock += clocks;
        self.system.vdp.advance(clocks as u32);

        if self.system.z80_restart {
            self.system.z80_restart = false;
            self.z80.reset();
        }
        self.z80.set_int(self.system.vdp.z80_interrupt());
        while self.z80_clock < self.clock {
            if self.system.z80_running() {
                let t_states = self.z80.step(&mut Z80Bus(&mut self.system));
                self.z80_clock += u64::from(t_states) * Z80_DIVIDER;
            } else {
                self.z80_clock = self.clock;
            }
        }

        self.m68k.set_ipl(self.system.vdp.interrupt_level());
        clocks as u32
    }

    /// Runs until the VDP starts a new frame.
    pub fn run_frame(&mut self) {
        let frame = self.system.vdp.frame();
        while self.system.vdp.frame() == frame {
            self.step();
        }
    }
}
