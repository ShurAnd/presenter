use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaRepresentation {
    None,
    Straight,
    Premultiplied,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBuffer {
    width: u32,
    height: u32,
    format: PixelFormat,
    alpha: AlphaRepresentation,
    row_stride: usize,
    data: Vec<u8>,
    request_id: Option<u64>,
    generation: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageBufferError(pub String);

impl fmt::Display for ImageBufferError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ImageBufferError {}

impl ImageBuffer {
    pub fn new(
        width: u32,
        height: u32,
        format: PixelFormat,
        alpha: AlphaRepresentation,
        row_stride: usize,
        data: Vec<u8>,
    ) -> Result<Self, ImageBufferError> {
        let buffer = Self {
            width,
            height,
            format,
            alpha,
            row_stride,
            data,
            request_id: None,
            generation: None,
        };
        buffer.validate()?;
        Ok(buffer)
    }

    pub fn rgba_straight(width: u32, height: u32, data: Vec<u8>) -> Result<Self, ImageBufferError> {
        let row_stride = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| ImageBufferError("image row stride overflow".into()))?;
        Self::new(
            width,
            height,
            PixelFormat::Rgba8,
            AlphaRepresentation::Straight,
            row_stride,
            data,
        )
    }

    pub fn rgba_premultiplied(
        width: u32,
        height: u32,
        data: Vec<u8>,
    ) -> Result<Self, ImageBufferError> {
        let row_stride = (width as usize)
            .checked_mul(4)
            .ok_or_else(|| ImageBufferError("image row stride overflow".into()))?;
        Self::new(
            width,
            height,
            PixelFormat::Rgba8,
            AlphaRepresentation::Premultiplied,
            row_stride,
            data,
        )
    }

    pub fn with_identity(mut self, request_id: u64, generation: u64) -> Self {
        self.request_id = Some(request_id);
        self.generation = Some(generation);
        self
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn format(&self) -> PixelFormat {
        self.format
    }

    pub fn alpha(&self) -> AlphaRepresentation {
        self.alpha
    }

    pub fn row_stride(&self) -> usize {
        self.row_stride
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    pub fn request_id(&self) -> Option<u64> {
        self.request_id
    }

    pub fn generation(&self) -> Option<u64> {
        self.generation
    }

    pub fn validate(&self) -> Result<(), ImageBufferError> {
        if self.width == 0 || self.height == 0 {
            return Err(ImageBufferError("image dimensions must be non-zero".into()));
        }
        if self.format == PixelFormat::Rgb8 && self.alpha != AlphaRepresentation::None {
            return Err(ImageBufferError("RGB buffer cannot declare alpha".into()));
        }
        if self.format == PixelFormat::Rgba8 && self.alpha == AlphaRepresentation::None {
            return Err(ImageBufferError("RGBA buffer must declare alpha representation".into()));
        }
        let packed_stride = (self.width as usize)
            .checked_mul(self.format.bytes_per_pixel())
            .ok_or_else(|| ImageBufferError("image row stride overflow".into()))?;
        if self.row_stride < packed_stride {
            return Err(ImageBufferError("image row stride is shorter than a packed row".into()));
        }
        let required = self
            .row_stride
            .checked_mul(self.height as usize)
            .ok_or_else(|| ImageBufferError("image buffer length overflow".into()))?;
        if self.data.len() != required {
            return Err(ImageBufferError(format!(
                "image buffer length mismatch: expected {required}, got {}",
                self.data.len()
            )));
        }
        Ok(())
    }

    pub fn packed_len(&self) -> Result<usize, ImageBufferError> {
        (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(self.format.bytes_per_pixel()))
            .ok_or_else(|| ImageBufferError("packed image length overflow".into()))
    }

    pub fn is_packed(&self) -> bool {
        self.row_stride == self.width as usize * self.format.bytes_per_pixel()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_dimensions_alpha_stride_and_overflow() {
        assert!(ImageBuffer::rgba_straight(2, 2, vec![0; 16]).is_ok());
        assert!(ImageBuffer::rgba_straight(2, 2, vec![0; 15]).is_err());
        assert!(ImageBuffer::rgba_straight(u32::MAX, 2, Vec::new()).is_err());
        assert!(ImageBuffer::new(
            2,
            2,
            PixelFormat::Rgb8,
            AlphaRepresentation::Straight,
            6,
            vec![0; 12],
        )
        .is_err());
        assert!(ImageBuffer::new(
            2,
            2,
            PixelFormat::Rgba8,
            AlphaRepresentation::Premultiplied,
            12,
            vec![0; 24],
        )
        .is_ok());
    }
}
