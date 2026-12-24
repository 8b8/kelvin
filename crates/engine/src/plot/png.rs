// Port of wxImage's PNG handler (libpng 1.6) for plotted bitmaps: reading.

use super::plotter::{BitmapType, ImageResolution, PlotImage};
use crate::claimed;

pub const DEFLATE_RATIO: usize = 1032;
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PngError {
    NotPng,
    Truncated,
    Unsupported(&'static str),
    Inflate,
}

struct Header {
    width: usize,
    height: usize,
    bit_depth: u8,
    color_type: u8,
    interlace: u8,
}

fn unfiltered_rows(idat: &[u8], stride: usize, bpp: usize, height: usize) -> Result<Vec<u8>, PngError> {
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(idat).map_err(|_| PngError::Inflate)?;
    if (stride + 1).checked_mul(height).is_none_or(|size| raw.len() < size) {
        return Err(PngError::Truncated);
    }
    let mut rows = Vec::with_capacity(stride * height);
    let mut previous = vec![0u8; bpp + stride];
    let mut current = previous.clone();
    for line in raw.chunks_exact(stride + 1).take(height) {
        let (filter, line) = (line[0], &line[1..]);
        for (x, &byte) in line.iter().enumerate() {
            let [a, b, c] = [current[x], previous[x + bpp], previous[x]].map(i32::from);
            let predictor = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                _ => return Err(PngError::Unsupported("filter")),
            };
            current[x + bpp] = byte.wrapping_add(predictor as u8);
        }
        rows.extend_from_slice(&current[bpp..]);
        std::mem::swap(&mut previous, &mut current);
    }
    Ok(rows)
}

fn deinterlaced_rows(data: &[u8], size: usize) -> Result<Vec<u8>, PngError> {
    let mut decoder = ::png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(::png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|_| PngError::Inflate)?;
    let claimed = reader.output_buffer_size().ok_or(PngError::Truncated)?;
    let mut rows = vec![0; claimed::check("The image size", claimed as u64, 1, data.len().saturating_mul(DEFLATE_RATIO)).map_err(|_| PngError::Truncated)?];
    reader.next_frame(&mut rows).map_err(|_| PngError::Inflate)?;
    if rows.len() == size { Ok(rows) } else { Err(PngError::Truncated) }
}

pub fn samples(row: &[u8], bit_depth: u8) -> Vec<u16> {
    match bit_depth {
        16 => row.as_chunks().0.iter().map(|&pair| u16::from_be_bytes(pair)).collect(),
        8 => row.iter().map(|&byte| u16::from(byte)).collect(),
        depth => {
            let mask = (1 << depth) - 1;
            row.iter().flat_map(|&byte| (0..8 / depth).rev().map(move |slot| u16::from(byte >> (slot * depth)) & mask)).collect()
        }
    }
}

