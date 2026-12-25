//! Cartridge ROM and its header.

use std::fmt;

/// Why a ROM was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CartridgeError {
    /// Smaller than the header (0x200 bytes).
    TooSmall(usize),
    /// Larger than the 4 MB cartridge space.
    TooLarge(usize),
}

impl fmt::Display for CartridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CartridgeError::TooSmall(size) => write!(f, "ROM too small ({size} bytes)"),
            CartridgeError::TooLarge(size) => write!(f, "ROM larger than 4 MB ({size} bytes)"),
        }
    }
}

impl std::error::Error for CartridgeError {}

/// A raw (`.bin`, `.md`) cartridge image, big-endian as the 68000 sees it.
#[derive(Debug, Clone)]
pub struct Cartridge {
    rom: Vec<u8>,
}

impl Cartridge {
    /// Header area at 0x100-0x1FF, then the program.
    pub const HEADER_END: usize = 0x200;
    /// Cartridge space of the 68000.
    pub const MAX_SIZE: usize = 0x40_0000;

    pub fn new(rom: Vec<u8>) -> Result<Self, CartridgeError> {
        if rom.len() < Self::HEADER_END {
            return Err(CartridgeError::TooSmall(rom.len()));
        }
        if rom.len() > Self::MAX_SIZE {
            return Err(CartridgeError::TooLarge(rom.len()));
        }
        Ok(Cartridge { rom })
    }

    pub fn rom(&self) -> &[u8] {
        &self.rom
    }

    /// Byte of the cartridge space, 0xFF past the end of the ROM.
    pub fn read(&self, addr: u32) -> u8 {
        self.rom.get(addr as usize).copied().unwrap_or(0xff)
    }

    fn text(&self, start: usize, len: usize) -> String {
        let bytes = &self.rom[start..start + len];
        let text: String = bytes
            .iter()
            .map(|&b| {
                if b.is_ascii_graphic() || b == b' ' {
                    b as char
                } else {
                    ' '
                }
            })
            .collect();
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// "SEGA MEGA DRIVE", "SEGA GENESIS"...
    pub fn system(&self) -> String {
        self.text(0x100, 16)
    }

    /// Whether the header starts with "SEGA", as the console's TMSS checks.
    pub fn has_sega_header(&self) -> bool {
        &self.rom[0x100..0x104] == b"SEGA" || &self.rom[0x101..0x105] == b"SEGA"
    }

    /// Title for the domestic (Japanese) market.
    pub fn domestic_title(&self) -> String {
        self.text(0x120, 48)
    }

    /// Title for the other markets.
    pub fn overseas_title(&self) -> String {
        self.text(0x150, 48)
    }

    /// Product code, such as "GM 00001009-00".
    pub fn serial(&self) -> String {
        self.text(0x180, 14)
    }

    /// Checksum stored in the header.
    pub fn header_checksum(&self) -> u16 {
        u16::from_be_bytes([self.rom[0x18e], self.rom[0x18f]])
    }

    /// Sum of the words from 0x200 to the end, as the games compute it.
    pub fn computed_checksum(&self) -> u16 {
        self.rom[Self::HEADER_END..]
            .chunks(2)
            .map(|word| u16::from_be_bytes([word[0], *word.get(1).unwrap_or(&0)]))
            .fold(0u16, u16::wrapping_add)
    }

    /// Region codes: "J", "U", "E", "JUE"... (or the newer hex digit).
    pub fn regions(&self) -> String {
        self.text(0x1f0, 3)
    }
}
