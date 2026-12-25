//! Video Display Processor, first part: ports, registers, memories, line
//! timing and interrupts. DMA and rendering come next.

/// Master clocks per scanline.
pub const CLOCKS_PER_LINE: u32 = 3420;
/// Active lines in 224-line mode.
const ACTIVE_LINES: u16 = 224;

#[derive(Debug)]
pub struct Vdp {
    pub regs: [u8; 24],
    pub vram: Box<[u8; 0x10000]>,
    /// 64 colours, 9 bits each (----BBB-GGG-RRR-)
    pub cram: [u16; 64],
    /// Vertical scroll, 40 entries
    pub vsram: [u16; 40],
    lines_per_frame: u16,
    line: u16,
    line_clock: u32,
    frame: u64,
    /// Address and access code of the control port
    address: u16,
    code: u8,
    second_word: bool,
    vint_pending: bool,
    hint_pending: bool,
    hint_counter: u8,
}

impl Vdp {
    pub fn new(pal: bool) -> Self {
        Vdp {
            regs: [0; 24],
            vram: Box::new([0; 0x10000]),
            cram: [0; 64],
            vsram: [0; 40],
            lines_per_frame: if pal { 313 } else { 262 },
            line: 0,
            line_clock: 0,
            frame: 0,
            address: 0,
            code: 0,
            second_word: false,
            vint_pending: false,
            hint_pending: false,
            hint_counter: 0,
        }
    }

    /// Frames completed since power-on.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Current scanline, 0 at the top of the active display.
    pub fn line(&self) -> u16 {
        self.line
    }

    fn vblank(&self) -> bool {
        self.line >= ACTIVE_LINES
    }

    /// Moves the beam on by `clocks` master clocks.
    pub fn advance(&mut self, clocks: u32) {
        self.line_clock += clocks;
        while self.line_clock >= CLOCKS_PER_LINE {
            self.line_clock -= CLOCKS_PER_LINE;
            self.end_of_line();
        }
    }

    fn end_of_line(&mut self) {
        // The horizontal counter runs on active lines (and the one after),
        // and is reloaded during vertical blanking
        if self.line <= ACTIVE_LINES {
            if self.hint_counter == 0 {
                self.hint_counter = self.regs[10];
                self.hint_pending = true;
            } else {
                self.hint_counter -= 1;
            }
        } else {
            self.hint_counter = self.regs[10];
        }
        self.line += 1;
        if self.line == ACTIVE_LINES {
            self.vint_pending = true;
        }
        if self.line == self.lines_per_frame {
            self.line = 0;
            self.frame += 1;
        }
    }

    /// Level requested from the 68000: 6 for vertical, 4 for horizontal.
    pub fn interrupt_level(&self) -> u8 {
        if self.vint_pending && self.regs[1] & 0x20 != 0 {
            6
        } else if self.hint_pending && self.regs[0] & 0x10 != 0 {
            4
        } else {
            0
        }
    }

    pub fn acknowledge(&mut self, level: u8) {
        match level {
            6 => self.vint_pending = false,
            4 => self.hint_pending = false,
            _ => {}
        }
    }

    /// The Z80 /INT line, held during the first line of vertical blanking.
    pub fn z80_interrupt(&self) -> bool {
        self.line == ACTIVE_LINES
    }

    // ---------------------------------------------------------------- Ports

    /// Status register: FIFO empty, VINT occurred, vertical blanking.
    pub fn read_status(&mut self) -> u16 {
        self.second_word = false;
        let mut status = 0x3400 | 0x0200;
        if self.vint_pending {
            status |= 0x0080;
        }
        if self.vblank() || self.regs[1] & 0x40 == 0 {
            status |= 0x0008;
        }
        status
    }

    /// HV counter: vertical counter in the high byte (NTSC jumps from
    /// 0xEA to 0xE5), horizontal in the low byte.
    pub fn hv_counter(&self) -> u16 {
        let v = if self.lines_per_frame == 262 && self.line > 0xea {
            self.line - 6
        } else {
            self.line
        } as u8;
        let h = (self.line_clock * 256 / CLOCKS_PER_LINE) as u8;
        u16::from_be_bytes([v, h])
    }

    pub fn write_control(&mut self, value: u16) {
        if self.second_word {
            self.second_word = false;
            self.address = (self.address & 0x3fff) | ((value & 3) << 14);
            self.code = (self.code & 0x03) | ((value >> 2) as u8 & 0x3c);
            // DMA (code bit 5) comes with the next step
        } else if value & 0xc000 == 0x8000 {
            let reg = usize::from((value >> 8) & 0x1f);
            if reg < self.regs.len() {
                self.regs[reg] = value as u8;
            }
        } else {
            self.second_word = true;
            self.code = (self.code & 0x3c) | (value >> 14) as u8;
            self.address = (self.address & 0xc000) | (value & 0x3fff);
        }
    }

    fn increment(&mut self) {
        self.address = self.address.wrapping_add(u16::from(self.regs[15]));
    }

    pub fn write_data(&mut self, value: u16) {
        self.second_word = false;
        match self.code & 0x0f {
            1 => {
                let [high, low] = value.to_be_bytes();
                let a = usize::from(self.address);
                // An odd address swaps the bytes
                self.vram[a] = if a & 1 == 0 { high } else { low };
                self.vram[a ^ 1] = if a & 1 == 0 { low } else { high };
            }
            3 => self.cram[usize::from(self.address >> 1) & 0x3f] = value & 0x0eee,
            5 => {
                if let Some(entry) = self.vsram.get_mut(usize::from(self.address >> 1)) {
                    *entry = value & 0x07ff;
                }
            }
            _ => {}
        }
        self.increment();
    }

    pub fn read_data(&mut self) -> u16 {
        self.second_word = false;
        let a = usize::from(self.address);
        let value = match self.code & 0x0f {
            0 => u16::from_be_bytes([self.vram[a & !1], self.vram[a | 1]]),
            4 => self.vsram.get(a >> 1).copied().unwrap_or(0),
            8 => self.cram[(a >> 1) & 0x3f],
            _ => 0,
        };
        self.increment();
        value
    }
}
