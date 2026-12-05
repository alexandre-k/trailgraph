//! Image preprocessing helpers for map photos.
//!
//! The phone screenshot is captured with the paper map rotated 90 degrees
//! counter-clockwise. These helpers rotate it clockwise and crop the map board
//! so the VLM and the satellite overlay only see the printed map.

use image::GenericImageView;
use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ImageDimensions {
    pub width: u32,
    pub height: u32,
}

impl ImageDimensions {
    pub fn as_tuple(self) -> (f64, f64) {
        (self.width as f64, self.height as f64)
    }
}

pub fn read_image_dimensions(image_path: &str) -> Result<ImageDimensions, String> {
    let image = image::open(image_path).map_err(|error| format!("open {image_path}: {error}"))?;
    let (width, height) = image.dimensions();
    Ok(ImageDimensions { width, height })
}

pub fn rotate_image_clockwise(
    input_path: &str,
    output_path: &str,
    clockwise_degrees: u32,
) -> Result<ImageDimensions, String> {
    let image = image::open(input_path).map_err(|error| format!("open {input_path}: {error}"))?;
    let rotated = match clockwise_degrees % 360 {
        0 => image,
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        other => {
            return Err(format!(
                "rotation must be a multiple of 90 degrees, got {other}"
            ));
        }
    };
    rotated
        .save(output_path)
        .map_err(|error| format!("save {output_path}: {error}"))?;
    let (width, height) = rotated.dimensions();
    Ok(ImageDimensions { width, height })
}

pub fn crop_image(
    input_path: &str,
    output_path: &str,
    left: u32,
    top: u32,
    width: u32,
    height: u32,
) -> Result<ImageDimensions, String> {
    let image = image::open(input_path).map_err(|error| format!("open {input_path}: {error}"))?;
    let (image_width, image_height) = image.dimensions();
    let right = left
        .checked_add(width)
        .ok_or_else(|| "crop width overflow".to_string())?;
    let bottom = top
        .checked_add(height)
        .ok_or_else(|| "crop height overflow".to_string())?;
    if right > image_width || bottom > image_height {
        return Err(format!(
            "crop ({left},{top},{width},{height}) exceeds image {image_width}x{image_height}"
        ));
    }
    let cropped = image.crop_imm(left, top, width, height);
    cropped
        .save(output_path)
        .map_err(|error| format!("save {output_path}: {error}"))?;
    Ok(ImageDimensions { width, height })
}
