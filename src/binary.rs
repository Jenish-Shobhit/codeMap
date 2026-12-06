use crate::util;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binary {
    pub kind: &'static str,
    pub pixels: Option<Pixels>,
}

pub const UNKNOWN_KIND: &str = "binary file";

pub fn describe(name: &str, bytes: &[u8]) -> Binary {
    Binary {
        kind: kind_of(name, bytes),
        pixels: pixels(bytes),
    }
}

pub fn kind_of(name: &str, bytes: &[u8]) -> &'static str {
    sniffed_exactly(bytes)
        .or_else(|| by_extension(name))
        .or_else(|| sniffed_loosely(bytes))
        .unwrap_or(UNKNOWN_KIND)
}

pub fn pixels(bytes: &[u8]) -> Option<Pixels> {
    png(bytes)
        .or_else(|| gif(bytes))
        .or_else(|| webp(bytes))
        .or_else(|| bmp(bytes))
        .or_else(|| jpeg(bytes))
        .filter(|p| p.width > 0 && p.height > 0)
}

fn bytes_at<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    bytes_at::<2>(b, at).map(|x| u32::from(u16::from_be_bytes(x)))
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    bytes_at::<2>(b, at).map(|x| u32::from(u16::from_le_bytes(x)))
}

fn le24(b: &[u8], at: usize) -> Option<u32> {
    bytes_at::<3>(b, at).map(|[x, y, z]| u32::from_le_bytes([x, y, z, 0]))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    bytes_at::<4>(b, at).map(u32::from_be_bytes)
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    bytes_at::<4>(b, at).map(u32::from_le_bytes)
}

fn holds(b: &[u8], at: usize, magic: &[u8]) -> bool {
    at.checked_add(magic.len())
        .and_then(|end| b.get(at..end))
        .is_some_and(|found| found == magic)
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

fn png(b: &[u8]) -> Option<Pixels> {
    if !holds(b, 0, PNG_SIGNATURE) || !holds(b, 12, b"IHDR") {
        return None;
    }
    Some(Pixels {
        width: be32(b, 16)?,
        height: be32(b, 20)?,
    })
}

fn gif(b: &[u8]) -> Option<Pixels> {
    if !holds(b, 0, b"GIF87a") && !holds(b, 0, b"GIF89a") {
        return None;
    }
    Some(Pixels {
        width: le16(b, 6)?,
        height: le16(b, 8)?,
    })
}

fn webp(b: &[u8]) -> Option<Pixels> {
    if !holds(b, 0, b"RIFF") || !holds(b, 8, b"WEBP") {
        return None;
    }
    if holds(b, 12, b"VP8 ") && holds(b, 23, &[0x9d, 0x01, 0x2a]) {
        return Some(Pixels {
            width: le16(b, 26)? & 0x3fff,
            height: le16(b, 28)? & 0x3fff,
        });
    }
    if holds(b, 12, b"VP8L") && holds(b, 20, &[0x2f]) {
        let bits = le32(b, 21)?;
        return Some(Pixels {
            width: (bits & 0x3fff) + 1,
            height: ((bits >> 14) & 0x3fff) + 1,
        });
    }
    if holds(b, 12, b"VP8X") {
        return Some(Pixels {
            width: le24(b, 24)? + 1,
            height: le24(b, 27)? + 1,
        });
    }
    None
}

const BMP_HEADER_SIZES: [u32; 6] = [40, 52, 56, 64, 108, 124];

fn bmp(b: &[u8]) -> Option<Pixels> {
    if !holds(b, 0, b"BM") {
        return None;
    }
    let header = le32(b, 14)?;
    if header == 12 {
        return Some(Pixels {
            width: le16(b, 18)?,
            height: le16(b, 20)?,
        });
    }
    if !BMP_HEADER_SIZES.contains(&header) {
        return None;
    }
    let signed = |at| le32(b, at).map(|v| (v as i32).unsigned_abs());
    Some(Pixels {
        width: signed(18)?,
        height: signed(22)?,
    })
}

fn is_jpeg_frame_header(marker: u8) -> bool {
    matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc)
}

