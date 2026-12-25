# megadrive

Sega Mega Drive / Genesis emulator in Rust, built on two bus-agnostic CPU
crates:

- [cpu-m68k](https://github.com/leirn/cpu-m68k): the 68000 that runs the
  game, cycle-exact on all of SingleStepTests
- [cpu-z80](https://github.com/leirn/cpu-z80): the Z80, usually in charge of
  sound, passes zexdoc and zexall

This crate is the machine: memory maps, VDP, controller ports, and the
scheduling of both processors on the master clock (53.69 MHz in NTSC; 68000
at /7, Z80 at /15).

```rust,no_run
use megadrive::{Megadrive, Region};

let rom = std::fs::read("game.bin").unwrap();
let mut console = Megadrive::new(rom, Region::Usa).unwrap();
console.run_frame();
```

## Playing

```sh
cargo run --release -- game.bin            # --region eu or jp for the others
```

The window needs SDL2 (`libsdl2-dev` on Debian/Ubuntu) and a GPU, through
[retro-render](https://crates.io/crates/retro-render). No sound yet.

Game controllers work through SDL: a PS4 pad, or any other SDL knows (PS5,
Xbox, Switch Pro...), hot-plugging included. The first pad is player 1, the
second player 2; the keyboard drives player 1.

| Mega Drive | Keyboard | PS4 controller      |
|------------|----------|---------------------|
| D-pad      | Arrows   | D-pad or left stick |
| A          | A        | Square              |
| B          | S        | Cross               |
| C          | D        | Circle              |
| Start      | Return   | Options             |

Other keys: P pause, R reset, Escape or Q quit.

`cargo build --no-default-features` builds the library alone, without SDL2.

## Tools

To look at what a ROM does, or save a frame:

```sh
cargo run --release --example trace -- game.bin 200
cargo run --release --example screenshot -- game.bin 120 shot.ppm
```

`tools/demo_rom.py demo.bin` builds a small demo cartridge (DMA of tiles,
palettes, maps and sprites, a scrolling plane, a vertical interrupt
handler) to try both.

## Status

| Step | Status |
|---|---|
| 1. CPU crates on crates.io | ready, `cpu-m68k` and `cpu-z80` 0.1.0 (git until published) |
| 2. Machine skeleton: memory maps, Z80 handover, I/O, scheduling | done |
| 3. VDP: DMA, planes, window, sprites, line rendering | done; shadow/highlight, 240-line mode, DMA timing to do |
| 4. Controllers | 3-button pad, keyboard and game controllers (PS4...) in the window; 6-button to do |
| 5. Sound: SN76489 PSG, then YM2612 | to do |

### In place

- **68000 map**: cartridge (up to 4 MB, raw `.bin`/`.md`), 64 KB work RAM
  mirrored over E00000-FFFFFF, Z80 space at A00000, I/O at A10000, Z80
  bus request (A11100) and reset (A11200), VDP ports at C00000
- **Z80 map**: 8 KB sound RAM, bank register at 6000 and 32 KB window on
  the 68000 space at 8000; the Z80 starts held in reset, as on the console
- **Scheduling**: the Z80 and the VDP catch up after each 68000
  instruction, on a common master clock
- **VDP**: 24 registers, VRAM/CRAM/VSRAM through the data port, status, HV
  counter, 262 or 313 lines of 3420 clocks, vertical (level 6) and horizontal
  (level 4) interrupts, Z80 interrupt at vertical blanking
- **DMA**: from the 68000 bus (cartridge, RAM) to VRAM, CRAM and VSRAM,
  VRAM fill and VRAM copy; transfers are instant for now
- **Rendering**, line by line into a 320x224 RGB frame buffer: H40/H32,
  planes A and B (32/64/128 cells, full/cell/line horizontal scroll,
  full/2-cell vertical scroll), window, sprites (link list, 20 or 16 per
  line, flips, sizes up to 4x4), priorities, backdrop
- **I/O**: version register by region, 3-button pads with the TH select line
- **Cartridge header**: system, titles, serial, regions, checksum

Not yet: shadow/highlight, interlace and 240-line modes, sprite masking and
overflow flags, DMA timing, sound (the YM2612 reads as never busy), SRAM,
6-button pads, TMSS, SMD-interleaved images.

## Tests

`cargo test` runs small hand-assembled cartridges (`tests/boot.rs`): work RAM
mirror, version register and pad, a Z80 program loaded and released by the
68000, the Z80 reading the cartridge through its bank, one vertical interrupt
per frame, VRAM and CRAM writes, DMA from the cartridge, the length of a
frame. `tests/video.rs` drives the VDP through its ports and checks the
pixels: backdrop, tile and scrolling, flips and palettes, priorities,
sprites, window, VRAM fill and copy.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
