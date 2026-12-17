//! Output: the GIF file, and optionally one PNG file for each frame.

use crate::{HEIGHT, WIDTH};
use color_quant::NeuQuant;
use gif::{Encoder, Frame, Repeat};
use std::collections::HashMap;
use std::fs::File;

/// The index of the transparent colour: the palette has 255 colours and
/// this entry, which no pixel of a first frame uses.
const TRANSPARENT: u8 = 255;

/// Converts display pixels (B, G, R, X) to RGBA.
fn to_rgba(pixels: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(pixels.len());
    for px in pixels.chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    rgba
}

pub fn write_png_frames(directory: &str, frames: &[Vec<u8>]) {
    std::fs::create_dir_all(directory).expect("create the frame directory");
    for (index, pixels) in frames.iter().enumerate() {
        let file =
            File::create(format!("{directory}/frame-{index:03}.png")).expect("create a frame file");
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .expect("write the PNG header")
            .write_image_data(&to_rgba(pixels))
            .expect("write the PNG data");
    }
}

/// Writes a looping GIF. All frames share one palette. A frame after the
/// first stores only the rectangle that changed, and marks the pixels of
/// that rectangle that did not change as transparent: this keeps the file
/// small. `delays` are in milliseconds, one for each frame.
pub fn write_gif(path: &str, frames: &[Vec<u8>], delays: &[u32]) {
    // The palette comes from every eighth frame, which covers each state of
    // the interface.
    let mut training = Vec::new();
    for pixels in frames.iter().step_by(8) {
        training.extend_from_slice(&to_rgba(pixels));
    }
    let quantizer = NeuQuant::new(10, 255, &training);
    let mut palette = quantizer.color_map_rgb();
    palette.extend_from_slice(&[0, 0, 0]);

    let mut cache: HashMap<u32, u8> = HashMap::new();
    let mut index_frame = |pixels: &[u8]| -> Vec<u8> {
        pixels
            .chunks_exact(4)
            .map(|px| {
                let key = u32::from_le_bytes([px[0], px[1], px[2], 0]);
                *cache
                    .entry(key)
                    .or_insert_with(|| quantizer.index_of(&[px[2], px[1], px[0], 255]) as u8)
            })
            .collect()
    };

    let file = File::create(path).expect("create the GIF file");
    let mut encoder =
        Encoder::new(file, WIDTH as u16, HEIGHT as u16, &palette).expect("write the GIF header");
    encoder
        .set_repeat(Repeat::Infinite)
        .expect("write the GIF loop count");

    let mut previous: Option<Vec<u8>> = None;
    // The frame being built, whose delay can still grow.
    let mut pending: Option<(Frame<'static>, u32)> = None;
    let flush = |encoder: &mut Encoder<File>, pending: Option<(Frame<'static>, u32)>| {
        if let Some((mut frame, delay)) = pending {
            // GIF delays count hundredths of a second.
            frame.delay = (delay / 10) as u16;
            encoder.write_frame(&frame).expect("write a GIF frame");
        }
    };

    for (pixels, &delay) in frames.iter().zip(delays) {
        let indexes = index_frame(pixels);
        let Some(before) = previous.as_ref() else {
            let frame =
                Frame::from_indexed_pixels(WIDTH as u16, HEIGHT as u16, indexes.clone(), None);
            pending = Some((frame, delay));
            previous = Some(indexes);
            continue;
        };

        // The rectangle of the pixels that changed.
        let (mut x1, mut y1, mut x2, mut y2) = (WIDTH, HEIGHT, 0, 0);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                if indexes[y * WIDTH + x] != before[y * WIDTH + x] {
                    x1 = x1.min(x);
                    x2 = x2.max(x);
                    y1 = y1.min(y);
                    y2 = y2.max(y);
                }
            }
        }
        if x1 > x2 {
            // Equal after quantization: the previous frame lasts longer.
            if let Some((_, total)) = pending.as_mut() {
                *total += delay;
            }
            continue;
        }

        let (width, height) = (x2 - x1 + 1, y2 - y1 + 1);
        let mut patch = Vec::with_capacity(width * height);
        for y in y1..=y2 {
            for x in x1..=x2 {
                let index = y * WIDTH + x;
                patch.push(if indexes[index] == before[index] {
                    TRANSPARENT
                } else {
                    indexes[index]
                });
            }
        }
        let mut frame =
            Frame::from_indexed_pixels(width as u16, height as u16, patch, Some(TRANSPARENT));
        frame.left = x1 as u16;
        frame.top = y1 as u16;

        flush(&mut encoder, pending.take());
        pending = Some((frame, delay));
        previous = Some(indexes);
    }
    flush(&mut encoder, pending.take());
}
