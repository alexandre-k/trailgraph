//! `map_labels.rs` — find the printed place labels inside a map and have the VLM read them.
//!
//! Small local VLMs (Gemma 3 12B) read Japanese map labels well when they see them large,
//! but they cannot localize them: asked for `[x, y]` over a whole signboard they return
//! coarse, often grid-shaped guesses tens to hundreds of pixels away from the label, and
//! they invent labels they cannot read. So positions come from the image and only the
//! reading comes from the VLM:
//!
//! 1. **Label boxes.** Inside the map's label area (`map_region`), label ink is dark and
//!    near-neutral relative to its surroundings. Glyph-sized ink components are grouped
//!    into words by a dilation of ~one glyph gap; each word's glyph bounding box is a
//!    candidate label. Sizes scale with the image (reference: 1024 px longer side).
//! 2. **Strips.** Candidates are cropped with context, enlarged, and stacked into strips
//!    of [`ROWS_PER_STRIP`] numbered rows (896 px wide, one VLM image tile). One row per
//!    crop keeps the model's answers aligned with the rows; a free-form contact sheet
//!    did not (Gemma renumbered and skipped cells).
//! 3. **Reading.** Each strip is one VLM request returning `{"rows": [{"row", "text",
//!    "name_en", "category"}]}`; rows without legible text come back empty and are dropped.
//!    Every POI is placed at the centre of its label box.

use crate::classical::{box_blur, srgb_to_lab};
use crate::map_region::connected_components;
use crate::plan::{parse_json_payload, post_vlm_chat, PlanOptions, VlmPoi};
use base64::Engine;
use image::{imageops::FilterType, Rgb, RgbImage};
use serde_json::Value as JsonValue;

/// Rows (label crops) per strip image.
pub const ROWS_PER_STRIP: usize = 6;
/// Strip image width (one Gemma 3 vision tile).
pub const STRIP_WIDTH: u32 = 896;
/// Height of one strip row.
pub const STRIP_ROW_HEIGHT: u32 = 100;
/// Strips go to the VLM as JPEG at this quality, a fraction of a PNG's size; at 90 the enlarged
/// label text keeps sharp edges.
pub const STRIP_JPEG_QUALITY: u8 = 90;
const ROW_NUMBER_WIDTH: u32 = 100;
const ROW_NUMBER_SCALE: u32 = 6;

/// POI categories a label reading may carry; anything else becomes `landmark`.
const POI_CATEGORIES: [&str; 11] = [
    "park", "mall", "store", "station", "hospital", "school", "shrine", "bath", "bus_stop", "landmark", "pin",
];

#[derive(Clone, Debug)]
pub struct LabelParams {
    /// Longer image side the pixel sizes below are given for.
    pub reference_side: f32,
    /// Background-lightness window radius (px at the reference side).
    pub background_radius: f32,
    /// Label ink is at least this much darker (L*) than its surroundings.
    pub ink_lightness_drop: f32,
    /// Label ink is at most this chromatic (Lab chroma).
    pub max_ink_chroma: f32,
    /// Glyph component size limits (px at the reference side).
    pub min_glyph_height: f32,
    pub max_glyph_height: f32,
    pub max_glyph_width: f32,
    pub min_glyph_pixels: f32,
    /// Horizontal glyph gap bridged when grouping glyphs into words (px at the reference side).
    pub word_gap: f32,
    /// Word box limits (px at the reference side).
    pub min_word_height: f32,
    pub max_word_height: f32,
    pub min_word_width: f32,
    pub max_word_width: f32,
    pub min_word_glyph_pixels: f32,
    /// A word holds at least this many glyph components (a lone blob is a map symbol or shape).
    pub min_word_glyphs: usize,
    /// At most this many labels are read (largest first).
    pub max_labels: usize,
}

impl Default for LabelParams {
    fn default() -> Self {
        Self {
            reference_side: 1024.0,
            background_radius: 15.0,
            ink_lightness_drop: 14.0,
            max_ink_chroma: 12.0,
            min_glyph_height: 3.0,
            max_glyph_height: 28.0,
            max_glyph_width: 40.0,
            min_glyph_pixels: 4.0,
            word_gap: 4.0,
            min_word_height: 3.0,
            max_word_height: 45.0,
            min_word_width: 4.0,
            max_word_width: 220.0,
            min_word_glyph_pixels: 15.0,
            min_word_glyphs: 2,
            max_labels: 40,
        }
    }
}

