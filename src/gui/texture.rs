//! Wrap the base level of a 2D KTX texture in a temporary, unlit GLB.
//! The raw cache payload is always exported separately.
use image::ImageEncoder;
use std::io::Read;
use texture2ddecoder as codecs;
type Result<T> = std::result::Result<T, &'static str>;
const SHORT: &str = "Incomplete KTX texture";
const FORMAT: &str = "Unsupported KTX pixel format. Export the original to inspect it.";
const KTX1: &[u8] = b"\xABKTX 11\xBB\r\n\x1A\n";
const KTX2: &[u8] = b"\xABKTX 20\xBB\r\n\x1A\n";

fn word(data: &[u8], n: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(data.get(n..n + 4).ok_or(SHORT)?.try_into().unwrap()) as usize)
}
fn slice(data: &[u8], offset: usize, len: usize) -> Result<&[u8]> {
    data.get(offset..offset.checked_add(len).ok_or(SHORT)?)
        .ok_or(SHORT)
}
fn decode(data: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    let v2 = data.starts_with(KTX2);
    let (w, h, format, level) = if v2 {
        if word(data, 28)? > 1 || word(data, 32)? > 1 || word(data, 36)? != 1 {
            return Err("KTX arrays, volumes and cubemaps cannot be previewed.");
        }
        if word(data, 84)? != 0 || word(data, 92)? != 0 {
            return Err(SHORT);
        }
        (
            word(data, 20)?,
            word(data, 24)?,
            word(data, 12)?,
            slice(data, word(data, 80)?, word(data, 88)?)?,
        )
    } else if data.starts_with(KTX1) {
        if word(data, 12)? != 0x04030201
            || word(data, 44)? > 1
            || word(data, 48)? > 1
            || word(data, 52)? != 1
        {
            return Err("Expected a little-endian 2D KTX texture.");
        }
        let pos = 64 + word(data, 60)?;
        let fmt = if word(data, 16)? == 0x1401 {
            word(data, 24)?
        } else {
            word(data, 28)?
        };
        (
            word(data, 36)?,
            word(data, 40)?,
            fmt,
            slice(data, pos + 4, word(data, pos)?)?,
        )
    } else {
        return Err("Unrecognized KTX header");
    };
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 16_777_216 {
        return Err("Preview limited to 16 megapixels.");
    }
    let inflated;
    let level = match if v2 { word(data, 44)? } else { 0 } {
        0 => level,
        2 => {
            let mut out = Vec::new();
            let cap = 4 * w * h + 4 * h + 1024;
            zstd::stream::read::Decoder::new(level)
                .map_err(|_| SHORT)?
                .take((cap + 1) as u64)
                .read_to_end(&mut out)
                .map_err(|_| SHORT)?;
            if out.len() > cap {
                return Err(SHORT);
            }
            inflated = out;
            &inflated
        }
        _ => return Err("Unsupported KTX2 supercompression. Export the original to inspect it."),
    };
    // Map VkFormat and OpenGL identifiers onto the same decoders.
    let raw = match (v2, format) {
        (true, 37 | 43) | (false, 0x1908 | 0x8058) => Some((4, false)),
        (true, 44 | 50) | (false, 0x80e1) => Some((4, true)),
        (true, 23 | 29) | (false, 0x1907 | 0x8051) => Some((3, false)),
        (true, 30 | 36) | (false, 0x80e0) => Some((3, true)),
        (true, 9) | (false, 0x1903 | 0x1909) => Some((1, false)),
        _ => None,
    };
    if let Some((channels, bgr)) = raw {
        if !v2 && word(data, 16)? != 0x1401 {
            return Err(FORMAT);
        }
        let stride = if v2 {
            w * channels
        } else {
            (w * channels).next_multiple_of(4)
        };
        let mut out = Vec::with_capacity(4 * w * h);
        for row in 0..h {
            for p in slice(level, row * stride, w * channels)?.chunks_exact(channels) {
                if channels == 1 {
                    out.extend_from_slice(&[p[0], p[0], p[0], 255]);
                } else {
                    out.extend_from_slice(&[
                        p[if bgr { 2 } else { 0 }],
                        p[1],
                        p[if bgr { 0 } else { 2 }],
                        *p.get(3).unwrap_or(&255),
                    ]);
                }
            }
        }
        return Ok((w, h, out));
    }
    let mut pixels = vec![0u32; w * h];
    let fmt = if v2 {
        format
    } else {
        match format {
            0x83f0 | 0x8c4c => 131,
            0x83f1 | 0x8c4d => 133,
            0x83f2 | 0x8c4e => 135,
            0x83f3 | 0x8c4f => 137,
            0x8dbb => 139,
            0x8dbd => 141,
            0x8e8c | 0x8e8d => 145,
            0x8d64 => 1000,
            0x9274 | 0x9275 => 147,
            0x9276 | 0x9277 => 149,
            0x9278 | 0x9279 => 151,
            0x93b0..=0x93bd | 0x93d0..=0x93dd => 157 + 2 * (format & 15),
            _ => return Err(FORMAT),
        }
    };
    type Decoder = fn(&[u8], usize, usize, &mut [u32]) -> Result<()>;
    let (decoder, block): (Decoder, usize) = match fmt {
        131 | 132 => (codecs::decode_bc1, 8),
        133 | 134 => (codecs::decode_bc1a, 8),
        135 | 136 => (codecs::decode_bc2, 16),
        137 | 138 => (codecs::decode_bc3, 16),
        139 => (codecs::decode_bc4, 8),
        141 => (codecs::decode_bc5, 16),
        145 | 146 => (codecs::decode_bc7, 16),
        1000 => (codecs::decode_etc1, 8),
        147 | 148 => (codecs::decode_etc2_rgb, 8),
        149 | 150 => (codecs::decode_etc2_rgba1, 8),
        151 | 152 => (codecs::decode_etc2_rgba8, 16),
        157..=184 => {
            let (bw, bh) = [
                (4, 4),
                (5, 4),
                (5, 5),
                (6, 5),
                (6, 6),
                (8, 5),
                (8, 6),
                (8, 8),
                (10, 5),
                (10, 6),
                (10, 8),
                (10, 10),
                (12, 10),
                (12, 12),
            ][(fmt - 157) / 2];
            let bytes = slice(level, 0, w.div_ceil(bw) * h.div_ceil(bh) * 16)?;
            codecs::decode_astc(bytes, w, h, bw, bh, &mut pixels)?;
            return Ok((w, h, rgba(pixels)));
        }
        _ => return Err(FORMAT),
    };
    decoder(
        slice(level, 0, w.div_ceil(4) * h.div_ceil(4) * block)?,
        w,
        h,
        &mut pixels,
    )?;
    Ok((w, h, rgba(pixels)))
}

