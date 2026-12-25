//! Line renderer: two scrolling planes, the window and the sprites,
//! composited by priority into an RGB frame buffer.

use super::{SCREEN_HEIGHT, Vdp};

/// A pixel before colour lookup: palette line and index (0 = transparent),
/// and its priority bit.
#[derive(Debug, Clone, Copy, Default)]
struct Dot {
    colour: u8,
    priority: bool,
}

impl Dot {
    fn opaque(self) -> bool {
        self.colour & 0x0f != 0
    }
}

/// 3-bit CRAM levels to 8-bit RGB.
const LEVELS: [u32; 8] = [0, 36, 73, 109, 146, 182, 219, 255];

impl Vdp {
    /// Horizontal resolution: 320 in H40 mode, 256 in H32.
    pub fn screen_width(&self) -> usize {
        if self.regs[12] & 0x01 != 0 { 320 } else { 256 }
    }

    fn plane_size(&self) -> (usize, usize) {
        let cells = |bits: u8| match bits & 3 {
            0 => 32,
            1 => 64,
            _ => 128,
        };
        (cells(self.regs[16]), cells(self.regs[16] >> 4))
    }

    fn plane_a_base(&self) -> usize {
        usize::from(self.regs[2] & 0x38) << 10
    }

    fn plane_b_base(&self) -> usize {
        usize::from(self.regs[4] & 0x07) << 13
    }

    fn window_base(&self) -> usize {
        let mask = if self.screen_width() == 320 {
            0x3c
        } else {
            0x3e
        };
        usize::from(self.regs[3] & mask) << 10
    }

    fn sprite_base(&self) -> usize {
        let mask = if self.screen_width() == 320 {
            0x7e
        } else {
            0x7f
        };
        usize::from(self.regs[5] & mask) << 9
    }

    fn hscroll_base(&self) -> usize {
        usize::from(self.regs[13] & 0x3f) << 10
    }

    fn vram_word(&self, addr: usize) -> u16 {
        let addr = addr & 0xfffe;
        u16::from_be_bytes([self.vram[addr], self.vram[addr + 1]])
    }

    /// RGB of a CRAM entry.
    pub fn rgb(&self, index: u8) -> u32 {
        let entry = self.cram[usize::from(index & 0x3f)];
        let r = LEVELS[usize::from((entry >> 1) & 7)];
        let g = LEVELS[usize::from((entry >> 5) & 7)];
        let b = LEVELS[usize::from((entry >> 9) & 7)];
        (r << 16) | (g << 8) | b
    }

    /// Pixel (`x`, `y`) of the 8x8 tile named by `entry`, with its palette.
    fn tile_dot(&self, entry: u16, x: usize, y: usize) -> Dot {
        let x = if entry & 0x0800 != 0 { 7 - x } else { x };
        let y = if entry & 0x1000 != 0 { 7 - y } else { y };
        let addr = usize::from(entry & 0x07ff) * 32 + y * 4 + x / 2;
        let byte = self.vram[addr & 0xffff];
        let index = if x & 1 == 0 { byte >> 4 } else { byte & 0x0f };
        Dot {
            colour: ((entry >> 9) as u8 & 0x30) | index,
            priority: entry & 0x8000 != 0,
        }
    }

    /// Horizontal scroll of planes A and B for `line`.
    fn hscroll(&self, line: usize) -> (u16, u16) {
        let row = match self.regs[11] & 3 {
            0 => 0,
            2 => line & !7,
            3 => line,
            // Mode 1 (invalid): repeats the first 8 lines
            _ => line & 7,
        };
        let addr = self.hscroll_base() + row * 4;
        (self.vram_word(addr), self.vram_word(addr + 2))
    }

    /// Vertical scroll of a plane (0 = A, 1 = B) for screen column `x`.
    fn vscroll(&self, plane: usize, x: usize) -> u16 {
        let column = if self.regs[11] & 0x04 != 0 {
            (x / 16) * 2
        } else {
            0
        };
        self.vsram.get(column + plane).copied().unwrap_or(0)
    }

    /// One scrolling plane over the line.
    fn render_plane(&self, plane: usize, line: usize, out: &mut [Dot]) {
        let base = if plane == 0 {
            self.plane_a_base()
        } else {
            self.plane_b_base()
        };
        let (width, height) = self.plane_size();
        let hscroll = if plane == 0 {
            self.hscroll(line).0
        } else {
            self.hscroll(line).1
        };
        let hscroll = usize::from(hscroll & 0x3ff);
        for (x, dot) in out.iter_mut().enumerate() {
            let vscroll = usize::from(self.vscroll(plane, x) & 0x3ff);
            let px = (x + (width * 8) * 4 - hscroll) % (width * 8);
            let py = (line + vscroll) % (height * 8);
            let entry = self.vram_word(base + ((py / 8) * width + px / 8) * 2);
            *dot = self.tile_dot(entry, px % 8, py % 8);
        }
    }