/// A candidate label: the bounding box of one word's glyphs, in image pixels
/// (`x_max`/`y_max` exclusive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LabelBox {
    pub x_min: u32,
    pub y_min: u32,
    pub x_max: u32,
    pub y_max: u32,
    pub glyph_pixels: usize,
}

impl LabelBox {
    /// Expected number of characters: CJK glyphs are about square, so the long side over
    /// the short side (vertical labels read top to bottom).
    pub fn estimated_characters(&self) -> f32 {
        let width = (self.x_max - self.x_min).max(1) as f32;
        let height = (self.y_max - self.y_min).max(1) as f32;
        (width.max(height) / width.min(height)).max(1.0)
    }

    /// Box centre in `[0, 1]` UV space of an image `width × height`.
    pub fn center_uv(&self, width: u32, height: u32) -> [f64; 2] {
        [
            (self.x_min + self.x_max) as f64 * 0.5 / width.max(1) as f64,
            (self.y_min + self.y_max) as f64 * 0.5 / height.max(1) as f64,
        ]
    }
}

/// Detect candidate label boxes in `image`; `label_area` (same size, row-major) limits
/// the search to the map.
pub fn detect_label_boxes(image: &RgbImage, label_area: &[bool], params: &LabelParams) -> Vec<LabelBox> {
    let (width, height) = (image.width() as usize, image.height() as usize);
    let pixel_count = width * height;
    if pixel_count == 0 || label_area.len() != pixel_count {
        return Vec::new();
    }
    let scale = width.max(height) as f32 / params.reference_side;
    let lab: Vec<[f32; 3]> = image
        .as_raw()
        .chunks_exact(3)
        .map(|pixel| srgb_to_lab(pixel[0], pixel[1], pixel[2]))
        .collect();
    let mut background_lightness: Vec<f32> = lab.iter().map(|color| color[0]).collect();
    box_blur(&mut background_lightness, width, height, (params.background_radius * scale).round().max(2.0) as usize);
    let ink: Vec<bool> = (0..pixel_count)
        .map(|index| {
            let [lightness, green_red, blue_yellow] = lab[index];
            label_area[index]
                && lightness < background_lightness[index] - params.ink_lightness_drop
                && green_red.hypot(blue_yellow) < params.max_ink_chroma
        })
        .collect();

    let mut glyphs = vec![false; pixel_count];
    let mut glyph_labels = vec![u32::MAX; pixel_count];
    for (component_number, component) in connected_components(&ink, width, height).into_iter().enumerate() {
        let bounds = component_bounds(&component, width);
        let (glyph_width, glyph_height) = ((bounds[2] - bounds[0]) as f32, (bounds[3] - bounds[1]) as f32);
        let is_glyph = glyph_height >= params.min_glyph_height * scale
            && glyph_height <= params.max_glyph_height * scale
            && glyph_width <= params.max_glyph_width * scale
            && glyph_width.max(glyph_height) >= 3.0 * scale
            && component.len() as f32 >= params.min_glyph_pixels * scale * scale;
        if is_glyph {
            for index in component {
                glyphs[index] = true;
                glyph_labels[index] = component_number as u32;
            }
        }
    }

    let horizontal_reach = (params.word_gap * scale).round().max(1.0) as usize;
    let vertical_reach = scale.round().max(1.0) as usize;
    let words = dilate_rectangle(&glyphs, width, height, horizontal_reach, vertical_reach);
    let mut boxes = Vec::new();
    for component in connected_components(&words, width, height) {
        let glyph_pixels: Vec<usize> = component.into_iter().filter(|&index| glyphs[index]).collect();
        if glyph_pixels.is_empty() {
            continue;
        }
        let mut glyph_ids: Vec<u32> = glyph_pixels.iter().map(|&index| glyph_labels[index]).collect();
        glyph_ids.sort_unstable();
        glyph_ids.dedup();
        if glyph_ids.len() < params.min_word_glyphs {
            continue;
        }
        let bounds = component_bounds(&glyph_pixels, width);
        let (word_width, word_height) = ((bounds[2] - bounds[0]) as f32, (bounds[3] - bounds[1]) as f32);
        let is_word = word_height >= params.min_word_height * scale
            && word_height <= params.max_word_height * scale
            && word_width >= params.min_word_width * scale
            && word_width <= params.max_word_width * scale
            && glyph_pixels.len() as f32 >= params.min_word_glyph_pixels * scale * scale;
        if is_word {
            boxes.push(LabelBox {
                x_min: bounds[0] as u32,
                y_min: bounds[1] as u32,
                x_max: bounds[2] as u32,
                y_max: bounds[3] as u32,
                glyph_pixels: glyph_pixels.len(),
            });
        }
    }
    boxes.sort_by(|left, right| right.glyph_pixels.cmp(&left.glyph_pixels));
    boxes.truncate(params.max_labels);
    boxes.sort_by_key(|label| (label.y_min, label.x_min));
    boxes
}

