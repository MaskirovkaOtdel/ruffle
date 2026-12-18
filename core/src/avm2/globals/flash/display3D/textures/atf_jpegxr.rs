use crate::avm2::activation::Activation;
use crate::avm2::bytearray::ByteArrayStorage;
use crate::avm2::error::{Error, make_error_3675, make_error_3679};
use crate::avm2::object::{Object, TextureObject};
use crate::avm2_stub_method;
use lzma_rs::decompress::{Options, UnpackedSize};
use lzma_rs::error::Error as LzmaError;
use ruffle_render::atf::ATFTexture;
use ruffle_render::atf::ATFTextureData;
use ruffle_render::jpegxr;

pub fn do_compressed_upload<'gc>(
    activation: &mut Activation<'_, 'gc>,
    texture: TextureObject<'gc>,
    data: Object<'gc>,
    byte_array_offset: usize,
    is_cube: bool,
) -> Result<(), Error<'gc>> {
    // The bytes and the offset are supplied by ActionScript, so nothing in
    // this function may panic on malformed input: every failure to parse or
    // decode the ATF data is reported as error 3679, the same error used
    // below for ATF dimensions that do not match the texture. The texture is
    // only written once the whole image has been decoded, so returning an
    // error partway through leaves it unchanged.
    let Some(bytes) = data.as_bytearray() else {
        return Err(make_error_3679(activation));
    };
    let Some(raw_atf) = ByteArrayStorage::bytes(&bytes).get(byte_array_offset..) else {
        return Err(make_error_3679(activation));
    };

    let atf_texture = ATFTexture::from_bytes(raw_atf).map_err(|_| make_error_3679(activation))?;

    if atf_texture.width != texture.handle().width()
        || atf_texture.height != texture.handle().height()
    {
        return Err(make_error_3679(activation));
    }

    if is_cube != atf_texture.cubemap {
        return Err(make_error_3675(activation));
    }

    // Just use the first mip level for now. We ignore the builtin format - the JPEG-XR format
    // appears to override it
    let Some(first_mip) = atf_texture
        .face_mip_data
        .first()
        .and_then(|face| face.first())
    else {
        return Err(make_error_3679(activation));
    };
    let bitmap = match first_mip {
        ATFTextureData::JpegXR(bytes) => {
            check_size(activation, bytes, atf_texture.width, atf_texture.height)?;
            jpegxr::decode_rgba8(bytes)
                .map_err(|_| make_error_3679(activation))?
                .data
        }
        ATFTextureData::CompressedAlpha {
            dxt1_alpha_compressed,
            jpegxr_alpha: orig_jpegxr_alpha,
            dxt5_rgb_compressed,
            jpegxr_bgr: orig_jpegxr_bgr,
        } => {
            let dxt1_alpha =
                decompress_lzma(dxt1_alpha_compressed).map_err(|_| make_error_3679(activation))?;
            let dxt5_rgb =
                decompress_lzma(dxt5_rgb_compressed).map_err(|_| make_error_3679(activation))?;

            // 'COMPRESSED_ALPHA' images are encoded in a very strange way. The LZMA-compressed DXT1/DXT5
            // sections just hold the DXT lookup table block. The associated values for each block
            // are stored in JPEG-XR images, which are optionally compressed
            check_size(
                activation,
                orig_jpegxr_alpha,
                atf_texture.width / 4,
                atf_texture.height / 2,
            )?;
            if !jpegxr::is_gray8(orig_jpegxr_alpha).map_err(|_| make_error_3679(activation))? {
                return Err(make_error_3679(activation));
            }
            let jpegxr_alpha = jpegxr::decode_rgba8(orig_jpegxr_alpha)
                .map_err(|_| make_error_3679(activation))?
                .data;

            check_size(
                activation,
                orig_jpegxr_bgr,
                atf_texture.width / 4,
                atf_texture.height / 2,
            )?;
            let jpegxr_bgr = jpegxr::decode_rgb565(orig_jpegxr_bgr)
                .map_err(|_| make_error_3679(activation))?
                .data;

            let mut reconstructed_dxt = vec![];

            if dxt1_alpha.len() / 6 != dxt5_rgb.len() / 4
                || jpegxr_alpha.len() / 8 != jpegxr_bgr.len() / 4
                || dxt1_alpha.len() / 6 != jpegxr_alpha.len() / 8
            {
                return Err(make_error_3679(activation));
            }

            let second_half = ((atf_texture.width / 4) * (atf_texture.height / 4)) as usize;
            let block_count = dxt1_alpha.len() / 6;

            // The relationships above only relate the section lengths to each
            // other. The reconstruction loop also reads the second half of
            // each JPEG-XR image, at offsets derived from the ATF header
            // dimensions, so check that those reads stay in bounds too.
            if jpegxr_alpha.len() < (second_half + block_count) * 4
                || jpegxr_bgr.len() < (second_half + block_count) * 2
            {
                return Err(make_error_3679(activation));
            }

            // The two values for each pixels are split across the upper and lower halves of the image.
            // See https://github.com/adobe/dds2atf/blob/cbc479be2e77daa273306161af571f8255aec78d/pvr2atfcore.cpp#L884
            for i in 0..block_count {
                let alpha_lookup_table = &dxt1_alpha[i * 6..(i + 1) * 6];
                let jpegxr_alpha_first = &jpegxr_alpha[i * 4..(i + 1) * 4];
                // Each pixel is 4 bytes (RGBA), so multiply the pixel index by 4
                let jpegxr_alpha_second =
                    &jpegxr_alpha[((second_half + i) * 4)..((second_half + i + 1) * 4)];

                let rgb_lookup_table = &dxt5_rgb[i * 4..(i + 1) * 4];
                let jpegxr_bgr_first = &jpegxr_bgr[(i * 2)..((i + 1) * 2)];
                // Each pixel is 2 bytes, so multiply second_half by 2 to get the correct
                // start of the second half of the image
                let jpegxr_bgr_second =
                    &jpegxr_bgr[(second_half * 2 + (i * 2))..(second_half * 2 + ((i + 1) * 2))];

                // We decoded as grayscale, so just use the red values (all of the rgb values
                // should be the same)
                reconstructed_dxt.push(jpegxr_alpha_first[0]);
                reconstructed_dxt.push(jpegxr_alpha_second[0]);
                // Copy the corresponding lookup table
                reconstructed_dxt.extend(alpha_lookup_table);

                // Copy the two 16-bit values
                reconstructed_dxt.extend(jpegxr_bgr_first);
                reconstructed_dxt.extend(jpegxr_bgr_second);

                // Copy the lookup table
                reconstructed_dxt.extend(rgb_lookup_table);
            }

            reconstructed_dxt
        }
        ATFTextureData::CompressedRawAlpha {
            dxt5,
            pvrtc: _,
            etc1: _,
            etc2: _,
        } => {
            // DXT5 seems to be the most widely supported, so let's use that for now.
            // TODO - fallback to other formats if DXT5 data isn't present
            // (or if we're on Android/iOS).
            if dxt5.is_empty() {
                avm2_stub_method!(
                    activation,
                    "flash.display3D.textures.Texture",
                    "uploadCompressedTextureFromByteArray",
                    "with empty DXT5 data in CompressedRawAlpha"
                );
            }
            dxt5.clone()
        }
        ATFTextureData::Unknown(_) => {
            return Err(format!("Unsupported ATF format: {:?}", atf_texture.format).into());
        }
    };

    texture
        .context3d()
        .copy_pixels_to_texture(bitmap, texture.handle(), 0);

    Ok(())
}

/// Checks that a JPEG-XR image's header dimensions match the ones from the ATF
/// header. Called before decoding, so a bogus header can't make us decode a
/// huge image just to reject it afterwards.
fn check_size<'gc>(
    activation: &mut Activation<'_, 'gc>,
    data: &[u8],
    atf_width: u32,
    atf_height: u32,
) -> Result<(), Error<'gc>> {
    let (width, height) = jpegxr::dimensions(data).map_err(|_| make_error_3679(activation))?;
    if width != atf_width || height != atf_height {
        return Err(make_error_3679(activation));
    }
    Ok(())
}

/// Decompresses LZMA data from an ATF file, whose header doesn't store the
/// uncompressed size (see <https://github.com/adobe/dds2atf/issues/5>).
fn decompress_lzma(mut data: &[u8]) -> Result<Vec<u8>, LzmaError> {
    let options = Options {
        unpacked_size: UnpackedSize::UseProvided(None),
        ..Default::default()
    };

    let mut output = Vec::with_capacity(data.len());
    lzma_rs::lzma_decompress_with_options(&mut data, &mut output, &options)?;

    Ok(output)
}
