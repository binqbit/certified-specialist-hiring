use super::*;
use axum::{
    body::Bytes,
    extract::{FromRequest, Path, Request, State},
    http::header,
};
use image::{imageops, DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits};
use sha2::{Digest, Sha256};
use std::io::Cursor;
use std::time::Duration;

pub(super) const MAX_UPLOAD_BYTES: usize = 5 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const MAX_PIXELS: u64 = 24_000_000;
const PHOTO_SIDE: u32 = 256;
const SIZE_ERROR: &str = "Choose a photo up to 8192 pixels per side and 24 megapixels.";

fn dimensions_allowed(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && u64::from(w) * u64::from(h) <= MAX_PIXELS
}

// A WebP canvas can contain separately sized lossy frames and metadata. Check
// their declared ranges before handing them to the decoder for allocation.
fn check_webp_chunks(mut chunks: &[u8], inside_frame: bool) -> Option<()> {
    while !chunks.is_empty() {
        let (header, data) = chunks.split_first_chunk::<8>()?;
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        let (chunk, rest) = data.split_at_checked(size)?;
        chunks = rest.get(size % 2..)?;
        match &header[..4] {
            b"VP8 " => {
                let w = u16::from_le_bytes(chunk.get(6..8)?.try_into().ok()?) & 0x3fff;
                let h = u16::from_le_bytes(chunk.get(8..10)?.try_into().ok()?) & 0x3fff;
                if !dimensions_allowed(w.into(), h.into()) {
                    return None;
                }
            }
            b"ANMF" if !inside_frame => check_webp_chunks(chunk.get(16..)?, true)?,
            b"ANMF" => return None,
            _ => {}
        }
    }
    Some(())
}

fn checked_webp(body: &[u8]) -> Option<&[u8]> {
    let size = u32::from_le_bytes(body.get(4..8)?.try_into().ok()?);
    let end = usize::try_from(size).ok()?.checked_add(8)?;
    let riff = body.get(..end)?;
    check_webp_chunks(riff.get(12..)?, false)?;
    Some(riff)
}

fn declared_format(headers: &HeaderMap) -> Result<ImageFormat> {
    let mime = headers
        .get(header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .and_then(|value| value.split(';').next())
        .unwrap_or_default()
        .trim();
    if mime.eq_ignore_ascii_case("image/jpeg") {
        Ok(ImageFormat::Jpeg)
    } else if mime.eq_ignore_ascii_case("image/png") {
        Ok(ImageFormat::Png)
    } else if mime.eq_ignore_ascii_case("image/webp") {
        Ok(ImageFormat::WebP)
    } else {
        Err(error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Choose a JPEG, PNG or WebP photo.",
        ))
    }
}

fn decode_error(err: ImageError) -> MarketError {
    match err {
        ImageError::Limits(_) => invalid(SIZE_ERROR),
        _ => invalid("The photo could not be read. Choose a valid JPEG, PNG or WebP image."),
    }
}

fn normalize(body: &[u8], format: ImageFormat) -> Result<Vec<u8>> {
    if image::guess_format(body).ok() != Some(format) {
        return Err(invalid("The photo does not match its declared image type."));
    }
    let body = if format == ImageFormat::WebP {
        checked_webp(body).ok_or_else(|| {
            invalid("Choose a valid WebP photo within the supported pixel limits.")
        })?
    } else {
        body
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(192 * 1024 * 1024);
    let mut reader = ImageReader::with_format(Cursor::new(body), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(decode_error)?;
    let (w, h) = decoder.dimensions();
    if !dimensions_allowed(w, h) {
        return Err(invalid(SIZE_ERROR));
    }
    let orientation = decoder.orientation().map_err(decode_error)?;
    let pixels = DynamicImage::from_decoder(decoder)
        .map_err(decode_error)?
        .into_rgba8();
    let side = w.min(h);
    let square = imageops::crop_imm(&pixels, (w - side) / 2, (h - side) / 2, side, side);
    let thumbnail = imageops::resize(
        &*square,
        PHOTO_SIDE,
        PHOTO_SIDE,
        imageops::FilterType::Triangle,
    );
    let mut photo = DynamicImage::ImageRgba8(thumbnail);
    photo.apply_orientation(orientation);
    let mut output = Cursor::new(Vec::new());
    photo
        .write_to(&mut output, ImageFormat::WebP)
        .map_err(|err| {
            tracing::error!(error = %err, "could not encode profile photo");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not save this photo.",
            )
        })?;
    Ok(output.into_inner())
}

pub(super) async fn replace(State(m): State<Market>, request: Request) -> Reply {
    let owner = actor(&m, request.headers()).await?;
    let format = declared_format(request.headers())?;
    let _upload = m.avatar_uploads.try_acquire().map_err(|_| {
        error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Too many photo uploads. Try again.",
        )
    })?;
    let body = tokio::time::timeout(Duration::from_secs(90), Bytes::from_request(request, &m))
        .await
        .map_err(|_| {
            error(
                StatusCode::REQUEST_TIMEOUT,
                "The photo upload timed out. Try again.",
            )
        })?
        .map_err(|err| {
            if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
                error(err.status(), "Choose a photo of 5 MiB or less.")
            } else {
                error(err.status(), "The photo upload could not be read.")
            }
        })?;
    let permit = m.avatar_decoder.lock_owned().await;
    let photo = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        normalize(&body, format)
    })
    .await
    .map_err(|err| {
        tracing::error!(error = %err, "profile photo processing failed");
        error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not process this photo.",
        )
    })??;
    let digest = hex::encode(Sha256::digest(&photo));
    sqlx::query(
        "INSERT INTO public.profile_avatars(actor_id, digest, image) VALUES ($1, $2, $3)
         ON CONFLICT (actor_id) DO UPDATE SET digest = EXCLUDED.digest, image = EXCLUDED.image
         WHERE profile_avatars.digest IS DISTINCT FROM EXCLUDED.digest",
    )
    .bind(&owner.id)
    .bind(&digest)
    .bind(photo)
    .execute(&m.pool)
    .await?;
    Ok(Json(
        json!({"avatarUrl": format!("/api/avatars/{}/{digest}", owner.id)}),
    ))
}