/// `[x_min, y_min, x_max, y_max]` (max exclusive) of pixel indices.
fn component_bounds(pixels: &[usize], width: usize) -> [usize; 4] {
    let mut bounds = [usize::MAX, usize::MAX, 0, 0];
    for &index in pixels {
        let (x, y) = (index % width, index / width);
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x + 1);
        bounds[3] = bounds[3].max(y + 1);
    }
    bounds
}

/// Dilation by a `(2 * horizontal + 1) × (2 * vertical + 1)` rectangle (separable).
fn dilate_rectangle(mask: &[bool], width: usize, height: usize, horizontal: usize, vertical: usize) -> Vec<bool> {
    let mut row_pass = vec![false; mask.len()];
    for y in 0..height {
        let mut last_set: Option<usize> = None;
        for x in 0..width {
            if mask[y * width + x] {
                last_set = Some(x);
            }
            if last_set.is_some_and(|set_x| x - set_x <= horizontal) {
                row_pass[y * width + x] = true;
            }
        }
        let mut next_set: Option<usize> = None;
        for x in (0..width).rev() {
            if mask[y * width + x] {
                next_set = Some(x);
            }
            if next_set.is_some_and(|set_x| set_x - x <= horizontal) {
                row_pass[y * width + x] = true;
            }
        }
    }
    let mut result = vec![false; mask.len()];
    for x in 0..width {
        for y in 0..height {
            if !row_pass[y * width + x] {
                continue;
            }
            for target_y in y.saturating_sub(vertical)..(y + vertical + 1).min(height) {
                result[target_y * width + x] = true;
            }
        }
    }
    result
}

/// One strip image and, per row, the index of its label box.
pub struct LabelStrip {
    pub image: RgbImage,
    pub box_indices: Vec<usize>,
}

