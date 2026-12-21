//! GPS telemetry from a JPEG's EXIF block: `GPSLatitude` / `GPSLongitude`, `GPSAltitude`,
//! `GPSImgDirection` (the camera heading) and `GPSHPositioningError` (EXIF 2.31 horizontal
//! accuracy), so a gallery photo places a record like a live capture.
//!
//! Port of edge-mapper's `services/exif_gps_reader.dart`.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ExifGpsData {
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_meters: Option<f64>,
    pub heading_degrees: Option<f64>,
    pub accuracy_meters: Option<f64>,
}

/// The GPS telemetry of a JPEG, if it has a usable fix.
pub fn extract_from_jpeg(bytes: &[u8]) -> Option<ExifGpsData> {
    if bytes.len() < 16 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut offset = 2;
    while offset + 4 <= bytes.len() {
        if bytes[offset] != 0xFF {
            break;
        }
        while offset < bytes.len() && bytes[offset] == 0xFF {
            offset += 1;
        }
        if offset >= bytes.len() {
            break;
        }
        let marker = bytes[offset];
        offset += 1;
        // Start of scan or end of image: no more metadata.
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if offset + 2 > bytes.len() {
            break;
        }
        let segment_length = ((bytes[offset] as usize) << 8) | bytes[offset + 1] as usize;
        if segment_length < 2 || offset + segment_length > bytes.len() {
            break;
        }
        if marker == 0xE1 && segment_length >= 16 {
            let payload_start = offset + 2;
            if &bytes[payload_start..payload_start + 6] == b"Exif\0\0" {
                let tiff_start = payload_start + 6;
                let tiff_length = segment_length - 8;
                if tiff_length >= 8 && tiff_start + tiff_length <= bytes.len() {
                    return parse_tiff_gps(&bytes[tiff_start..tiff_start + tiff_length]);
                }
            }
        }
        offset += segment_length;
    }
    None
}

struct TiffReader<'a> {
    bytes: &'a [u8],
    little_endian: bool,
}

impl TiffReader<'_> {
    fn u16_at(&self, offset: usize) -> Option<u16> {
        let pair: [u8; 2] = self.bytes.get(offset..offset + 2)?.try_into().ok()?;
        Some(if self.little_endian { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) })
    }

    fn u32_at(&self, offset: usize) -> Option<u32> {
        let quad: [u8; 4] = self.bytes.get(offset..offset + 4)?.try_into().ok()?;
        Some(if self.little_endian { u32::from_le_bytes(quad) } else { u32::from_be_bytes(quad) })
    }

    fn rational_at(&self, offset: usize) -> Option<f64> {
        let numerator = self.u32_at(offset)?;
        let denominator = self.u32_at(offset + 4)?;
        (denominator != 0).then(|| numerator as f64 / denominator as f64)
    }

    /// Degrees from three rationals (degrees, minutes, seconds).
    fn degrees_minutes_seconds_at(&self, offset: usize) -> Option<f64> {
        Some(self.rational_at(offset)? + self.rational_at(offset + 8)? / 60.0 + self.rational_at(offset + 16)? / 3600.0)
    }

    fn ascii_first_character(&self, entry: usize, count: u32) -> Option<char> {
        if count == 0 {
            return None;
        }
        let character_offset = if count <= 4 { entry + 8 } else { self.u32_at(entry + 8)? as usize };
        let code = *self.bytes.get(character_offset)?;
        (code != 0).then_some(code as char)
    }
}

const RATIONAL: u16 = 5;