pub fn decode(data: &[u8]) -> Result<PlotImage, PngError> {
    let mut rest = data.strip_prefix(&SIGNATURE).ok_or(PngError::NotPng)?;
    let mut header = None;
    let mut palette: &[[u8; 3]] = &[];
    let mut transparency: &[u8] = &[];
    let mut idat = Vec::new();
    let mut resolution = None;
    while let Some((&[l0, l1, l2, l3, ref kind @ ..], body)) = rest.split_first_chunk::<8>() {
        let length = u32::from_be_bytes([l0, l1, l2, l3]) as usize;
        let Some((chunk, after)) = body.split_at_checked(length) else { return Err(PngError::Truncated) };
        match (kind, chunk) {
            (b"IHDR", &[w0, w1, w2, w3, h0, h1, h2, h3, bit_depth, color_type, _, _, interlace, ..]) => {
                header = Some(Header {
                    width: u32::from_be_bytes([w0, w1, w2, w3]) as usize,
                    height: u32::from_be_bytes([h0, h1, h2, h3]) as usize,
                    bit_depth,
                    color_type,
                    interlace,
                });
            }
            (b"PLTE", _) => palette = chunk.as_chunks().0,
            (b"tRNS", _) => transparency = chunk,
            (b"pHYs", &[x0, x1, x2, x3, y0, y1, y2, y3, unit, ..]) => {
                let (x, y) = (u32::from_be_bytes([x0, x1, x2, x3]), u32::from_be_bytes([y0, y1, y2, y3]));
                resolution = Some(if unit == 1 { ImageResolution { x: x / 100, y: y / 100, per_cm: true } } else { ImageResolution { x, y, per_cm: false } });
            }
            (b"IDAT", _) => idat.extend_from_slice(chunk),
            (b"IEND", _) => break,
            _ => {}
        }
        rest = after.get(4..).unwrap_or_default();
    }
    let Header { width, height, bit_depth, color_type, interlace } = header.ok_or(PngError::Truncated)?;
    let channels = match color_type {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(PngError::Unsupported("colour type")),
    };
    let bits_per_pixel = channels * usize::from(bit_depth);
    let stride = (width * bits_per_pixel).div_ceil(8);
    let bpp = bits_per_pixel.div_ceil(8);
    let rows = if interlace == 0 { unfiltered_rows(&idat, stride, bpp, height)? } else { deinterlaced_rows(data, stride * height)? };
    if !matches!(bit_depth, 1 | 2 | 4 | 8 | 16) {
        return Err(PngError::Unsupported("bit depth"));
    }
    let to8 = |value: u16| -> u8 {
        match bit_depth {
            16 => (value >> 8) as u8,
            8 => value as u8,
            depth => (value * 255 / ((1 << depth) - 1)) as u8,
        }
    };
    let (keys, _) = transparency.as_chunks();
    let keys = || keys.iter().map(|&pair| u16::from_be_bytes(pair));
    let is_key = |pixel: &[u16]| keys().len() >= pixel.len() && keys().zip(pixel).all(|(key, &value)| key == value);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in rows.chunks_exact(stride.max(1)) {
        for pixel in samples(row, bit_depth).chunks_exact(channels).take(width) {
            rgba.extend(match *pixel {
                [index] if color_type == 3 => {
                    let index = usize::from(index);
                    let [r, g, b] = palette.get(index).copied().unwrap_or_default();
                    [r, g, b, transparency.get(index).copied().unwrap_or(255)]
                }
                [grey] => {
                    let g = to8(grey);
                    [g, g, g, if is_key(pixel) { 0 } else { 255 }]
                }
                [grey, alpha] => {
                    let g = to8(grey);
                    [g, g, g, to8(alpha)]
                }
                [r, g, b] => [to8(r), to8(g), to8(b), if is_key(pixel) { 0 } else { 255 }],
                [r, g, b, a] => [r, g, b, a].map(to8),
                _ => unreachable!("a pixel has one to four channels"),
            });
        }
    }
    let has_alpha = rgba.as_chunks().0.iter().any(|&[_, _, _, alpha]| alpha != 0xFF);
    Ok(PlotImage { kind: BitmapType::Png, width: width as i32, height: height as i32, rgba, has_alpha, mask: None, palette: color_type == 3, resolution })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ADAM7: [(usize, usize, usize, usize); 7] = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &byte in bytes {
            crc ^= byte as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
            }
        }
        !crc
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    fn picture(width: usize, height: usize, bit_depth: u8, color_type: u8, interlace: u8) -> Vec<u8> {
        let channels = [1, 0, 3, 1, 2, 0, 4][color_type as usize];
        let passes: &[(usize, usize, usize, usize)] = if interlace == 0 { &[(0, 0, 1, 1)] } else { &ADAM7 };
        let mut raw = Vec::new();
        for &(x0, y0, dx, dy) in passes {
            if x0 >= width {
                continue;
            }
            for y in (y0..height).step_by(dy) {
                raw.push(0);
                let (mut byte, mut used) = (0u32, 0u32);
                for x in (x0..width).step_by(dx) {
                    for channel in 0..channels {
                        let value = (x * 7 + y * 13 + channel * 5) as u32 % (1u32 << bit_depth.min(8));
                        if bit_depth == 16 {
                            raw.extend_from_slice(&[value as u8, (value * 3) as u8]);
                            continue;
                        }
                        byte = (byte << bit_depth) | value;
                        used += u32::from(bit_depth);
                        if used == 8 {
                            raw.push(byte as u8);
                            (byte, used) = (0, 0);
                        }
                    }
                }
                if used > 0 {
                    raw.push((byte << (8 - used)) as u8);
                }
            }
        }
        let mut out = SIGNATURE.to_vec();
        let mut ihdr = [(width as u32).to_be_bytes(), (height as u32).to_be_bytes()].concat();
        ihdr.extend_from_slice(&[bit_depth, color_type, 0, 0, interlace]);
        chunk(&mut out, b"IHDR", &ihdr);
        if color_type == 3 {
            chunk(&mut out, b"PLTE", &[10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]);
            chunk(&mut out, b"tRNS", &[255, 128]);
        }
        chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn an_interlaced_picture_decodes_to_the_pixels_of_the_same_picture_without_interlacing() {
        for (bit_depth, color_type) in [(8, 6), (2, 3), (1, 0), (4, 0), (16, 2), (8, 4)] {
            for (width, height) in [(9, 11), (1, 1), (3, 17)] {
                let plain = decode(&picture(width, height, bit_depth, color_type, 0)).unwrap();
                assert_eq!(decode(&picture(width, height, bit_depth, color_type, 1)), Ok(plain), "{width}x{height} depth {bit_depth} type {color_type}");
            }
        }
    }
}
