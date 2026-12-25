//! VDP: DMA and the line renderer, driven through its ports.

use megadrive::vdp::{CLOCKS_PER_LINE, SCREEN_WIDTH, Vdp};

fn reg(vdp: &mut Vdp, register: u16, value: u8) {
    vdp.write_control(0x8000 | (register << 8) | u16::from(value));
}

/// Access code: VRAM write 1, CRAM write 3, VSRAM write 5.
fn set_address(vdp: &mut Vdp, code: u16, addr: u16) {
    vdp.write_control(((code & 3) << 14) | (addr & 0x3fff));
    vdp.write_control(((code >> 2) << 4) | (addr >> 14));
}

fn write(vdp: &mut Vdp, code: u16, addr: u16, words: &[u16]) {
    set_address(vdp, code, addr);
    for word in words {
        vdp.write_data(*word);
    }
}

const VRAM: u16 = 1;
const CRAM: u16 = 3;
const VSRAM: u16 = 5;

const RED: u16 = 0x000e;
const GREEN: u16 = 0x00e0;
const BLUE: u16 = 0x0e00;

/// H40, display on, plane A at C000, B at E000, window at B000, sprites at
/// F000, scroll table at FC00, planes of 64x32 cells, auto-increment 2.
fn vdp() -> Vdp {
    let mut vdp = Vdp::new(false);
    for (register, value) in [
        (0, 0x04),
        (1, 0x44),
        (2, 0x30),
        (3, 0x2c),
        (4, 0x07),
        (5, 0x78),
        (7, 0x00),
        (11, 0x00),
        (12, 0x81),
        (13, 0x3f),
        (15, 0x02),
        (16, 0x01),
    ] {
        reg(&mut vdp, register, value);
    }
    vdp
}

/// Tile `index` filled with colour `colour` (0-15).
fn solid_tile(vdp: &mut Vdp, index: u16, colour: u16) {
    let row = colour * 0x1111;
    write(vdp, VRAM, index * 32, &[row; 16]);
}

fn frame(vdp: &mut Vdp) {
    vdp.advance(CLOCKS_PER_LINE * 262);
}

fn pixel(vdp: &Vdp, x: usize, y: usize) -> u32 {
    vdp.frame_buffer()[y * SCREEN_WIDTH + x]
}

#[test]
fn display_off_shows_the_backdrop() {
    let mut vdp = vdp();
    reg(&mut vdp, 1, 0x04);
    reg(&mut vdp, 7, 0x05);
    write(&mut vdp, CRAM, 5 * 2, &[RED]);
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 0, 0), 0xff0000);
    assert_eq!(pixel(&vdp, 319, 223), 0xff0000);
}

#[test]
fn plane_a_tile_and_scrolling() {
    let mut vdp = vdp();
    write(&mut vdp, CRAM, 3 * 2, &[GREEN]);
    solid_tile(&mut vdp, 1, 3);
    write(&mut vdp, VRAM, 0xc000, &[0x0001]);
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 0, 0), 0x00ff00);
    assert_eq!(pixel(&vdp, 7, 7), 0x00ff00);
    assert_eq!(pixel(&vdp, 8, 0), 0, "backdrop is colour 0, black");
    assert_eq!(pixel(&vdp, 0, 8), 0);

    // Scrolled 4 pixels right and 2 lines up
    write(&mut vdp, VRAM, 0xfc00, &[4]);
    write(&mut vdp, VSRAM, 0, &[2]);
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 3, 0), 0);
    assert_eq!(pixel(&vdp, 4, 0), 0x00ff00);
    assert_eq!(pixel(&vdp, 11, 5), 0x00ff00);
    assert_eq!(pixel(&vdp, 4, 6), 0);
}

#[test]
fn horizontal_flip_and_palette_line() {
    let mut vdp = vdp();
    write(&mut vdp, CRAM, (16 + 1) * 2, &[BLUE]);
    // Tile 1: only its leftmost pixel of each row is set
    write(&mut vdp, VRAM, 32, &[0x1000, 0x0000].repeat(8));
    // Palette line 1, horizontal flip
    write(&mut vdp, VRAM, 0xc000, &[0x2000 | 0x0800 | 1]);
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 0, 0), 0);
    assert_eq!(pixel(&vdp, 7, 0), 0x0000ff);
}