fn rgba(pixels: Vec<u32>) -> Vec<u8> {
    pixels
        .into_iter()
        .flat_map(|c| {
            let [b, g, r, a] = c.to_le_bytes();
            [r, g, b, a]
        })
        .collect()
}
pub fn model(bytes: &[u8]) -> Result<(Vec<u8>, String)> {
    let (w, h, pixels) =
        std::panic::catch_unwind(|| decode(bytes)).map_err(|_| "Invalid texture blocks")??;
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels, w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .map_err(|_| "PNG conversion failed")?;
    let x = w as f32 / w.max(h) as f32;
    let y = h as f32 / w.max(h) as f32;
    let mut bin: Vec<u8> = [
        -x, -y, 0., x, -y, 0., x, y, 0., -x, y, 0., 0., 1., 1., 1., 1., 0., 0., 0.,
    ]
    .into_iter()
    .flat_map(f32::to_le_bytes)
    .collect();
    bin.extend([0, 0, 1, 0, 2, 0, 0, 0, 2, 0, 3, 0]);
    let image_offset = bin.len();
    bin.extend_from_slice(&png);
    let gltf = serde_json::json!({
        "asset":{"version":"2.0"},"extensionsUsed":["KHR_materials_unlit"],
        "scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"indices":2,"material":0}]}],
        "materials":[{"doubleSided":true,"alphaMode":"BLEND","extensions":{"KHR_materials_unlit":{}},
            "pbrMetallicRoughness":{"metallicFactor":0,"baseColorTexture":{"index":0}}}],
        "textures":[{"source":0}],"images":[{"bufferView":3,"mimeType":"image/png"}],
        "buffers":[{"byteLength":bin.len()}],
        "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":32},
            {"buffer":0,"byteOffset":80,"byteLength":12},{"buffer":0,"byteOffset":image_offset,"byteLength":png.len()}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[-x,-y,0],"max":[x,y,0]},
            {"bufferView":1,"componentType":5126,"count":4,"type":"VEC2"},
            {"bufferView":2,"componentType":5123,"count":6,"type":"SCALAR"}]
    });
    let mut json = gltf.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((28 + json.len() + bin.len()) as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Ok((
        out,
        format!(
            "{}  //  {w} x {h}",
            if bytes.starts_with(KTX2) {
                "KTX2"
            } else {
                "KTX"
            }
        ),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_and_wraps_texture() {
        let mut b = KTX1.to_vec();
        for x in [
            0x04030201u32,
            0x1401,
            1,
            0x1908,
            0x8058,
            0x1908,
            2,
            1,
            0,
            0,
            1,
            1,
            0,
            8,
        ] {
            b.extend(x.to_le_bytes());
        }
        b.extend([255, 0, 0, 255, 0, 0, 255, 255]);
        assert_eq!(decode(&b).unwrap().2, b[68..]);
        let (glb, _) = model(&b).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        assert_eq!(word(&glb, 8).unwrap(), glb.len());
        let json_len = word(&glb, 12).unwrap();
        let png = &glb[28 + json_len + 92..];
        assert_eq!(
            image::load_from_memory(png).unwrap().to_rgba8().as_raw(),
            &b[68..]
        );
        b.truncate(72);
        assert!(decode(&b).is_err());
        b[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode(&b).is_err());
    }
    #[test]
    fn ktx2_bc1_red() {
        let mut b = KTX2.to_vec();
        for x in [131u32, 1, 4, 4, 0, 0, 1, 1, 0] {
            b.extend(x.to_le_bytes());
        }
        b.resize(80, 0);
        for x in [104u64, 8, 8] {
            b.extend(x.to_le_bytes());
        }
        b.extend([0, 248, 0, 0, 0, 0, 0, 0]);
        let decoded = decode(&b).unwrap().2;
        assert_eq!(decoded.len(), 64);
        assert_eq!(&decoded[..4], &[255, 0, 0, 255]);
    }
}
