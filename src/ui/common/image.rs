use eframe::egui::ColorImage;
use presentator_engine_api::{AlphaRepresentation, ImageBuffer, PixelFormat};

pub(crate) fn into_color_image(buffer: ImageBuffer) -> Result<ColorImage, String> {
    let size = [buffer.width as usize, buffer.height as usize];
    let packed = pack(buffer)?;
    match packed.format {
        PixelFormat::Rgb8 => {
            let pixels = packed.width as usize * packed.height as usize;
            let mut rgba = Vec::with_capacity(pixels.saturating_mul(4));
            for rgb in packed.data.chunks_exact(3) {
                rgba.extend_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
            Ok(ColorImage::from_rgba_unmultiplied(size, &rgba))
        }
        PixelFormat::Rgba8 => match packed.alpha {
            AlphaRepresentation::Straight => {
                Ok(ColorImage::from_rgba_unmultiplied(size, &packed.data))
            }
            AlphaRepresentation::Premultiplied => {
                Ok(ColorImage::from_rgba_premultiplied(size, &packed.data))
            }
            AlphaRepresentation::None => Err("RGBA buffer has no alpha representation".into()),
        },
    }
}

fn pack(mut buffer: ImageBuffer) -> Result<ImageBuffer, String> {
    if buffer.is_packed() {
        return Ok(buffer);
    }
    let row_len = buffer.width as usize * buffer.format.bytes_per_pixel();
    let packed_len = buffer.packed_len().map_err(|error| error.to_string())?;
    let mut packed = Vec::with_capacity(packed_len);
    for row in 0..buffer.height as usize {
        let start = row * buffer.row_stride;
        let end = start + row_len;
        packed.extend_from_slice(
            buffer
                .data
                .get(start..end)
                .ok_or_else(|| "image row exceeds buffer".to_string())?,
        );
    }
    buffer.data = packed;
    buffer.row_stride = row_len;
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_rgb_and_padded_straight_rgba() {
        let rgb = ImageBuffer::new(
            1,
            1,
            PixelFormat::Rgb8,
            AlphaRepresentation::None,
            3,
            vec![1, 2, 3],
        )
        .unwrap();
        let image = into_color_image(rgb).unwrap();
        assert_eq!(image.pixels[0].to_srgba_unmultiplied(), [1, 2, 3, 255]);

        let rgba = ImageBuffer::new(
            1,
            2,
            PixelFormat::Rgba8,
            AlphaRepresentation::Straight,
            8,
            vec![1, 2, 3, 4, 99, 99, 99, 99, 5, 6, 7, 8],
        )
        .unwrap();
        let image = into_color_image(rgba).unwrap();
        assert_eq!(image.pixels[0].to_srgba_unmultiplied(), [1, 2, 3, 4]);
        assert_eq!(image.pixels[1].to_srgba_unmultiplied(), [5, 6, 7, 8]);
    }
}
