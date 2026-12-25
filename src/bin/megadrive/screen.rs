//! The window, drawn with retro-render.
//!
//! retro-render takes palette-indexed pictures (256 colours at most). A Mega
//! Drive frame shows 64 colours at a time, more when a game rewrites its
//! palette during the frame, so each frame gets the palette of the colours
//! it actually uses.

use megadrive::vdp::{SCREEN_HEIGHT, SCREEN_WIDTH};
use retro_render::{Frame, Palette, Renderer};
use sdl2::video::Window;
use std::collections::HashMap;

/// Initial window size, as a multiple of the 320x224 picture.
const SCALE: u32 = 3;

pub struct Screen {
    // Field order matters: the renderer must be dropped before its window
    renderer: Renderer<'static>,
    window: Window,
    indices: Vec<u8>,
}

impl Screen {
    pub fn new(sdl: &sdl2::Sdl, title: &str) -> Result<Screen, String> {
        let window = sdl
            .video()?
            .window(
                title,
                SCALE * SCREEN_WIDTH as u32,
                SCALE * SCREEN_HEIGHT as u32,
            )
            .position_centered()
            .resizable()
            .build()
            .map_err(|err| err.to_string())?;
        let (width, height) = window.drawable_size();
        // SAFETY: the window lives in the same struct and is dropped after
        // the renderer
        let mut renderer = unsafe { Renderer::new_unchecked(&window, width, height) }
            .map_err(|err| err.to_string())?;
        // Frames are paced by the main loop
        renderer.set_vsync(false);
        Ok(Screen {
            renderer,
            window,
            indices: Vec::new(),
        })
    }

    /// To call when the window changes size.
    pub fn resize(&mut self) {
        let (width, height) = self.window.drawable_size();
        self.renderer.resize(width, height);
    }

    /// Shows the first `width` pixels of each row of the frame buffer.
    pub fn present(&mut self, frame_buffer: &[u32], width: usize) {
        let colours = index_colours(frame_buffer, width, &mut self.indices);
        let palette = Palette::new(&colours).expect("between 1 and 256 colours");
        let frame = Frame::new(width as u32, SCREEN_HEIGHT as u32, &self.indices, &palette)
            .expect("indices match the picture size");
        if let Err(err) = self.renderer.render(&frame) {
            eprintln!("Cannot display the frame: {err}");
        }
    }
}

/// Fills `indices` with one palette index per pixel and returns the
/// palette. Past 256 colours (not seen on the console without raster
/// tricks), the extra ones fall back to the nearest colour already listed.
pub fn index_colours(frame_buffer: &[u32], width: usize, indices: &mut Vec<u8>) -> Vec<[u8; 3]> {
    let rgb = |pixel: u32| [(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8];
    let mut palette: Vec<[u8; 3]> = Vec::with_capacity(64);
    let mut lookup: HashMap<u32, u8> = HashMap::with_capacity(64);
    indices.clear();
    for row in frame_buffer.chunks(SCREEN_WIDTH) {
        for &pixel in &row[..width] {
            let index = *lookup.entry(pixel).or_insert_with(|| {
                if palette.len() < 256 {
                    palette.push(rgb(pixel));
                    (palette.len() - 1) as u8
                } else {
                    nearest(&palette, rgb(pixel))
                }
            });
            indices.push(index);
        }
    }
    if palette.is_empty() {
        palette.push([0, 0, 0]);
    }
    palette
}

fn nearest(palette: &[[u8; 3]], colour: [u8; 3]) -> u8 {
    let distance = |c: &[u8; 3]| -> u32 {
        (0..3)
            .map(|i| (i32::from(c[i]) - i32::from(colour[i])).pow(2) as u32)
            .sum()
    };
    (0..palette.len())
        .min_by_key(|&i| distance(&palette[i]))
        .unwrap_or(0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_entry_per_colour() {
        let mut buffer = vec![0x000000; SCREEN_WIDTH * SCREEN_HEIGHT];
        buffer[1] = 0xff0000;
        buffer[2] = 0x00ff00;
        buffer[3] = 0xff0000;
        let mut indices = Vec::new();
        let palette = index_colours(&buffer, 256, &mut indices);
        assert_eq!(palette, vec![[0, 0, 0], [255, 0, 0], [0, 255, 0]]);
        assert_eq!(indices.len(), 256 * SCREEN_HEIGHT);
        assert_eq!(&indices[..5], &[0, 1, 2, 1, 0]);
    }

    #[test]
    fn colours_past_256_use_the_nearest() {
        let mut buffer: Vec<u32> = (0..SCREEN_WIDTH * SCREEN_HEIGHT)
            .map(|i| (i as u32) << 8)
            .collect();
        buffer[300] = 0x000101; // close to 0x000100, entry 1
        let mut indices = Vec::new();
        let palette = index_colours(&buffer, 320, &mut indices);
        assert_eq!(palette.len(), 256);
        assert_eq!(indices[300], 1);
    }
}