fn jpeg(b: &[u8]) -> Option<Pixels> {
    if !holds(b, 0, &[0xff, 0xd8]) {
        return None;
    }
    let mut at = 2usize;
    loop {
        if *b.get(at)? != 0xff {
            return None;
        }
        let mut marker_at = at + 1;
        while *b.get(marker_at)? == 0xff {
            marker_at += 1;
        }
        let marker = *b.get(marker_at)?;
        at = marker_at + 1;
        match marker {
            0x01 | 0xd0..=0xd8 => continue,
            0xd9 | 0xda => return None,
            _ => {}
        }
        let length = usize::try_from(be16(b, at)?).ok()?;
        if length < 2 {
            return None;
        }
        if is_jpeg_frame_header(marker) {
            if length < 7 {
                return None;
            }
            return Some(Pixels {
                height: be16(b, at + 3)?,
                width: be16(b, at + 5)?,
            });
        }
        at = at.checked_add(length)?;
    }
}

fn sniffed_exactly(b: &[u8]) -> Option<&'static str> {
    if holds(b, 0, PNG_SIGNATURE) {
        return Some("PNG image");
    }
    if holds(b, 0, &[0xff, 0xd8, 0xff]) {
        return Some("JPEG image");
    }
    if holds(b, 0, b"GIF87a") || holds(b, 0, b"GIF89a") {
        return Some("GIF image");
    }
    if holds(b, 0, b"RIFF") && holds(b, 8, b"WEBP") {
        return Some("WebP image");
    }
    if bmp(b).is_some() {
        return Some("BMP image");
    }
    if holds(b, 0, b"%PDF-") {
        return Some("PDF document");
    }
    if holds(b, 4, b"ftyp") {
        return Some(iso_media(b));
    }
    None
}

fn iso_media(b: &[u8]) -> &'static str {
    let brand = b.get(8..12).unwrap_or_default();
    match brand {
        b"qt  " => "QuickTime video",
        b"M4A " | b"M4B " => "M4A audio",
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"mif1" | b"msf1" => "HEIC image",
        b"avif" | b"avis" => "AVIF image",
        _ => "MP4 video",
    }
}

const MACH_O: [[u8; 4]; 4] = [
    [0xfe, 0xed, 0xfa, 0xce],
    [0xfe, 0xed, 0xfa, 0xcf],
    [0xce, 0xfa, 0xed, 0xfe],
    [0xcf, 0xfa, 0xed, 0xfe],
];

const BY_MAGIC: &[(usize, &[u8], &str)] = &[
    (0, b"PK\x03\x04", "ZIP archive"),
    (0, b"\x1f\x8b", "gzip archive"),
    (0, b"BZh", "bzip2 archive"),
    (0, b"\xfd7zXZ\x00", "xz archive"),
    (0, b"\x28\xb5\x2f\xfd", "Zstandard archive"),
    (0, b"7z\xbc\xaf\x27\x1c", "7-Zip archive"),
    (0, b"Rar!\x1a\x07", "RAR archive"),
    (257, b"ustar", "tar archive"),
    (0, b"\x7fELF", "ELF program"),
    (0, b"\x00asm", "WebAssembly module"),
    (0, b"SQLite format 3\x00", "SQLite database"),
    (0, b"OggS", "Ogg audio"),
    (0, b"fLaC", "FLAC audio"),
    (0, b"ID3", "MP3 audio"),
    (0, b"\x1a\x45\xdf\xa3", "Matroska video"),
    (0, b"wOFF", "web font"),
    (0, b"wOF2", "web font"),
    (0, b"II*\x00", "TIFF image"),
    (0, b"MM\x00*", "TIFF image"),
];

fn sniffed_loosely(b: &[u8]) -> Option<&'static str> {
    if holds(b, 0, b"RIFF") && holds(b, 8, b"WAVE") {
        return Some("WAV audio");
    }
    if holds(b, 0, b"RIFF") && holds(b, 8, b"AVI ") {
        return Some("AVI video");
    }
    if MACH_O.iter().any(|magic| holds(b, 0, magic)) {
        return Some("Mach-O program");
    }
    BY_MAGIC
        .iter()
        .find(|(at, magic, _)| holds(b, *at, magic))
        .map(|(_, _, kind)| *kind)
}

