//! Memory maps of the 68000 and of the Z80.
//!
//! | 68000 address       | Device                                     |
//! |---------------------|--------------------------------------------|
//! | 000000-3FFFFF       | Cartridge                                  |
//! | A00000-A0FFFF       | Z80 space, when the 68000 holds its bus    |
//! | A10000-A1001F       | Version register, controller ports         |
//! | A11100              | Z80 bus request                            |
//! | A11200              | Z80 reset                                  |
//! | C00000-C0001F       | VDP ports, PSG at C00011                   |
//! | E00000-FFFFFF       | 64 KB of work RAM, mirrored                |
//!
//! | Z80 address | Device                                      |
//! |-------------|---------------------------------------------|
//! | 0000-3FFF   | 8 KB of sound RAM, mirrored                 |
//! | 4000-5FFF   | YM2612                                      |
//! | 6000-60FF   | Bank register (9 bits, written one by one)  |
//! | 7F11        | PSG                                         |
//! | 8000-FFFF   | 32 KB window on the 68000 space             |

use crate::cartridge::Cartridge;
use crate::io::Io;
use crate::vdp::{DmaRequest, Vdp};
use cpu_m68k::cpu_bus::Bus16;
use cpu_z80::cpu_bus::{Bus8, IoBus};

/// Everything the 68000 sees, the Z80 included (but not the 68000 itself).
#[derive(Debug)]
pub(crate) struct System {
    pub cartridge: Cartridge,
    pub ram: Box<[u8; 0x10000]>,
    pub z80_ram: Box<[u8; 0x2000]>,
    /// Bank of the Z80 window, bits 15-23 of the 68000 address
    pub z80_bank: u32,
    /// The 68000 asked for the Z80 bus (A11100)
    pub z80_busreq: bool,
    /// Z80 reset line held (A11200)
    pub z80_reset: bool,
    /// Reset just released: the Z80 starts over at 0
    pub z80_restart: bool,
    pub vdp: Vdp,
    pub io: Io,
}

impl System {
    /// The Z80 runs unless it is held in reset or has given its bus away.
    pub fn z80_running(&self) -> bool {
        !self.z80_busreq && !self.z80_reset
    }

    /// The 68000 may only touch the Z80 space while it holds the bus (a
    /// Z80 held in reset leaves it too, but games always request it).
    fn z80_bus_available(&self) -> bool {
        self.z80_busreq
    }

    // ------------------------------------------------------------ 68000

    fn read_byte_68k(&mut self, addr: u32) -> u8 {
        let addr = addr & 0xff_ffff;
        match addr {
            0x00_0000..=0x3f_ffff => self.cartridge.read(addr),
            0xa0_0000..=0xa0_ffff => {
                if self.z80_bus_available() {
                    self.read_z80(addr as u16 & 0x7fff)
                } else {
                    0xff
                }
            }
            0xa1_0000..=0xa1_001f => self.io.read(addr & 0x1f),
            // Bit 0: 0 when the bus has been granted
            0xa1_1100 => u8::from(!self.z80_bus_available()),
            0xa1_1101 => 0,
            0xc0_0000..=0xc0_001f => {
                let word = self.read_word_vdp(addr);
                if addr & 1 == 0 {
                    (word >> 8) as u8
                } else {
                    word as u8
                }
            }
            0xe0_0000..=0xff_ffff => self.ram[addr as usize & 0xffff],
            _ => 0xff,
        }
    }

    fn write_byte_68k(&mut self, addr: u32, value: u8) {
        let addr = addr & 0xff_ffff;
        match addr {
            0xa0_0000..=0xa0_ffff => {
                if self.z80_bus_available() {
                    self.write_z80(addr as u16 & 0x7fff, value);
                }
            }
            0xa1_0000..=0xa1_001f => self.io.write(addr & 0x1f, value),
            0xa1_1100 => self.z80_busreq = value & 1 != 0,
            0xa1_1200 => self.set_z80_reset(value & 1 == 0),
            // PSG: sound comes later
            0xc0_0011 | 0xc0_0013 | 0xc0_0015 | 0xc0_0017 => {}
            // A byte written to the VDP is seen on both halves of the bus
            0xc0_0000..=0xc0_001f => self.write_word_vdp(addr, u16::from_be_bytes([value, value])),
            0xe0_0000..=0xff_ffff => self.ram[addr as usize & 0xffff] = value,
            _ => {}
        }
    }

    fn set_z80_reset(&mut self, held: bool) {
        if self.z80_reset && !held {
            self.z80_restart = true;
        }
        self.z80_reset = held;
    }

    fn read_word_vdp(&mut self, addr: u32) -> u16 {
        match addr & 0x1f {
            0x00..=0x03 => self.vdp.read_data(),
            0x04..=0x07 => self.vdp.read_status(),
            0x08..=0x0f => self.vdp.hv_counter(),
            _ => 0xffff,
        }
    }

