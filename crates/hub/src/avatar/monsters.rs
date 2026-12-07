//! Original procedural pixel characters; no external artwork or account lookup.
use image::{Rgb, RgbImage};
use sha2::{Digest, Sha256};

const SIZE: u32 = 32;
const INK: [u8; 3] = [27, 31, 43];
const WHITE: [u8; 3] = [255, 249, 237];
const PALETTES: [([u8; 3], [u8; 3]); 10] = [
    ([29, 38, 49], [111, 213, 211]),
    ([40, 31, 49], [201, 154, 241]),
    ([33, 41, 36], [165, 218, 128]),
    ([43, 34, 32], [246, 179, 113]),
    ([36, 34, 49], [143, 180, 245]),
    ([45, 31, 40], [240, 150, 187]),
    ([38, 39, 29], [230, 216, 122]),
    ([28, 42, 43], [123, 218, 177]),
    ([43, 31, 34], [239, 139, 122]),
    ([30, 35, 48], [176, 182, 242]),
];

fn rect(image: &mut RgbImage, x: i32, y: i32, w: i32, h: i32, color: [u8; 3]) {
    for py in y.max(0)..(y + h).min(SIZE as i32) {
        for px in x.max(0)..(x + w).min(SIZE as i32) {
            image.put_pixel(px as u32, py as u32, Rgb(color));
        }
    }
}
fn shade(color: [u8; 3], factor: u16) -> [u8; 3] {
    color.map(|channel| (u16::from(channel) * factor / 100).min(255) as u8)
}
fn eye(image: &mut RgbImage, x: i32, y: i32, size: i32, gaze: i32) {
    rect(image, x - 1, y, size + 2, size, INK);
    rect(image, x, y - 1, size, size + 2, INK);
    rect(image, x, y, size, size, WHITE);
    let pupil = if size >= 7 { 3 } else { 2 };
    let center = (size - pupil) / 2;
    rect(
        image,
        x + (center + gaze).clamp(0, size - pupil),
        y + center,
        pupil,
        pupil + 1,
        INK,
    );
}

/// 32 logical pixels enlarged with nearest-neighbor so small avatars retain crisp features.
pub(super) fn render(user_id: &str) -> RgbImage {
    let seed = Sha256::digest(format!("vnox-pixel-monster-v2:{user_id}"));
    let (background, body) = PALETTES[seed[0] as usize % PALETTES.len()];
    let dark = shade(body, 69);
    let light = shade(body, 115);
    let mut image = RgbImage::from_pixel(SIZE, SIZE, Rgb(background));
    // A quiet backdrop and ground shadow keep the silhouette legible inside a round crop.
    rect(&mut image, 7, 6, 18, 20, shade(background, 120));
    rect(&mut image, 9, 28, 14, 1, shade(background, 65));
    let half = 7 + i32::from(seed[1] % 3);
    let left = 16 - half;
    let top = 10 + i32::from(seed[2] % 2);
    let bottom = 25;
    // Feet, hands, then the body: overlapping pixels create simple original silhouettes.
    let foot = i32::from(seed[3] % 2);
    rect(&mut image, 10 - foot, 24, 4, 4, dark);
    rect(&mut image, 18 + foot, 24, 4, 4, dark);
    rect(
        &mut image,
        left - 3,
        18,
        4,
        4 + i32::from(seed[4] % 2),
        dark,
    );
    rect(
        &mut image,
        16 + half - 1,
        18,
        4,
        4 + i32::from(seed[4] % 2),
        dark,
    );
    for y in top..bottom {
        let cut = if y == top {
            3
        } else if y == top + 1 || y == bottom - 1 {
            1
        } else {
            0
        };
        rect(&mut image, left + cut, y, half * 2 - cut * 2, 1, body);
        if y > top + 2 && y < bottom - 1 {
            rect(&mut image, 16 + half - 2, y, 2, 1, dark);
        }
    }
    match seed[5] % 4 {
        0 => {
            // Two soft horns.
            for x in [left + 2, 16 + half - 5] {
                rect(&mut image, x, top - 3, 3, 5, dark);
                rect(&mut image, x + 1, top - 4, 2, 3, WHITE);
            }
        }
        1 => {
            // A single offset antenna.
            let x = 13 + i32::from(seed[6] % 5);
            rect(&mut image, x, top - 4, 2, 5, dark);
            rect(&mut image, x - 1, top - 6, 4, 3, light);
        }
        2 => {
            // Broad folded ears.
            rect(&mut image, left - 2, top, 4, 6, dark);
            rect(&mut image, 16 + half - 2, top, 4, 6, dark);
            rect(&mut image, left - 1, top + 1, 2, 3, light);
            rect(&mut image, 16 + half - 1, top + 1, 2, 3, light);
        }
        _ => {
            // A three-pixel tuft.
            for (x, h) in [(13, 3), (16, 5), (19, 2)] {
                rect(&mut image, x, top - h, 2, h + 1, dark);
            }
        }
    }
    let gaze = i32::from(seed[7] % 3) - 1;
    if seed[8] % 4 == 0 {
        eye(&mut image, 12, 13, 8, gaze);
    } else {
        eye(&mut image, 10, 14, 5, gaze);
        eye(&mut image, 18, 14, 5, gaze);
        if seed[9] & 1 == 0 {
            rect(&mut image, 10, 12, 4, 1, dark);
            rect(&mut image, 19, 12, 4, 1, dark);
        }
    }
    rect(&mut image, 9, 21, 2, 1, light);
    rect(&mut image, 23, 21, 2, 1, light);
    match seed[10] % 3 {
        0 => {
            rect(&mut image, 13, 22, 7, 2, INK);
            rect(&mut image, 14, 24, 5, 1, INK);
            rect(&mut image, 14, 22, 2, 1, WHITE);
        }
        1 => {
            rect(&mut image, 14, 22, 5, 2, INK);
            rect(&mut image, 16, 23, 2, 1, [244, 130, 154]);
        }
        _ => {
            rect(&mut image, 13, 22, 2, 1, INK);
            rect(&mut image, 18, 22, 2, 1, INK);
            rect(&mut image, 15, 23, 3, 1, INK);
        }
    }
    image::imageops::resize(
        &image,
        super::OUTPUT_SIDE,
        super::OUTPUT_SIDE,
        image::imageops::FilterType::Nearest,
    )
}