const BY_EXTENSION: &[(&str, &str)] = &[
    ("PNG image", "png"),
    ("JPEG image", "jpg jpeg"),
    ("GIF image", "gif"),
    ("WebP image", "webp"),
    ("BMP image", "bmp"),
    ("TIFF image", "tif tiff"),
    ("HEIC image", "heic heif"),
    ("AVIF image", "avif"),
    ("icon", "ico icns"),
    ("Photoshop image", "psd"),
    ("PDF document", "pdf"),
    ("MP3 audio", "mp3"),
    ("WAV audio", "wav"),
    ("FLAC audio", "flac"),
    ("Ogg audio", "ogg oga opus"),
    ("M4A audio", "m4a"),
    ("AAC audio", "aac"),
    ("AIFF audio", "aif aiff"),
    ("MP4 video", "mp4 m4v"),
    ("QuickTime video", "mov"),
    ("WebM video", "webm"),
    ("Matroska video", "mkv"),
    ("AVI video", "avi"),
    ("ZIP archive", "zip"),
    ("tar archive", "tar"),
    ("gzip archive", "gz tgz"),
    ("bzip2 archive", "bz2"),
    ("xz archive", "xz"),
    ("Zstandard archive", "zst"),
    ("7-Zip archive", "7z"),
    ("RAR archive", "rar"),
    ("Java archive", "jar"),
    ("disk image", "dmg iso"),
    ("installer package", "pkg deb rpm msi"),
    ("font", "ttf otf"),
    ("web font", "woff woff2 eot"),
    ("WebAssembly module", "wasm"),
    ("Windows program", "exe"),
    ("Windows library", "dll"),
    ("shared library", "so dylib"),
    ("static library", "a lib"),
    ("object file", "o obj"),
    ("Java class", "class"),
    ("Python bytecode", "pyc"),
    ("SQLite database", "db sqlite sqlite3"),
    ("Word document", "doc docx"),
    ("Excel workbook", "xls xlsx"),
    ("PowerPoint presentation", "ppt pptx"),
    ("OpenDocument file", "odt ods odp"),
    ("EPUB book", "epub"),
];