pub(super) async fn remove(State(m): State<Market>, headers: HeaderMap) -> Reply {
    let owner = actor(&m, &headers).await?;
    sqlx::query("DELETE FROM public.profile_avatars WHERE actor_id = $1")
        .bind(owner.id)
        .execute(&m.pool)
        .await?;
    Ok(Json(json!({"avatarUrl": null})))
}

pub(super) async fn get(
    State(m): State<Market>,
    Path((actor_id, digest)): Path<(String, String)>,
) -> Result<Response> {
    let prefix = if m.mode == Mode::Local {
        "local:"
    } else {
        "wallet:testnet:"
    };
    if !actor_id.starts_with(prefix)
        || digest.len() != 64
        || !digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(missing());
    }
    let bytes: Vec<u8> = sqlx::query_scalar(
        "SELECT image FROM public.profile_avatars WHERE actor_id = $1 AND digest = $2",
    )
    .bind(actor_id)
    .bind(digest)
    .fetch_optional(&m.pool)
    .await?
    .ok_or_else(missing)?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};

    #[test]
    fn webp_chunk_bounds_allow_optional_padded_chunks_and_require_complete_data() {
        let original = DynamicImage::new_rgb8(2, 2);
        let mut encoded = Cursor::new(Vec::new());
        original.write_to(&mut encoded, ImageFormat::WebP).unwrap();
        let mut webp = encoded.into_inner();
        let extra = webp.len();
        webp.extend_from_slice(b"JUNK");
        webp.extend_from_slice(&3_u32.to_le_bytes());
        webp.extend_from_slice(&[1, 2, 3, 0]);
        let riff_size = (webp.len() - 8) as u32;
        webp[4..8].copy_from_slice(&riff_size.to_le_bytes());
        assert_eq!(checked_webp(&webp), Some(webp.as_slice()));
        assert!(checked_webp(&webp[..webp.len() - 1]).is_none());
        webp[extra + 4..extra + 8].copy_from_slice(&5_u32.to_le_bytes());
        assert!(checked_webp(&webp).is_none());
    }

    #[test]
    fn cropped_png_and_webp_preserve_the_translucent_center() {
        let center = Rgba([40, 110, 200, 128]);
        let input = DynamicImage::ImageRgba8(RgbaImage::from_fn(9, 3, |x, _| {
            if (3..6).contains(&x) {
                center
            } else {
                Rgba([240, 15, 15, 255])
            }
        }));
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            let mut encoded = Cursor::new(Vec::new());
            input.write_to(&mut encoded, format).unwrap();
            let photo = normalize(encoded.get_ref(), format).unwrap();
            let decoded = image::load_from_memory_with_format(&photo, ImageFormat::WebP)
                .unwrap()
                .into_rgba8();
            assert_eq!(decoded.dimensions(), (256, 256));
            assert!(decoded.pixels().all(|&p| p == center));
        }
    }

    #[test]
    fn jpeg_camera_orientation_is_applied_and_metadata_removed() {
        let input = RgbImage::from_fn(32, 32, |x, _| {
            if x < 16 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let mut jpeg = Vec::new();
        let mut encoder = JpegEncoder::new_with_quality(&mut jpeg, 95);
        // Little-endian TIFF with one EXIF orientation tag, 6 (90 degrees clockwise).
        let exif = hex::decode("49492a0008000000010012010300010000000600000000000000").unwrap();
        encoder.set_exif_metadata(exif).unwrap();
        encoder.encode_image(&input).unwrap();
        let photo = normalize(&jpeg, ImageFormat::Jpeg).unwrap();
        let mut decoder = ImageReader::with_format(Cursor::new(photo), ImageFormat::WebP)
            .into_decoder()
            .unwrap();
        assert!(decoder.exif_metadata().unwrap().is_none());
        let pixels = DynamicImage::from_decoder(decoder).unwrap().into_rgb8();
        assert!(pixels.get_pixel(128, 32)[0] > 240);
        assert!(pixels.get_pixel(128, 224)[2] > 240);
    }
}