    fn write_word_vdp(&mut self, addr: u32, value: u16) {
        match addr & 0x1f {
            0x00..=0x03 => self.vdp.write_data(value),
            0x04..=0x07 => {
                self.vdp.write_control(value);
                if let Some(request) = self.vdp.take_dma_request() {
                    self.run_dma(request);
                }
            }
            _ => {}
        }
    }

    /// DMA from the 68000 bus to VRAM, CRAM or VSRAM. The source address
    /// wraps within its 128 KB block.
    fn run_dma(&mut self, request: DmaRequest) {
        let block = request.source & !0x1_ffff;
        let mut offset = request.source & 0x1_ffff;
        for _ in 0..request.length {
            let word = self.read_word(block | offset);
            self.vdp.dma_write(word);
            offset = (offset + 2) & 0x1_ffff;
        }
        self.vdp.finish_dma(request);
    }

    // -------------------------------------------------------------- Z80

    pub fn read_z80(&mut self, addr: u16) -> u8 {
        match addr {
            0x0000..=0x3fff => self.z80_ram[usize::from(addr & 0x1fff)],
            // YM2612 status: never busy until the sound chip exists
            0x4000..=0x5fff => 0,
            0x8000..=0xffff => {
                let addr = self.z80_bank << 15 | u32::from(addr & 0x7fff);
                match addr {
                    0x00_0000..=0x3f_ffff => self.cartridge.read(addr),
                    _ => 0xff,
                }
            }
            _ => 0xff,
        }
    }

    pub fn write_z80(&mut self, addr: u16, value: u8) {
        match addr {
            0x0000..=0x3fff => self.z80_ram[usize::from(addr & 0x1fff)] = value,
            // Bank register: one bit per write, from bit 15 up to bit 23
            0x6000..=0x60ff => {
                self.z80_bank = (self.z80_bank >> 1) | (u32::from(value & 1) << 8);
            }
            0x8000..=0xffff => {
                let addr = self.z80_bank << 15 | u32::from(addr & 0x7fff);
                if addr >= 0xe0_0000 {
                    self.ram[addr as usize & 0xffff] = value;
                }
            }
            // YM2612, PSG: sound comes later
            _ => {}
        }
    }
}

impl Bus16 for System {
    fn read_byte(&mut self, addr: u32) -> u8 {
        self.read_byte_68k(addr)
    }

    fn read_word(&mut self, addr: u32) -> u16 {
        let addr = addr & 0xff_fffe;
        match addr {
            0x00_0000..=0x3f_ffff => {
                u16::from_be_bytes([self.cartridge.read(addr), self.cartridge.read(addr + 1)])
            }
            0xc0_0000..=0xc0_001f => self.read_word_vdp(addr),
            0xe0_0000..=0xff_ffff => {
                let a = addr as usize & 0xffff;
                u16::from_be_bytes([self.ram[a], self.ram[a + 1]])
            }
            // Z80 space: the byte is repeated on both halves
            0xa0_0000..=0xa0_ffff => {
                let byte = self.read_byte_68k(addr);
                u16::from_be_bytes([byte, byte])
            }
            _ => u16::from_be_bytes([self.read_byte_68k(addr), self.read_byte_68k(addr + 1)]),
        }
    }

    fn write_byte(&mut self, addr: u32, value: u8) {
        self.write_byte_68k(addr, value);
    }

    fn write_word(&mut self, addr: u32, value: u16) {
        let addr = addr & 0xff_fffe;
        let [high, low] = value.to_be_bytes();
        match addr {
            0xc0_0000..=0xc0_000f => self.write_word_vdp(addr, value),
            // Only the high byte reaches the Z80 side and the control
            // registers (A11100, A11200)
            0xa0_0000..=0xa0_ffff | 0xa1_1100 | 0xa1_1200 => self.write_byte_68k(addr, high),
            0xe0_0000..=0xff_ffff => {
                let a = addr as usize & 0xffff;
                self.ram[a] = high;
                self.ram[a + 1] = low;
            }
            _ => {
                self.write_byte_68k(addr, high);
                self.write_byte_68k(addr + 1, low);
            }
        }
    }
}

impl cpu_m68k::Bus for System {
    /// Autovectored interrupts; acknowledging clears the VDP request.
    fn interrupt_ack(&mut self, level: u8) -> u8 {
        self.vdp.acknowledge(level);
        24 + level
    }
}

/// The Z80's view of the system.
pub(crate) struct Z80Bus<'a>(pub &'a mut System);

impl Bus8 for Z80Bus<'_> {
    fn read(&mut self, addr: u16) -> u8 {
        self.0.read_z80(addr)
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.0.write_z80(addr, value);
    }
}

/// No I/O ports are wired to the Z80 on the Mega Drive.
impl IoBus for Z80Bus<'_> {
    fn io_read(&mut self, _port: u16) -> u8 {
        0xff
    }

    fn io_write(&mut self, _port: u16, _value: u8) {}
}

impl cpu_z80::Bus for Z80Bus<'_> {}