fn parse_tiff_gps(tiff: &[u8]) -> Option<ExifGpsData> {
    let little_endian = match tiff.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let reader = TiffReader { bytes: tiff, little_endian };
    if reader.u16_at(2)? != 0x002A {
        return None;
    }
    let first_directory = reader.u32_at(4)? as usize;
    let entry_count = reader.u16_at(first_directory)? as usize;
    let mut gps_directory = None;
    for index in 0..entry_count {
        let entry = first_directory + 2 + index * 12;
        if entry + 12 > tiff.len() {
            break;
        }
        if reader.u16_at(entry)? == 0x8825 {
            gps_directory = Some(reader.u32_at(entry + 8)? as usize);
            break;
        }
    }
    let gps_directory = gps_directory?;
    let gps_count = reader.u16_at(gps_directory)? as usize;
    let (mut latitude_reference, mut longitude_reference) = (None, None);
    let (mut latitude, mut longitude) = (None, None);
    let mut altitude_below_sea_level = false;
    let (mut altitude, mut heading, mut horizontal_error) = (None, None, None);
    for index in 0..gps_count {
        let entry = gps_directory + 2 + index * 12;
        if entry + 12 > tiff.len() {
            break;
        }
        let tag = reader.u16_at(entry)?;
        let value_type = reader.u16_at(entry + 2)?;
        let count = reader.u32_at(entry + 4)?;
        let value_offset = || reader.u32_at(entry + 8).map(|offset| offset as usize);
        match tag {
            0x0001 => latitude_reference = reader.ascii_first_character(entry, count),
            0x0002 if value_type == RATIONAL && count >= 3 => latitude = value_offset().and_then(|offset| reader.degrees_minutes_seconds_at(offset)),
            0x0003 => longitude_reference = reader.ascii_first_character(entry, count),
            0x0004 if value_type == RATIONAL && count >= 3 => longitude = value_offset().and_then(|offset| reader.degrees_minutes_seconds_at(offset)),
            0x0005 => altitude_below_sea_level = tiff.get(entry + 8) == Some(&1),
            0x0006 if value_type == RATIONAL && count >= 1 => altitude = value_offset().and_then(|offset| reader.rational_at(offset)),
            0x0011 if value_type == RATIONAL && count >= 1 => {
                heading = value_offset()
                    .and_then(|offset| reader.rational_at(offset))
                    .filter(|direction| (0.0..=360.0).contains(direction))
                    .map(|direction| direction % 360.0);
            }
            0x001F if value_type == RATIONAL && count >= 1 => {
                horizontal_error = value_offset()
                    .and_then(|offset| reader.rational_at(offset))
                    .filter(|error| *error > 0.0 && *error < 5000.0);
            }
            _ => {}
        }
    }
    let (mut latitude, mut longitude) = (latitude?, longitude?);
    if latitude.is_nan() || longitude.is_nan() {
        return None;
    }
    if latitude_reference.map(|reference| reference.to_ascii_uppercase()) == Some('S') {
        latitude = -latitude.abs();
    }
    if longitude_reference.map(|reference| reference.to_ascii_uppercase()) == Some('W') {
        longitude = -longitude.abs();
    }
    if latitude.abs() > 90.0 || longitude.abs() > 180.0 || (latitude.abs() < 0.0001 && longitude.abs() < 0.0001) {
        return None;
    }
    Some(ExifGpsData {
        latitude,
        longitude,
        altitude_meters: altitude.map(|altitude| if altitude_below_sea_level { -altitude } else { altitude }),
        heading_degrees: heading,
        accuracy_meters: horizontal_error,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A minimal big-endian JPEG whose EXIF GPS block says 35°39'0" S, 139°45'0" E, 42 m,
    /// heading 271.5°, ±7 m.
    pub(crate) fn sample_jpeg_with_gps() -> Vec<u8> {
        let mut tiff: Vec<u8> = Vec::new();
        tiff.extend_from_slice(b"MM\x00\x2A\x00\x00\x00\x08");
        // IFD0: one entry, the GPS IFD pointer at offset 26.
        tiff.extend_from_slice(&1u16.to_be_bytes());
        tiff.extend_from_slice(&0x8825u16.to_be_bytes());
        tiff.extend_from_slice(&4u16.to_be_bytes());
        tiff.extend_from_slice(&1u32.to_be_bytes());
        tiff.extend_from_slice(&26u32.to_be_bytes());
        tiff.extend_from_slice(&0u32.to_be_bytes());
        assert_eq!(tiff.len(), 26);
        let entry_count = 7u16;
        let values_start = 26 + 2 + entry_count as usize * 12 + 4;
        let mut values: Vec<u8> = Vec::new();
        let mut entries: Vec<u8> = Vec::new();
        let mut entry = |tag: u16, value_type: u16, count: u32, inline_or_offset: [u8; 4]| {
            entries.extend_from_slice(&tag.to_be_bytes());
            entries.extend_from_slice(&value_type.to_be_bytes());
            entries.extend_from_slice(&count.to_be_bytes());
            entries.extend_from_slice(&inline_or_offset);
        };
        let mut rationals = |pairs: &[(u32, u32)]| -> [u8; 4] {
            let offset = (values_start + values.len()) as u32;
            for (numerator, denominator) in pairs {
                values.extend_from_slice(&numerator.to_be_bytes());
                values.extend_from_slice(&denominator.to_be_bytes());
            }
            offset.to_be_bytes()
        };
        let latitude = rationals(&[(35, 1), (39, 1), (0, 1)]);
        let longitude = rationals(&[(139, 1), (45, 1), (0, 1)]);
        let altitude = rationals(&[(42, 1)]);
        let heading = rationals(&[(2715, 10)]);
        let error = rationals(&[(7, 1)]);
        entry(0x0001, 2, 2, *b"S\0\0\0");
        entry(0x0002, 5, 3, latitude);
        entry(0x0003, 2, 2, *b"E\0\0\0");
        entry(0x0004, 5, 3, longitude);
        entry(0x0006, 5, 1, altitude);
        entry(0x0011, 5, 1, heading);
        entry(0x001F, 5, 1, error);
        tiff.extend_from_slice(&entry_count.to_be_bytes());
        tiff.extend_from_slice(&entries);
        tiff.extend_from_slice(&0u32.to_be_bytes());
        tiff.extend_from_slice(&values);

        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let segment_length = (2 + 6 + tiff.len()) as u16;
        jpeg.extend_from_slice(&segment_length.to_be_bytes());
        jpeg.extend_from_slice(b"Exif\0\0");
        jpeg.extend_from_slice(&tiff);
        jpeg.extend_from_slice(&[0xFF, 0xD9]);
        jpeg
    }

    #[test]
    fn reads_gps_from_exif() {
        let gps = extract_from_jpeg(&sample_jpeg_with_gps()).unwrap();
        assert!((gps.latitude + 35.65).abs() < 1e-9);
        assert!((gps.longitude - 139.75).abs() < 1e-9);
        assert_eq!(gps.altitude_meters, Some(42.0));
        assert_eq!(gps.heading_degrees, Some(271.5));
        assert_eq!(gps.accuracy_meters, Some(7.0));
    }

    #[test]
    fn ignores_non_jpeg_and_jpeg_without_gps() {
        assert!(extract_from_jpeg(b"not a jpeg at all, sorry").is_none());
        assert!(extract_from_jpeg(&[0xFF, 0xD8, 0xFF, 0xD9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).is_none());
    }
}