    /// Whether screen column `x` of `line` shows the window instead of A.
    fn in_window(&self, x: usize, line: usize) -> bool {
        let h = usize::from(self.regs[17] & 0x1f) * 16;
        let v = usize::from(self.regs[18] & 0x1f) * 8;
        let in_h = if self.regs[17] & 0x80 != 0 {
            x >= h
        } else {
            x < h
        };
        let in_v = if self.regs[18] & 0x80 != 0 {
            line >= v
        } else {
            line < v
        };
        in_h || in_v
    }

    /// The window, fixed (no scrolling), 64 cells wide in H40, 32 in H32.
    fn render_window(&self, line: usize, out: &mut [Dot]) {
        let width = if self.screen_width() == 320 { 64 } else { 32 };
        let base = self.window_base();
        for (x, dot) in out.iter_mut().enumerate() {
            if self.in_window(x, line) {
                let entry = self.vram_word(base + ((line / 8) * width + x / 8) * 2);
                *dot = self.tile_dot(entry, x % 8, line % 8);
            }
        }
    }

    /// Sprites on the line, in link order; the first one drawn wins.
    fn render_sprites(&self, line: usize, out: &mut [Dot]) {
        let h40 = self.screen_width() == 320;
        let (max_sprites, max_per_line) = if h40 { (80, 20) } else { (64, 16) };
        let base = self.sprite_base();
        let mut drawn = vec![false; out.len()];
        let mut index = 0;
        let mut on_line = 0;
        for _ in 0..max_sprites {
            let entry = base + index * 8;
            let y = usize::from(self.vram_word(entry) & 0x3ff);
            let size = self.vram[(entry + 2) & 0xffff];
            let link = usize::from(self.vram[(entry + 3) & 0xffff] & 0x7f);
            let attributes = self.vram_word(entry + 4);
            let x = usize::from(self.vram_word(entry + 6) & 0x1ff);
            let cells_wide = usize::from((size >> 2) & 3) + 1;
            let cells_high = usize::from(size & 3) + 1;
            let screen_line = line + 128;
            if screen_line >= y && screen_line < y + cells_high * 8 {
                on_line += 1;
                if on_line > max_per_line {
                    break;
                }
                let row = screen_line - y;
                let row = if attributes & 0x1000 != 0 {
                    cells_high * 8 - 1 - row
                } else {
                    row
                };
                for column in 0..cells_wide * 8 {
                    let Some(sx) = (x + column).checked_sub(128) else {
                        continue;
                    };
                    if sx >= out.len() || drawn[sx] {
                        continue;
                    }
                    let column = if attributes & 0x0800 != 0 {
                        cells_wide * 8 - 1 - column
                    } else {
                        column
                    };
                    // Cells go down each column first
                    let tile = (attributes & 0x07ff) as usize + (column / 8) * cells_high + row / 8;
                    let tile_entry = (attributes & 0xe000) | (tile as u16 & 0x07ff);
                    let dot = self.tile_dot(tile_entry, column % 8, row % 8);
                    if dot.opaque() {
                        out[sx] = dot;
                        drawn[sx] = true;
                    }
                }
            }
            if link == 0 || link >= max_sprites {
                break;
            }
            index = link;
        }
    }

    /// Renders active `line` into the frame buffer.
    pub(super) fn render_line(&mut self, line: usize) {
        if line >= SCREEN_HEIGHT {
            return;
        }
        let width = self.screen_width();
        let backdrop = self.regs[7] & 0x3f;
        let row = &mut self.frame_buffer[line * 320..(line + 1) * 320];
        row.fill(0);
        if self.regs[1] & 0x40 == 0 {
            // Display off: backdrop only
            let colour = self.rgb(backdrop);
            self.frame_buffer[line * 320..line * 320 + width].fill(colour);
            return;
        }
        let mut a = vec![Dot::default(); width];
        let mut b = vec![Dot::default(); width];
        let mut window = vec![Dot::default(); width];
        let mut sprites = vec![Dot::default(); width];
        self.render_plane(0, line, &mut a);
        self.render_plane(1, line, &mut b);
        self.render_window(line, &mut window);
        self.render_sprites(line, &mut sprites);
        for x in 0..width {
            let a = if self.in_window(x, line) {
                window[x]
            } else {
                a[x]
            };
            let (b, s) = (b[x], sprites[x]);
            // Back to front: backdrop, B, A, sprites, then the same with
            // the priority bit set
            let mut colour = backdrop;
            for (dot, high) in [
                (b, false),
                (a, false),
                (s, false),
                (b, true),
                (a, true),
                (s, true),
            ] {
                if dot.priority == high && dot.opaque() {
                    colour = dot.colour;
                }
            }
            self.frame_buffer[line * 320 + x] = self.rgb(colour);
        }
    }
}
