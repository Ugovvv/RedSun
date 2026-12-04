//! Minimal deterministic PNG encoder.
//!
//! Output uses uncompressed (stored) deflate blocks, so the bytes depend only on
//! the pixels. Files are larger than a compressing encoder would write; the
//! trade-off is reproducible output and no dependency.

use crate::RenderError;
use crate::framebuffer::Framebuffer;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const MAX_STORED_BLOCK: usize = 65_535;

/// Encodes an image as an 8-bit RGBA PNG.
///
/// # Errors
///
/// Returns [`RenderError::ImageTooLarge`] if a chunk would exceed the PNG limit.
pub fn encode(image: &Framebuffer) -> Result<Vec<u8>, RenderError> {
    let width = image.width() as usize;
    let mut raw = Vec::with_capacity(image.pixels().len() + image.height() as usize);
    for row in image.pixels().chunks_exact(width * 4) {
        raw.push(0); // filter type: none
        raw.extend_from_slice(row);
    }

    let mut zlib = vec![0x78, 0x01];
    let mut blocks = raw.chunks(MAX_STORED_BLOCK).peekable();
    while let Some(block) = blocks.next() {
        zlib.push(u8::from(blocks.peek().is_none()));
        let length = u16::try_from(block.len()).map_err(|_| RenderError::ImageTooLarge)?;
        zlib.extend_from_slice(&length.to_le_bytes());
        zlib.extend_from_slice(&(!length).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&image.width().to_be_bytes());
    header.extend_from_slice(&image.height().to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit, RGBA, deflate, no filter, no interlace

    let mut output = SIGNATURE.to_vec();
    write_chunk(&mut output, *b"IHDR", &header)?;
    write_chunk(&mut output, *b"IDAT", &zlib)?;
    write_chunk(&mut output, *b"IEND", &[])?;
    Ok(output)
}

fn write_chunk(output: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) -> Result<(), RenderError> {
    let length = u32::try_from(data.len()).map_err(|_| RenderError::ImageTooLarge)?;
    output.extend_from_slice(&length.to_be_bytes());
    let start = output.len();
    output.extend_from_slice(&kind);
    output.extend_from_slice(data);
    let checksum = crc32(&output[start..]);
    output.extend_from_slice(&checksum.to_be_bytes());
    Ok(())
}

const fn crc_table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut index = 0;
    while index < 256 {
        #[allow(clippy::cast_possible_truncation)]
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

static CRC_TABLE: [u32; 256] = crc_table();

fn crc32(bytes: &[u8]) -> u32 {
    let mut value = 0xFFFF_FFFF_u32;
    for byte in bytes {
        value = CRC_TABLE[usize::from(value.to_le_bytes()[0] ^ byte)] ^ (value >> 8);
    }
    !value
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for byte in bytes {
        a = (a + u32::from(*byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::framebuffer::Rgba;

    #[test]
    fn checksums_match_published_test_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn output_has_the_expected_structure() {
        let mut image = Framebuffer::new(3, 2).unwrap();
        image.clear(Rgba::opaque(1, 2, 3));
        let png = encode(&image).unwrap();
        assert_eq!(&png[..8], &SIGNATURE);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[16..20], &3_u32.to_be_bytes());
        assert_eq!(&png[20..24], &2_u32.to_be_bytes());
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
        assert_eq!(png, encode(&image).unwrap());
    }

    #[test]
    fn large_images_use_several_stored_blocks() {
        let image = Framebuffer::new(200, 200).unwrap();
        let png = encode(&image).unwrap();
        // 200 * (1 + 800) bytes of scanlines need two stored blocks.
        assert!(png.len() > 160_000);
    }
}
