use eframe::egui::ColorImage;
use presentator_engine_api::{AlphaRepresentation, ImageBuffer, PixelFormat};

pub(crate) fn into_color_image(buffer: ImageBuffer) -> Result<ColorImage, String> {
    let packed = pack(buffer)?;
    let size = [packed.width, packed.height];
    match packed.format {
        PixelFormat::Rgb8 => {
            let pixels = packed.width * packed.height;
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

struct Projection {
    width: usize,
    height: usize,
    format: PixelFormat,
    alpha: AlphaRepresentation,
    data: Vec<u8>,
}

fn pack(buffer: ImageBuffer) -> Result<Projection, String> {
    buffer.validate().map_err(|error| error.to_string())?;
    let width = buffer.width() as usize;
    let height = buffer.height() as usize;
    let format = buffer.format();
    let alpha = buffer.alpha();
    let row_len = width
        .checked_mul(format.bytes_per_pixel())
        .ok_or_else(|| "image row length overflow".to_string())?;
    if buffer.is_packed() {
        return Ok(Projection {
            width,
            height,
            format,
            alpha,
            data: buffer.into_data(),
        });
    }
    let packed_len = buffer.packed_len().map_err(|error| error.to_string())?;
    let mut packed = Vec::with_capacity(packed_len);
    for row in 0..height {
        let start = row
            .checked_mul(buffer.row_stride())
            .ok_or_else(|| "image row offset overflow".to_string())?;
        let end = start
            .checked_add(row_len)
            .ok_or_else(|| "image row end overflow".to_string())?;
        packed.extend_from_slice(
            buffer
                .data()
                .get(start..end)
                .ok_or_else(|| "image row exceeds buffer".to_string())?,
        );
    }
    Ok(Projection {
        width,
        height,
        format,
        alpha,
        data: packed,
    })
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
