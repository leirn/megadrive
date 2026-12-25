//! Small hand-assembled cartridges that exercise the memory map, the Z80
//! handover and the VDP interrupts.

use megadrive::{Buttons, Megadrive, Region};

const START: u32 = 0x200;
const VINT_HANDLER: u32 = 0x1000;

/// A cartridge: vectors, a header, the program at START and an RTE-ended
/// vertical interrupt handler at VINT_HANDLER.
fn cartridge(program: &[u16], vint: &[u16]) -> Vec<u8> {
    let mut rom = vec![0u8; 0x2000];
    let mut long =
        |addr: usize, value: u32| rom[addr..addr + 4].copy_from_slice(&value.to_be_bytes());
    long(0, 0x00ff_fe00); // stack at the top of work RAM
    long(4, START);
    for vector in 2..64 {
        long(vector * 4, 0x1800); // stray exceptions: STOP there
    }
    long(30 * 4, VINT_HANDLER); // level 6 autovector
    rom[0x100..0x110].copy_from_slice(b"SEGA MEGA DRIVE ");
    rom[0x150..0x15b].copy_from_slice(b"BOOT TEST  ");
    rom[0x1f0] = b'U';
    let mut words = |addr: u32, code: &[u16]| {
        for (i, word) in code.iter().enumerate() {
            let a = addr as usize + 2 * i;
            rom[a..a + 2].copy_from_slice(&word.to_be_bytes());
        }
    };
    words(START, program);
    words(VINT_HANDLER, vint);
    words(0x1800, &[0x4e72, 0x2700]);
    rom
}

// A few 68000 encodings
fn move_w_imm_abs(value: u16, addr: u32) -> Vec<u16> {
    vec![0x33fc, value, (addr >> 16) as u16, addr as u16]
}
fn move_b_imm_abs(value: u8, addr: u32) -> Vec<u16> {
    vec![0x13fc, u16::from(value), (addr >> 16) as u16, addr as u16]
}
fn move_b_abs_abs(src: u32, dst: u32) -> Vec<u16> {
    vec![
        0x13f9,
        (src >> 16) as u16,
        src as u16,
        (dst >> 16) as u16,
        dst as u16,
    ]
}
fn addq_w_1_abs(addr: u32) -> Vec<u16> {
    vec![0x5279, (addr >> 16) as u16, addr as u16]
}
const MOVE_TO_SR_2000: [u16; 2] = [0x46fc, 0x2000];
const LOOP: u16 = 0x60fe; // BRA.s *
const RTE: u16 = 0x4e73;

fn program(parts: &[Vec<u16>]) -> Vec<u16> {
    let mut code: Vec<u16> = parts.concat();
    code.push(LOOP);
    code
}

fn console(program: &[u16], vint: &[u16]) -> Megadrive {
    Megadrive::new(cartridge(program, vint), Region::Usa).unwrap()
}

#[test]
fn header_is_parsed() {
    let console = console(&[LOOP], &[RTE]);
    let cartridge = console.cartridge();
    assert!(cartridge.has_sega_header());
    assert_eq!(cartridge.system(), "SEGA MEGA DRIVE");
    assert_eq!(cartridge.overseas_title(), "BOOT TEST");
    assert_eq!(cartridge.regions(), "U");
}

#[test]
fn work_ram_is_mirrored() {
    let code = program(&[
        move_w_imm_abs(0x1234, 0xff_0000),
        move_w_imm_abs(0x5678, 0xe0_0002),
    ]);
    let mut console = console(&code, &[RTE]);
    for _ in 0..4 {
        console.step();
    }
    assert_eq!(&console.ram()[0..4], &[0x12, 0x34, 0x56, 0x78]);
}

#[test]
fn version_register_and_pad() {
    let code = program(&[
        move_b_abs_abs(0xa1_0001, 0xff_0000),
        // TH as output, high: C B R L D U
        move_b_imm_abs(0x40, 0xa1_0009),
        move_b_imm_abs(0x40, 0xa1_0003),
        move_b_abs_abs(0xa1_0003, 0xff_0001),
        // TH low: Start A 0 0 D U
        move_b_imm_abs(0x00, 0xa1_0003),
        move_b_abs_abs(0xa1_0003, 0xff_0002),
    ]);
    let mut console = console(&code, &[RTE]);
    console.set_buttons(
        0,
        Buttons {
            start: true,
            b: true,
            up: true,
            ..Buttons::default()
        },
    );
    for _ in 0..7 {
        console.step();
    }
    assert_eq!(console.ram()[0], 0xa0, "overseas, NTSC, no expansion");
    assert_eq!(
        console.ram()[1],
        0x40 | 0x20 | 0x08 | 0x04 | 0x02,
        "B and Up pressed"
    );
    assert_eq!(console.ram()[2], 0x10 | 0x02, "Start and Up pressed");
}