/// Crop each label with context, enlarge it, and stack the crops into numbered strips.
pub fn build_label_strips(image: &RgbImage, boxes: &[LabelBox]) -> Vec<LabelStrip> {
    let (image_width, image_height) = (image.width(), image.height());
    let scale = image_width.max(image_height) as f32 / 1024.0;
    let mut strips = Vec::new();
    for (strip_number, chunk) in boxes.chunks(ROWS_PER_STRIP).enumerate() {
        let row_count = chunk.len() as u32;
        let mut strip = RgbImage::from_pixel(STRIP_WIDTH, STRIP_ROW_HEIGHT * row_count, Rgb([255, 255, 255]));
        let mut box_indices = Vec::with_capacity(chunk.len());
        for (row, label) in chunk.iter().enumerate() {
            box_indices.push(strip_number * ROWS_PER_STRIP + row);
            let row_top = row as u32 * STRIP_ROW_HEIGHT;
            for x in 0..STRIP_WIDTH {
                for thickness in 0..2 {
                    if row_top + thickness < strip.height() {
                        strip.put_pixel(x, row_top + thickness, Rgb([0, 0, 0]));
                    }
                }
            }
            draw_number(&mut strip, row as u32 + 1, 10, row_top + 29);

            let label_height = (label.y_max - label.y_min) as f32;
            let pad_x = (label_height * 0.8 + 4.0 * scale) as u32;
            let pad_y = (label_height * 0.3 + 4.0 * scale) as u32;
            let crop_x = label.x_min.saturating_sub(pad_x);
            let crop_y = label.y_min.saturating_sub(pad_y);
            let crop_width = (label.x_max + pad_x).min(image_width) - crop_x;
            let crop_height = (label.y_max + pad_y).min(image_height) - crop_y;
            if crop_width == 0 || crop_height == 0 {
                continue;
            }
            let crop = image::imageops::crop_imm(image, crop_x, crop_y, crop_width, crop_height).to_image();
            let available_width = (STRIP_WIDTH - ROW_NUMBER_WIDTH - 4) as f32;
            let available_height = (STRIP_ROW_HEIGHT - 8) as f32;
            let enlargement = (available_height / crop_height as f32).min(available_width / crop_width as f32);
            let target_width = ((crop_width as f32 * enlargement) as u32).max(1);
            let target_height = ((crop_height as f32 * enlargement) as u32).max(1);
            let enlarged = image::imageops::resize(&crop, target_width, target_height, FilterType::CatmullRom);
            image::imageops::overlay(&mut strip, &enlarged, ROW_NUMBER_WIDTH as i64, (row_top + 4) as i64);
        }
        strips.push(LabelStrip { image: strip, box_indices });
    }
    strips
}