#[test]
fn priority_puts_plane_b_over_plane_a() {
    let mut vdp = vdp();
    write(&mut vdp, CRAM, 0, &[0, RED, GREEN]);
    solid_tile(&mut vdp, 1, 1);
    solid_tile(&mut vdp, 2, 2);
    write(&mut vdp, VRAM, 0xc000, &[0x0001, 0x0001]); // A: red, low
    write(&mut vdp, VRAM, 0xe000, &[0x0002, 0x8002]); // B: green, low then high
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 0, 0), 0xff0000, "A over B at the same priority");
    assert_eq!(pixel(&vdp, 8, 0), 0x00ff00, "high B over low A");
}

#[test]
fn sprite_over_the_planes() {
    let mut vdp = vdp();
    write(&mut vdp, CRAM, 0, &[0, RED]);
    write(&mut vdp, CRAM, 17 * 2, &[BLUE]);
    solid_tile(&mut vdp, 1, 1);
    solid_tile(&mut vdp, 2, 1);
    solid_tile(&mut vdp, 3, 1); // second cell of the sprite
    write(&mut vdp, VRAM, 0xc000, &[0x0001; 64 * 4]);
    // Sprite 0: y 10, 2x1 cells, no link, tile 2 palette 1, x 20
    write(
        &mut vdp,
        VRAM,
        0xf000,
        &[128 + 10, 0x0400, 0x2002, 128 + 20],
    );
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 19, 10), 0xff0000);
    assert_eq!(pixel(&vdp, 20, 10), 0x0000ff);
    assert_eq!(pixel(&vdp, 35, 17), 0x0000ff);
    assert_eq!(pixel(&vdp, 36, 10), 0xff0000);
    assert_eq!(pixel(&vdp, 20, 18), 0xff0000);
}

#[test]
fn window_replaces_plane_a() {
    let mut vdp = vdp();
    write(&mut vdp, CRAM, 0, &[0, RED, GREEN]);
    solid_tile(&mut vdp, 1, 1);
    solid_tile(&mut vdp, 2, 2);
    write(&mut vdp, VRAM, 0xc000, &[0x0001; 64 * 4]);
    // Window on the first 8 lines, all of it green
    write(&mut vdp, VRAM, 0xb000, &[0x0002; 40]);
    reg(&mut vdp, 18, 0x01);
    frame(&mut vdp);
    assert_eq!(pixel(&vdp, 100, 0), 0x00ff00);
    assert_eq!(pixel(&vdp, 100, 8), 0xff0000);
}

#[test]
fn dma_fill_and_copy() {
    let mut vdp = vdp();
    reg(&mut vdp, 1, 0x54); // DMA enabled
    reg(&mut vdp, 15, 1);
    // Fill at 0x100 with 0xAB: a normal word write, then the high byte
    // at address ^ 1, 16 times
    reg(&mut vdp, 19, 16);
    reg(&mut vdp, 20, 0);
    reg(&mut vdp, 23, 0x80);
    vdp.write_control(0x4100);
    vdp.write_control(0x0080);
    vdp.write_data(0xab00);
    assert_eq!(vdp.vram[0x100], 0xab);
    assert!(vdp.vram[0x102..0x110].iter().all(|&b| b == 0xab));
    assert_eq!(vdp.vram[0x110], 0);

    // Copy 14 of them to 0x200
    reg(&mut vdp, 19, 14);
    reg(&mut vdp, 21, 0x02);
    reg(&mut vdp, 22, 0x01);
    reg(&mut vdp, 23, 0xc0);
    vdp.write_control(0x0200);
    vdp.write_control(0x00c0);
    assert!(vdp.vram[0x200..0x20e].iter().all(|&b| b == 0xab));
    assert_eq!(vdp.vram[0x20e], 0);
}