/// The 68000 loads a Z80 program, releases it, and reads back its result.
#[test]
fn z80_runs_once_released() {
    // LD A,$42 ; LD ($1000),A ; JR $
    let z80_program = [0x3e, 0x42, 0x32, 0x00, 0x10, 0x18, 0xfe];
    let mut parts = vec![move_w_imm_abs(0x0100, 0xa1_1100)]; // bus request
    for (i, byte) in z80_program.iter().enumerate() {
        parts.push(move_b_imm_abs(*byte, 0xa0_0000 + i as u32));
    }
    parts.push(move_w_imm_abs(0x0100, 0xa1_1200)); // reset released
    parts.push(move_w_imm_abs(0x0000, 0xa1_1100)); // bus released
    let code = program(&parts);
    let mut console = console(&code, &[RTE]);

    // Bus request granted, program copied, Z80 still held
    for _ in 0..1 + z80_program.len() {
        console.step();
    }
    assert_eq!(&console.z80_ram()[..7], &z80_program);
    assert_eq!(console.z80_ram()[0x1000], 0);

    console.run_frame();
    assert_eq!(console.z80_ram()[0x1000], 0x42);
    assert_eq!(console.z80.regs.pc, 5, "looping on JR $");
}

#[test]
fn z80_reads_the_cartridge_through_its_bank() {
    // Bank 0 (nine writes of bit 0 = 0), then LD A,($8100) ; LD ($1000),A ; JR $
    let mut z80_program = vec![0xaf]; // XOR A: A is 0xFF after reset
    for _ in 0..9 {
        z80_program.extend([0x32, 0x00, 0x60]); // LD ($6000),A with A = 0
    }
    z80_program.extend([0x3a, 0x00, 0x81, 0x32, 0x00, 0x10, 0x18, 0xfe]);
    let mut parts = vec![move_w_imm_abs(0x0100, 0xa1_1100)];
    for (i, byte) in z80_program.iter().enumerate() {
        parts.push(move_b_imm_abs(*byte, 0xa0_0000 + i as u32));
    }
    parts.push(move_w_imm_abs(0x0100, 0xa1_1200));
    parts.push(move_w_imm_abs(0x0000, 0xa1_1100));
    let mut console = console(&program(&parts), &[RTE]);
    console.run_frame();
    // 0x100: first byte of "SEGA MEGA DRIVE"
    assert_eq!(console.z80_ram()[0x1000], b'S');
}

#[test]
fn vertical_interrupt_once_per_frame() {
    let code = program(&[
        // Register 1: display on, VINT on, mode 5
        move_w_imm_abs(0x8164, 0xc0_0004),
        MOVE_TO_SR_2000.to_vec(),
    ]);
    let mut vint = addq_w_1_abs(0xff_0010);
    vint.push(RTE);
    let mut console = console(&code, &vint);
    for _ in 0..5 {
        console.run_frame();
    }
    let count = u16::from_be_bytes([console.ram()[0x10], console.ram()[0x11]]);
    assert_eq!(count, 5);
    assert_eq!(console.vdp().frame(), 5);
}

#[test]
fn vram_and_cram_through_the_data_port() {
    let code = program(&[
        move_w_imm_abs(0x8f02, 0xc0_0004), // auto-increment 2
        // VRAM write at 0x0020: 0x4020 0x0000
        move_w_imm_abs(0x4020, 0xc0_0004),
        move_w_imm_abs(0x0000, 0xc0_0004),
        move_w_imm_abs(0xabcd, 0xc0_0000),
        move_w_imm_abs(0x1234, 0xc0_0000),
        // CRAM write at 2: 0xC002 0x0000
        move_w_imm_abs(0xc002, 0xc0_0004),
        move_w_imm_abs(0x0000, 0xc0_0004),
        move_w_imm_abs(0x0eee, 0xc0_0000),
    ]);
    let mut console = console(&code, &[RTE]);
    for _ in 0..8 {
        console.step();
    }
    assert_eq!(&console.vdp().vram[0x20..0x24], &[0xab, 0xcd, 0x12, 0x34]);
    assert_eq!(console.vdp().cram[1], 0x0eee);
}

#[test]
fn frame_length_matches_the_master_clock() {
    let mut console = console(&[LOOP], &[RTE]);
    console.run_frame();
    let start = console.clock();
    console.run_frame();
    let frame = console.clock() - start;
    // 262 lines of 3420 clocks, give or take one 68000 instruction
    assert!(frame.abs_diff(262 * 3420) < 100, "{frame}");
}

#[test]
fn dma_from_the_cartridge_to_vram() {
    let code = program(&[
        move_w_imm_abs(0x8154, 0xc0_0004), // DMA enabled
        move_w_imm_abs(0x8f02, 0xc0_0004),
        // 16 words from 0x1400 (in words: 0x000A00)
        move_w_imm_abs(0x9310, 0xc0_0004),
        move_w_imm_abs(0x9400, 0xc0_0004),
        move_w_imm_abs(0x9500, 0xc0_0004),
        move_w_imm_abs(0x960a, 0xc0_0004),
        move_w_imm_abs(0x9700, 0xc0_0004),
        // VRAM write at 0x0020 with DMA (code bit 5)
        move_w_imm_abs(0x4020, 0xc0_0004),
        move_w_imm_abs(0x0080, 0xc0_0004),
    ]);
    let mut rom = cartridge(&code, &[RTE]);
    for (i, byte) in rom[0x1400..0x1420].iter_mut().enumerate() {
        *byte = 0x10 + i as u8;
    }
    let expected = rom[0x1400..0x1420].to_vec();
    let mut console = Megadrive::new(rom, Region::Usa).unwrap();
    for _ in 0..9 {
        console.step();
    }
    assert_eq!(&console.vdp().vram[0x20..0x40], &expected[..]);
    assert_eq!(console.vdp().regs[19], 0, "length counted down");
}
