// Port of wxImage's PNG handler (libpng 1.6) for plotted bitmaps: reading.

use super::plotter::{BitmapType, ImageResolution, PlotImage};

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
    if raw.len() < (stride + 1) * height {
        return Err(PngError::Truncated);
    }
    let mut rows = vec![0u8; stride * height];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (done, rest) = rows.split_at_mut(y * stride);
        let previous = if y > 0 { &done[(y - 1) * stride..] } else { &[][..] };
        let current = &mut rest[..stride];
        for x in 0..stride {
            let a = if x >= bpp { i32::from(current[x - bpp]) } else { 0 };
            let b = if y > 0 { i32::from(previous[x]) } else { 0 };
            let c = if x >= bpp && y > 0 { i32::from(previous[x - bpp]) } else { 0 };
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
            current[x] = (i32::from(line[x]) + predictor) as u8;
        }
    }
    Ok(rows)
}

fn deinterlaced_rows(data: &[u8], size: usize) -> Result<Vec<u8>, PngError> {
    let mut decoder = ::png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(::png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().map_err(|_| PngError::Inflate)?;
    let mut rows = vec![0; reader.output_buffer_size().ok_or(PngError::Truncated)?];
    reader.next_frame(&mut rows).map_err(|_| PngError::Inflate)?;
    if rows.len() == size { Ok(rows) } else { Err(PngError::Truncated) }
}

pub fn decode(data: &[u8]) -> Result<PlotImage, PngError> {
    if !data.starts_with(&SIGNATURE) {
        return Err(PngError::NotPng);
    }
    let mut at = SIGNATURE.len();
    let mut header = None;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut transparency: Vec<u8> = Vec::new();
    let mut idat = Vec::new();
    let mut resolution = None;
    while at + 8 <= data.len() {
        let length = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) as usize;
        let kind = &data[at + 4..at + 8];
        let body = at + 8;
        let Some(chunk) = data.get(body..body + length) else { return Err(PngError::Truncated) };
        match kind {
            b"IHDR" if length >= 13 => {
                header = Some(Header {
                    width: u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]) as usize,
                    height: u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]) as usize,
                    bit_depth: chunk[8],
                    color_type: chunk[9],
                    interlace: chunk[12],
                });
            }
            b"PLTE" => palette = chunk.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
            b"tRNS" => transparency = chunk.to_vec(),
            b"pHYs" if length >= 9 => {
                let x = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
                let y = u32::from_be_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
                resolution = Some(if chunk[8] == 1 { ImageResolution { x: x / 100, y: y / 100, per_cm: true } } else { ImageResolution { x, y, per_cm: false } });
            }
            b"IDAT" => idat.extend_from_slice(chunk),
            b"IEND" => break,
            _ => {}
        }
        at = body + length + 4;
    }
    let header = header.ok_or(PngError::Truncated)?;
    let channels = match header.color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return Err(PngError::Unsupported("colour type")),
    };
    let bits_per_pixel = channels * header.bit_depth as usize;
    let stride = (header.width * bits_per_pixel).div_ceil(8);
    let bpp = bits_per_pixel.div_ceil(8).max(1);
    let rows = if header.interlace == 0 { unfiltered_rows(&idat, stride, bpp, header.height)? } else { deinterlaced_rows(data, stride * header.height)? };
    let sample = |row: &[u8], index: usize| -> u16 {
        match header.bit_depth {
            16 => u16::from_be_bytes([row[index * 2], row[index * 2 + 1]]),
            8 => u16::from(row[index]),
            depth => {
                let depth = depth as usize;
                let bit = index * depth;
                u16::from((row[bit / 8] >> (8 - depth - bit % 8)) & ((1 << depth) - 1) as u8)
            }
        }
    };
    let to8 = |value: u16| -> u8 {
        match header.bit_depth {
            16 => (value >> 8) as u8,
            8 => value as u8,
            depth => (u32::from(value) * 255 / ((1u32 << depth) - 1)) as u8,
        }
    };
    let mut rgba = Vec::with_capacity(header.width * header.height * 4);
    for y in 0..header.height {
        let row = &rows[y * stride..(y + 1) * stride];
        for x in 0..header.width {
            let pixel = match header.color_type {
                0 => {
                    let v = sample(row, x);
                    let alpha = if transparency.len() >= 2 && u16::from_be_bytes([transparency[0], transparency[1]]) == v { 0 } else { 255 };
                    let g = to8(v);
                    [g, g, g, alpha]
                }
                2 => {
                    let (r, g, b) = (sample(row, x * 3), sample(row, x * 3 + 1), sample(row, x * 3 + 2));
                    let key = (transparency.len() >= 6).then(|| {
                        (
                            u16::from_be_bytes([transparency[0], transparency[1]]),
                            u16::from_be_bytes([transparency[2], transparency[3]]),
                            u16::from_be_bytes([transparency[4], transparency[5]]),
                        )
                    });
                    let alpha = if key == Some((r, g, b)) { 0 } else { 255 };
                    [to8(r), to8(g), to8(b), alpha]
                }
                3 => {
                    let index = sample(row, x) as usize;
                    let colour = palette.get(index).copied().unwrap_or([0, 0, 0]);
                    [colour[0], colour[1], colour[2], transparency.get(index).copied().unwrap_or(255)]
                }
                4 => {
                    let g = to8(sample(row, x * 2));
                    [g, g, g, to8(sample(row, x * 2 + 1))]
                }
                _ => [to8(sample(row, x * 4)), to8(sample(row, x * 4 + 1)), to8(sample(row, x * 4 + 2)), to8(sample(row, x * 4 + 3))],
            };
            rgba.extend_from_slice(&pixel);
        }
    }
    let has_alpha = rgba.chunks_exact(4).any(|pixel| pixel[3] != 0xFF);
    Ok(PlotImage { kind: BitmapType::Png, width: header.width as i32, height: header.height as i32, rgba, has_alpha, mask: None, palette: header.color_type == 3, resolution })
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