fn by_extension(name: &str) -> Option<&'static str> {
    let extension = util::extension_of(name)?;
    BY_EXTENSION
        .iter()
        .find(|(_, listed)| listed.split_whitespace().any(|e| e == extension))
        .map(|(kind, _)| *kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32) -> Vec<u8> {
        let mut b = PNG_SIGNATURE.to_vec();
        b.extend([0, 0, 0, 13]);
        b.extend(b"IHDR");
        b.extend(width.to_be_bytes());
        b.extend(height.to_be_bytes());
        b.extend([8, 6, 0, 0, 0]);
        b
    }

    fn jpeg_of(width: u16, height: u16) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
        b.extend(b"JFIF\x00\x01\x01\x00\x00\x01\x00\x01\x00\x00");
        b.extend([0xff, 0xff, 0xc2, 0x00, 0x11, 0x08]);
        b.extend(height.to_be_bytes());
        b.extend(width.to_be_bytes());
        b.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        b
    }

    fn size(width: u32, height: u32) -> Option<Pixels> {
        Some(Pixels { width, height })
    }

    #[test]
    fn a_png_says_its_size_in_its_header() {
        assert_eq!(pixels(&png_of(2232, 1496)), size(2232, 1496));
        assert_eq!(pixels(&png_of(0, 10)), None);
        let short = png_of(2232, 1496);
        for end in 0..24 {
            assert_eq!(pixels(&short[..end]), None, "{end}");
        }
    }

    #[test]
    fn a_jpeg_is_walked_segment_by_segment_to_its_frame() {
        assert_eq!(pixels(&jpeg_of(640, 480)), size(640, 480));
        let full = jpeg_of(640, 480);
        for end in 0..30 {
            assert_eq!(pixels(&full[..end]), None, "{end}");
        }
        let mut scan_first = vec![0xff, 0xd8, 0xff, 0xda, 0x00, 0x08];
        scan_first.extend(jpeg_of(1, 1));
        assert_eq!(pixels(&scan_first), None);
        assert_eq!(pixels(&[0xff, 0xd8, 0xff, 0xe1, 0x00, 0x01]), None);
        assert_eq!(pixels(&[0xff, 0xd8, 0xff, 0xe1, 0xff, 0xff]), None);
    }

    #[test]
    fn gif_bmp_and_every_webp_header_give_their_size() {
        let mut gif = b"GIF89a".to_vec();
        gif.extend([0x40, 0x01, 0xf0, 0x00]);
        assert_eq!(pixels(&gif), size(320, 240));

        let mut bmp = b"BM".to_vec();
        bmp.extend([0; 12]);
        bmp.extend(40u32.to_le_bytes());
        bmp.extend(800i32.to_le_bytes());
        bmp.extend((-600i32).to_le_bytes());
        assert_eq!(pixels(&bmp), size(800, 600));
        let mut core = b"BM".to_vec();
        core.extend([0; 12]);
        core.extend(12u32.to_le_bytes());
        core.extend([16, 0, 9, 0]);
        assert_eq!(pixels(&core), size(16, 9));

        let riff = |chunk: &[u8], data: &[u8]| {
            let mut b = b"RIFF\x00\x00\x00\x00WEBP".to_vec();
            b.extend(chunk);
            b.extend([0, 0, 0, 0]);
            b.extend(data);
            b
        };
        let lossy = riff(
            b"VP8 ",
            &[0, 0, 0, 0x9d, 0x01, 0x2a, 0x90, 0x01, 0x2c, 0x01],
        );
        assert_eq!(pixels(&lossy), size(400, 300));
        let bits: u32 = (400 - 1) | ((300 - 1) << 14);
        let mut lossless_data = vec![0x2f];
        lossless_data.extend(bits.to_le_bytes());
        assert_eq!(pixels(&riff(b"VP8L", &lossless_data)), size(400, 300));
        let extended = riff(b"VP8X", &[0, 0, 0, 0, 0x8f, 0x01, 0x00, 0x2b, 0x01, 0x00]);
        assert_eq!(pixels(&extended), size(400, 300));
    }

    #[test]
    fn the_kind_comes_from_the_bytes_first_then_the_name() {
        assert_eq!(kind_of("popup.png", &png_of(1, 1)), "PNG image");
        assert_eq!(kind_of("misnamed.png", &jpeg_of(1, 1)), "JPEG image");
        assert_eq!(kind_of("report.PDF", b"%PDF-1.7\n\x00"), "PDF document");
        assert_eq!(kind_of("notes.docx", b"PK\x03\x04\x00"), "Word document");
        assert_eq!(kind_of("data.bin", b"PK\x03\x04\x00"), "ZIP archive");
        assert_eq!(
            kind_of("clip.mp4", b"\x00\x00\x00\x18ftypisom"),
            "MP4 video"
        );
        assert_eq!(
            kind_of("clip", b"\x00\x00\x00\x18ftypqt  "),
            "QuickTime video"
        );
        assert_eq!(kind_of("a.out", b"\x7fELF\x02"), "ELF program");
        assert_eq!(
            kind_of("tool", &[0xcf, 0xfa, 0xed, 0xfe, 7]),
            "Mach-O program"
        );
        assert_eq!(kind_of("song.mp3", b"\x00\x01"), "MP3 audio");
        assert_eq!(kind_of("blob", b"\x00\x01\x02"), UNKNOWN_KIND);
        assert_eq!(kind_of(".hidden", b"\x00"), UNKNOWN_KIND);
    }

    #[test]
    fn no_input_makes_the_reader_look_past_its_end() {
        let mut seeds: Vec<Vec<u8>> = vec![png_of(3, 4), jpeg_of(5, 6), b"GIF87a".to_vec()];
        seeds.push(b"RIFF\x00\x00\x00\x00WEBPVP8X".to_vec());
        seeds.push(b"BM\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x7c\x00\x00\x00".to_vec());
        seeds.push(vec![0xff, 0xd8, 0xff, 0xff, 0xff]);
        for seed in seeds {
            for end in 0..=seed.len() {
                let _ = describe("x", &seed[..end]);
            }
        }
    }
}
