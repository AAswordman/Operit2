use base64::{engine::general_purpose::STANDARD, Engine};
use image::codecs::{
    gif::{GifDecoder, GifEncoder, Repeat},
    png::PngDecoder,
    webp::WebPDecoder,
};
use image::imageops::{overlay, FilterType::Triangle};
use image::{AnimationDecoder, DynamicImage, Frame, ImageFormat, ImageReader, RgbaImage};
use std::{cell::RefCell, io::Cursor};

type CodecResult<T> = Result<T, Box<dyn std::error::Error>>;

const SIZE: u32 = 200;
const DIAMETER: u32 = 160;
const INSET: i64 = ((SIZE - DIAMETER) / 2) as i64;

/// Checks dimensions before allocating decoded pixels from a picked file.
fn checked_format(bytes: &[u8]) -> CodecResult<ImageFormat> {
    let format = image::guess_format(bytes)?;
    let (w, h) = ImageReader::with_format(Cursor::new(bytes), format).into_dimensions()?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 24_000_000 {
        return Err("Invalid avatar dimensions".into());
    }
    Ok(format)
}

/// Centers a circular crop on a transparent canvas, leaving room for the frame.
fn portrait(image: DynamicImage) -> RgbaImage {
    let mut photo = image
        .resize_to_fill(DIAMETER, DIAMETER, Triangle)
        .into_rgba8();
    let radius = DIAMETER as f32 / 2.0;
    for (x, y, pixel) in photo.enumerate_pixels_mut() {
        let dx = x as f32 + 0.5 - radius;
        let dy = y as f32 + 0.5 - radius;
        let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
        pixel[3] = (pixel[3] as f32 * coverage) as u8;
    }
    let mut canvas = RgbaImage::new(SIZE, SIZE);
    overlay(&mut canvas, &photo, INSET, INSET);
    canvas
}

/// Pixel placement shared by the static image and every animation frame.
#[derive(Clone, Copy)]
struct FramePlacement {
    size: u32,
    x: i64,
    y: i64,
}

/// Starts each frame from the same portrait so moving decorations leave no trails.
fn composite(base: &RgbaImage, frame: DynamicImage, placement: FramePlacement) -> RgbaImage {
    let mut result = base.clone();
    let scaled = frame
        .resize(placement.size, placement.size, Triangle)
        .into_rgba8();
    let x = (i64::from(SIZE) - i64::from(scaled.width())) / 2 + placement.x;
    let y = (i64::from(SIZE) - i64::from(scaled.height())) / 2 + placement.y;
    overlay(&mut result, &scaled, x, y);
    result
}

/// Streams fully decoded frames through the GIF encoder with their original delays.
fn animate<'a>(
    base: &RgbaImage,
    decoder: impl AnimationDecoder<'a>,
    placement: FramePlacement,
) -> CodecResult<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = GifEncoder::new_with_speed(&mut bytes, 10);
    encoder.set_repeat(Repeat::Infinite)?;
    let mut frames = decoder.into_frames().peekable();
    if frames.peek().is_none() {
        return Err("Empty avatar animation".into());
    }
    for (index, frame) in frames.enumerate() {
        let frame = frame?;
        if index >= 300 {
            return Err("Avatar animation is too long".into());
        }
        let delay = frame.delay();
        let mut canvas = composite(
            base,
            DynamicImage::ImageRgba8(frame.into_buffer()),
            placement,
        );
        // GIF has a single transparent palette entry.
        for pixel in canvas.pixels_mut() {
            if pixel[3] < 128 {
                pixel.0 = [0; 4];
            }
        }
        encoder.encode_frame(Frame::from_parts(canvas, 0, 0, delay))?;
    }
    drop(encoder);
    Ok(bytes)
}

/// Keeps static artwork lossless and decodes animated borders one frame at a time.
fn render(photo: &[u8], border: &[u8], placement: FramePlacement) -> CodecResult<Vec<u8>> {
    let base = portrait(image::load_from_memory_with_format(
        photo,
        checked_format(photo)?,
    )?);
    let input = Cursor::new(border);
    let frame = match checked_format(border)? {
        ImageFormat::Gif => return animate(&base, GifDecoder::new(input)?, placement),
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(input)?;
            if decoder.has_animation() {
                return animate(&base, decoder, placement);
            }
            DynamicImage::from_decoder(decoder)?
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::new(input)?;
            if decoder.is_apng()? {
                return animate(&base, decoder.apng()?, placement);
            }
            DynamicImage::from_decoder(decoder)?
        }
        _ => return Err("Unsupported avatar frame".into()),
    };
    let mut out = Cursor::new(Vec::new());
    composite(&base, frame, placement).write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

// One WASM instance owns the input and output of one edit.
thread_local! { static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) }; }

/// Reserves contiguous space for the two encoded images.
#[no_mangle]
pub extern "C" fn allocate(size: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|bytes| {
        bytes.resize(size, 0);
        bytes.as_mut_ptr()
    })
}

/// Replaces both inputs with the file service's base64 payload and returns its length.
#[no_mangle]
pub extern "C" fn compose(photo_len: usize, scale: u32, offset_x: i32, offset_y: i32) -> usize {
    if !(50..=200).contains(&scale)
        || !(-50..=50).contains(&offset_x)
        || !(-50..=50).contains(&offset_y)
    {
        return 0;
    }
    let placement = FramePlacement {
        size: SIZE * scale / 100,
        x: i64::from(SIZE) * i64::from(offset_x) / 100,
        y: i64::from(SIZE) * i64::from(offset_y) / 100,
    };
    BUFFER.with_borrow_mut(|bytes| {
        let (photo, border) = bytes.split_at(photo_len);
        let Ok(image) = render(photo, border, placement) else {
            return 0;
        };
        *bytes = STANDARD.encode(image).into_bytes();
        bytes.len()
    })
}

/// Exposes the result until the caller closes this instance.
#[no_mangle]
pub extern "C" fn output() -> *const u8 {
    BUFFER.with_borrow(|bytes| bytes.as_ptr())
}
