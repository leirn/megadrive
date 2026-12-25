//! I/O area at 0xA10000: version register and the three controller ports.

/// State of a 3-button pad, `true` when pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Buttons {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub a: bool,
    pub b: bool,
    pub c: bool,
    pub start: bool,
}

/// Region and model, read by games at 0xA10001.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    /// Japanese Mega Drive, 60 Hz
    Japan,
    /// Genesis, 60 Hz
    Usa,
    /// European Mega Drive, 50 Hz
    Europe,
}

impl Region {
    /// Version register: bit 7 overseas, bit 6 PAL, bit 5 no expansion
    /// unit, version 0 (no TMSS).
    pub fn version_register(self) -> u8 {
        match self {
            Region::Japan => 0x20,
            Region::Usa => 0xa0,
            Region::Europe => 0xe0,
        }
    }

    /// Whether the console runs at 50 Hz.
    pub fn pal(self) -> bool {
        self == Region::Europe
    }
}

#[derive(Debug)]
pub(crate) struct Io {
    region: Region,
    pub pads: [Buttons; 2],
    /// Last value written to each data port.
    data: [u8; 3],
    /// Direction of each bit, 1 = output.
    control: [u8; 3],
}

impl Io {
    pub fn new(region: Region) -> Self {
        Io {
            region,
            pads: [Buttons::default(); 2],
            data: [0; 3],
            control: [0; 3],
        }
    }

    /// Register at 0xA10000 + `offset` (byte access, odd addresses).
    pub fn read(&self, offset: u32) -> u8 {
        match offset & 0x1f {
            0x00 | 0x01 => self.region.version_register(),
            0x02 | 0x03 => self.read_data(0),
            0x04 | 0x05 => self.read_data(1),
            0x06 | 0x07 => self.read_data(2),
            0x08 | 0x09 => self.control[0],
            0x0a | 0x0b => self.control[1],
            0x0c | 0x0d => self.control[2],
            _ => 0,
        }
    }

    pub fn write(&mut self, offset: u32, value: u8) {
        match offset & 0x1f {
            0x02 | 0x03 => self.data[0] = value,
            0x04 | 0x05 => self.data[1] = value,
            0x06 | 0x07 => self.data[2] = value,
            0x08 | 0x09 => self.control[0] = value,
            0x0a | 0x0b => self.control[1] = value,
            0x0c | 0x0d => self.control[2] = value,
            _ => {}
        }
    }

    /// Input bits from the device, output bits from the last write.
    fn read_data(&self, port: usize) -> u8 {
        let output = self.control[port] & 0x7f;
        // TH (bit 6) is pulled up when it is an input
        let th = if output & 0x40 != 0 {
            self.data[port] & 0x40 != 0
        } else {
            true
        };
        let input = match self.pads.get(port) {
            Some(pad) => Self::pad_lines(pad, th),
            None => 0x7f,
        };
        (self.data[port] & 0x80) | (self.data[port] & output) | (input & !output & 0x7f)
    }

    /// Lines of a 3-button pad, active low, selected by TH.
    fn pad_lines(pad: &Buttons, th: bool) -> u8 {
        let bit = |pressed: bool, mask: u8| if pressed { 0 } else { mask };
        if th {
            0x40 | bit(pad.c, 0x20)
                | bit(pad.b, 0x10)
                | bit(pad.right, 0x08)
                | bit(pad.left, 0x04)
                | bit(pad.down, 0x02)
                | bit(pad.up, 0x01)
        } else {
            // Bits 2 and 3 low: a pad is connected
            bit(pad.start, 0x20) | bit(pad.a, 0x10) | bit(pad.down, 0x02) | bit(pad.up, 0x01)
        }
    }
}