/// 5×7 bitmap digits, one byte per row (low 5 bits, MSB = left column).
const DIGIT_GLYPHS: [[u8; 7]; 10] = [
    [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
];

fn draw_number(image: &mut RgbImage, number: u32, left: u32, top: u32) {
    let digits: Vec<usize> = number.to_string().bytes().map(|digit| (digit - b'0') as usize).collect();
    for (position, digit) in digits.iter().enumerate() {
        let digit_left = left + position as u32 * 6 * ROW_NUMBER_SCALE;
        for (glyph_row, bits) in DIGIT_GLYPHS[*digit].iter().enumerate() {
            for glyph_column in 0..5u32 {
                if bits & (0x10 >> glyph_column) == 0 {
                    continue;
                }
                for offset_y in 0..ROW_NUMBER_SCALE {
                    for offset_x in 0..ROW_NUMBER_SCALE {
                        let x = digit_left + glyph_column * ROW_NUMBER_SCALE + offset_x;
                        let y = top + glyph_row as u32 * ROW_NUMBER_SCALE + offset_y;
                        if x < image.width() && y < image.height() {
                            image.put_pixel(x, y, Rgb([220, 0, 0]));
                        }
                    }
                }
            }
        }
    }
}

/// Prompt for one strip of `row_count` numbered label crops. Asking for a short description
/// of every row before its text keeps the model from skipping rows without text (which
/// shifts every following answer by one row); the example uses placeholders because Gemma
/// copies concrete example entries into the matching rows.
pub fn build_label_strip_prompt(row_count: usize) -> String {
    format!(
        r#"This image has {row_count} numbered rows separated by black lines. Each row shows one small area cut out of a map, enlarged; the large red number at the left is the row number.

Go through the rows one by one, from row 1 to row {row_count}. For each row, first describe in a few words what that row shows (for example "green shapes, no text", "circle with small text", "large dark text"), then read the place label printed in that row (Japanese or English) exactly as written; vertical text reads top to bottom (東 / 入 / 口 is 東入口). Use "" when the row shows no legible text. Never guess, and never move text from one row to another.

Return ONLY a single valid JSON object with exactly {row_count} entries in row order:
{{"rows": [{{"row": <row number>, "seen": "<what this row shows>", "text": "<the label, or \"\">", "name_en": "<English name, or \"\">", "category": "<category, or \"\">"}}, ...]}}

"category" is one of: "park" (plazas, lawns, gardens: 広場, 庭園, 公園), "mall", "store", "station", "hospital", "school", "shrine", "bath", "bus_stop", "landmark" (parking 駐車場, toilets WC 便所, shelters 四阿, offices 管理事務所, observation decks 展望台, entrances 入口, bridges 歩道橋, storage 置場), "pin" (you-are-here 現在位置, numbered pins)."#
    )
}

/// Prompt for one strip of `row_count` ski map badges (course number circles and lift
/// letter boxes); same reply format as `build_label_strip_prompt`.
pub fn build_ski_badge_prompt(row_count: usize) -> String {
    format!(
        r#"This image has {row_count} numbered rows separated by black lines. Each row shows one badge cut out of a ski resort map, enlarged: a filled circle with a course number in it, or a filled square with a lift letter in it. The large red number at the left is the row number, not part of the badge.

Go through the rows one by one, from row 1 to row {row_count}. For each row, first describe in a few words what that row shows (for example "green circle with white number", "orange square with white letter"), then read the number or letters inside the badge exactly as written. Use "" when the badge is not legible. Never guess, and never move text from one row to another.

Return ONLY a single valid JSON object with exactly {row_count} entries in row order:
{{"rows": [{{"row": <row number>, "seen": "<what this row shows>", "text": "<the number or letters, or \"\">", "name_en": "", "category": ""}}, ...]}}"#
    )
}

/// Prompt for strips of map pictograms: each row is named with one word of a fixed list.
pub fn build_pictogram_prompt(row_count: usize) -> String {
    format!(
        r#"This image has {row_count} numbered rows separated by black lines. Each row shows one small map symbol (pictogram) cut out of a ski resort map, enlarged. The large red number at the left is the row number, not part of the symbol.

Go through the rows one by one, from row 1 to row {row_count}. For each row, first describe in a few words what the symbol shows (for example "blue square with white WC", "orange square with fork and knife", "red cross on white", "orange square with letter P", "magenta square with question mark", "black square with white seated people"), then say what it stands for with exactly one of these words: toilet, restaurant, first_aid, parking, information, ticket, rental, nursery, shop, lift, ski_school, other. WC means toilet; a fork, knife or cup means restaurant; a red cross means first_aid; P means parking; only a question mark or the letter i means information; people sitting side by side, a chair or a cable means lift; a letter S means ski_school; a ticket means ticket. Use "other" when unsure. Never move a symbol from one row to another.

Return ONLY a single valid JSON object with exactly {row_count} entries in row order:
{{"rows": [{{"row": <row number>, "seen": "<what this row shows>", "text": "<one word from the list>", "name_en": "", "category": ""}}, ...]}}"#
    )
}

/// Name each pictogram `boxes[i]` with one word of `build_pictogram_prompt`'s list (one request
/// per strip of six). Fails only when no strip could be read at all.
pub async fn read_pictograms(image: &RgbImage, boxes: &[LabelBox], options: &PlanOptions) -> Result<Vec<Option<String>>, String> {
    let strips = build_label_strips(image, boxes);
    let mut words = vec![None; boxes.len()];
    let mut first_error = None;
    let mut strips_read = 0usize;
    for strip in &strips {
        // One word per row: the alignment expects about eight characters.
        let row_character_estimates = vec![8.0; strip.box_indices.len()];
        let reply = match encode_strip_data_url(&strip.image) {
            Ok(data_url) => post_vlm_chat(&data_url, &build_pictogram_prompt(strip.box_indices.len()), options).await,
            Err(error) => Err(error),
        };
        match reply.and_then(|text| parse_label_strip_reply(&text, &row_character_estimates)) {
            Ok(readings) => {
                strips_read += 1;
                for (row, reading) in readings.into_iter().enumerate() {
                    words[strip.box_indices[row]] = reading.map(|reading| reading.text);
                }
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    if strips_read == 0 && !strips.is_empty() {
        return Err(first_error.unwrap_or_else(|| "every pictogram strip failed".to_string()));
    }
    Ok(words)
}

/// Read the text of each ski badge `boxes[i]` in `image` with the VLM (one request per strip
/// of six). Fails only when no strip could be read at all.
pub async fn read_ski_badges(image: &RgbImage, boxes: &[LabelBox], options: &PlanOptions) -> Result<Vec<Option<String>>, String> {
    let strips = build_label_strips(image, boxes);
    let mut texts = vec![None; boxes.len()];
    let mut first_error = None;
    let mut strips_read = 0usize;
    for strip in &strips {
        let row_character_estimates: Vec<f32> =
            strip.box_indices.iter().map(|&box_index| boxes[box_index].estimated_characters()).collect();
        let reply = match encode_strip_data_url(&strip.image) {
            Ok(data_url) => post_vlm_chat(&data_url, &build_ski_badge_prompt(strip.box_indices.len()), options).await,
            Err(error) => Err(error),
        };
        match reply.and_then(|text| parse_label_strip_reply(&text, &row_character_estimates)) {
            Ok(readings) => {
                strips_read += 1;
                for (row, reading) in readings.into_iter().enumerate() {
                    texts[strip.box_indices[row]] = reading.map(|reading| reading.text);
                }
            }
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    if strips_read == 0 && !strips.is_empty() {
        return Err(first_error.unwrap_or_else(|| "every badge strip failed".to_string()));
    }
    Ok(texts)
}

/// One row the VLM could read.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelReading {
    pub text: String,
    pub name_en: Option<String>,
    pub category: String,
}

/// Parse a strip reply into one optional reading per row, one entry per value of
/// `row_character_estimates` (the expected character count of each row's label box).
///
/// Readings are matched to rows by a monotonic alignment rather than by the row numbers
/// the model returns: small VLMs often skip a row with no text and number the following
/// rows one too low. Readings keep their reply order; each is assigned to a later row than
/// the previous one, minimizing the mismatch between its length and the row's expected
/// length, with a small penalty when the row differs from the number the model gave.
pub fn parse_label_strip_reply(
    reply: &str,
    row_character_estimates: &[f32],
) -> Result<Vec<Option<LabelReading>>, String> {
    let row_count = row_character_estimates.len();
    let parsed = parse_json_payload(reply)?;
    let entries = parsed
        .get("rows")
        .or_else(|| parsed.get("labels"))
        .and_then(JsonValue::as_array)
        .ok_or_else(|| "label strip reply has no \"rows\" array".to_string())?;
    let mut claimed_rows = Vec::new();
    let mut readings = Vec::new();
    for entry in entries {
        let text = entry
            .get("text")
            .or_else(|| entry.get("name"))
            .and_then(JsonValue::as_str)
            .map(|text| {
                // Vertical labels come back as 東/入/口 or 東 入 口.
                text.chars()
                    .filter(|character| !character.is_whitespace() && !matches!(character, '/' | '|' | '／' | '・'))
                    .collect::<String>()
            })
            .unwrap_or_default();
        if text.chars().filter(|character| character.is_alphanumeric()).count() == 0 {
            continue;
        }
        let name_en = entry
            .get("name_en")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let category = entry
            .get("category")
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|category| POI_CATEGORIES.contains(category))
            .unwrap_or("landmark")
            .to_string();
        claimed_rows.push(
            entry
                .get("row")
                .and_then(JsonValue::as_u64)
                .map(|row| row as usize)
                .filter(|row| (1..=row_count).contains(row))
                .map(|row| row - 1),
        );
        readings.push(LabelReading { text, name_en, category });
    }
    readings.truncate(row_count);
    claimed_rows.truncate(row_count);

    let assignment = align_readings_to_rows(&readings, &claimed_rows, row_character_estimates);
    let mut aligned = vec![None; row_count];
    for (reading, row) in readings.into_iter().zip(assignment) {
        aligned[row] = Some(reading);
    }
    Ok(aligned)
}

/// Monotonic assignment of readings (in order) to strictly increasing rows.
fn align_readings_to_rows(
    readings: &[LabelReading],
    claimed_rows: &[Option<usize>],
    row_character_estimates: &[f32],
) -> Vec<usize> {
    const CLAIM_MISMATCH_COST: f32 = 0.1;
    let (reading_count, row_count) = (readings.len(), row_character_estimates.len());
    if reading_count == 0 {
        return Vec::new();
    }
    let pair_cost = |reading: usize, row: usize| {
        let characters = readings[reading].text.chars().count().max(1) as f32;
        let length_cost = (characters / row_character_estimates[row].max(1.0)).ln().abs();
        let claim_cost = match claimed_rows[reading] {
            Some(claimed) if claimed == row => 0.0,
            _ => CLAIM_MISMATCH_COST,
        };
        length_cost + claim_cost
    };
    // best[reading][row]: cheapest cost with `reading` placed on `row`.
    let mut best = vec![vec![f32::INFINITY; row_count]; reading_count];
    let mut previous_row = vec![vec![usize::MAX; row_count]; reading_count];
    for row in 0..row_count {
        best[0][row] = pair_cost(0, row);
    }
    for reading in 1..reading_count {
        let mut running_min = (f32::INFINITY, usize::MAX);
        for row in 1..row_count {
            if best[reading - 1][row - 1] < running_min.0 {
                running_min = (best[reading - 1][row - 1], row - 1);
            }
            if running_min.0.is_finite() {
                best[reading][row] = running_min.0 + pair_cost(reading, row);
                previous_row[reading][row] = running_min.1;
            }
        }
    }
    let last = reading_count - 1;
    let mut row = (0..row_count)
        .min_by(|&left, &right| best[last][left].total_cmp(&best[last][right]))
        .unwrap_or(0);
    let mut assignment = vec![0; reading_count];
    for reading in (0..reading_count).rev() {
        assignment[reading] = row;
        if reading > 0 {
            row = previous_row[reading][row];
        }
    }
    assignment
}

fn encode_strip_data_url(image: &RgbImage) -> Result<String, String> {
    let mut encoded = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, STRIP_JPEG_QUALITY)
        .encode_image(image)
        .map_err(|error| format!("encode label strip: {error}"))?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(encoded.into_inner())
    ))
}

/// Result of reading a map's labels.
pub struct LabelReadOutcome {
    /// POIs in `[0, 1]` UV space of the label image, one per legible label.
    pub pois: Vec<VlmPoi>,
    pub boxes_detected: usize,
    pub strips_sent: usize,
    pub strips_failed: usize,
    /// First VLM error, if any strip failed.
    pub first_error: Option<String>,
}

/// Label boxes and the strips that show them, ready to send.
pub struct PreparedLabels {
    pub boxes: Vec<LabelBox>,
    pub strips: Vec<LabelStrip>,
    pub image_width: u32,
    pub image_height: u32,
}

/// Detect labels in `image` (restricted to `label_area`) and build their strips (CPU only).
pub fn prepare_map_labels(image: &RgbImage, label_area: &[bool], params: &LabelParams) -> PreparedLabels {
    let boxes = detect_label_boxes(image, label_area, params);
    let strips = build_label_strips(image, &boxes);
    PreparedLabels {
        boxes,
        strips,
        image_width: image.width(),
        image_height: image.height(),
    }
}

/// Read prepared label strips with the VLM, one request per strip. Fails only when there
/// were no labels or no strip could be read at all.
pub async fn read_prepared_labels(prepared: &PreparedLabels, options: &PlanOptions) -> Result<LabelReadOutcome, String> {
    if prepared.boxes.is_empty() {
        return Err("no label candidates found inside the map".to_string());
    }
    let mut outcome = LabelReadOutcome {
        pois: Vec::new(),
        boxes_detected: prepared.boxes.len(),
        strips_sent: prepared.strips.len(),
        strips_failed: 0,
        first_error: None,
    };
    for strip in &prepared.strips {
        let row_count = strip.box_indices.len();
        let row_character_estimates: Vec<f32> = strip
            .box_indices
            .iter()
            .map(|&box_index| prepared.boxes[box_index].estimated_characters())
            .collect();
        let reply = match encode_strip_data_url(&strip.image) {
            Ok(data_url) => post_vlm_chat(&data_url, &build_label_strip_prompt(row_count), options).await,
            Err(error) => Err(error),
        };
        let readings = match reply.and_then(|text| parse_label_strip_reply(&text, &row_character_estimates)) {
            Ok(readings) => readings,
            Err(error) => {
                outcome.strips_failed += 1;
                outcome.first_error.get_or_insert(error);
                continue;
            }
        };
        for (row, reading) in readings.into_iter().enumerate() {
            let Some(reading) = reading else { continue };
            let box_index = strip.box_indices[row];
            let [x, y] = prepared.boxes[box_index].center_uv(prepared.image_width, prepared.image_height);
            outcome.pois.push(VlmPoi {
                id: format!("label_{}", box_index + 1),
                name: reading.text,
                name_en: reading.name_en,
                category: reading.category,
                x,
                y,
            });
        }
    }
    if outcome.strips_failed == outcome.strips_sent {
        return Err(outcome.first_error.unwrap_or_else(|| "every label strip failed".to_string()));
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board_with_labels() -> RgbImage {
        let mut image = RgbImage::from_pixel(512, 384, Rgb([105, 165, 150]));
        // Two "words" of 3 glyph blocks each and one long map line.
        for (left, top) in [(100u32, 100u32), (300, 250)] {
            for glyph in 0..3u32 {
                for y in top..top + 9 {
                    for x in left + glyph * 11..left + glyph * 11 + 8 {
                        if (x + y) % 3 != 0 {
                            image.put_pixel(x, y, Rgb([35, 38, 42]));
                        }
                    }
                }
            }
        }
        for x in 20..490 {
            image.put_pixel(x, 40, Rgb([35, 38, 42]));
        }
        image
    }

    #[test]
    fn detects_word_boxes_and_ignores_long_lines() {
        let image = board_with_labels();
        let label_area = vec![true; (image.width() * image.height()) as usize];
        let boxes = detect_label_boxes(&image, &label_area, &LabelParams::default());
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        let [u, v] = boxes[0].center_uv(image.width(), image.height());
        assert!((u - 116.0 / 512.0).abs() < 0.01 && (v - 104.5 / 384.0).abs() < 0.01, "{u} {v}");
        let outside_only = vec![false; label_area.len()];
        assert!(detect_label_boxes(&image, &outside_only, &LabelParams::default()).is_empty());
    }

    #[test]
    fn strips_hold_six_rows_each() {
        let image = board_with_labels();
        let label = LabelBox { x_min: 100, y_min: 100, x_max: 130, y_max: 109, glyph_pixels: 100 };
        let strips = build_label_strips(&image, &[label; 9]);
        assert_eq!(strips.len(), 2);
        assert_eq!(strips[0].image.height(), STRIP_ROW_HEIGHT * 6);
        assert_eq!(strips[1].box_indices, vec![6, 7, 8]);
        assert_eq!(strips[0].image.get_pixel(12, 30), &Rgb([255, 255, 255]));
    }

    #[test]
    fn parses_rows_by_number_and_drops_empty_ones() {
        let reply = r#"```json
{"rows": [{"row": 2, "text": "南/入 口", "name_en": "South Entrance", "category": "landmark"},
          {"row": 1, "text": "", "category": ""},
          {"row": 3, "text": "芝生広場", "name_en": "Lawn", "category": "plaza"}]}
```"#;
        let readings = parse_label_strip_reply(reply, &[1.5, 3.0, 4.0]).expect("parsed");
        assert_eq!(readings[0], None);
        assert_eq!(readings[1].as_ref().unwrap().text, "南入口");
        assert_eq!(readings[2].as_ref().unwrap().category, "landmark");
    }

    #[test]
    fn realigns_readings_when_the_model_skips_an_empty_row() {
        // Row 2 shows only a map shape; the model skipped it and numbered the rest one low.
        let reply = r#"{"rows": [
            {"row": 1, "text": "東区域"},
            {"row": 2, "text": "区域"},
            {"row": 3, "text": "レストコーナー"},
            {"row": 4, "text": "南入口"}]}"#;
        let estimates = [3.0, 1.3, 2.0, 7.0, 3.0];
        let readings = parse_label_strip_reply(reply, &estimates).expect("parsed");
        let texts: Vec<Option<&str>> = readings.iter().map(|reading| reading.as_ref().map(|r| r.text.as_str())).collect();
        assert_eq!(texts, [Some("東区域"), None, Some("区域"), Some("レストコーナー"), Some("南入口")]);
    }
}
