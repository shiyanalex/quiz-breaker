use anyhow::{Context, Result};
use image::RgbaImage;
use std::time::Instant;
use trivia_core::{OcrMode, ParsedQuestion};

#[derive(Debug, Clone)]
pub struct OcrResult {
    pub parsed: ParsedQuestion,
    pub elapsed_ms: u64,
}

#[cfg(target_os = "macos")]
pub fn recognize_rgba(img: &RgbaImage, mode: OcrMode, languages: &[String]) -> Result<OcrResult> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::{ColorType, ImageEncoder};
    use objc2::AnyThread;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
    use objc2_vision::{
        VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
    };
    use trivia_core::OcrBlock;

    let started = Instant::now();

    let mut png_bytes = Vec::with_capacity((img.width() * img.height()) as usize);
    let encoder = PngEncoder::new_with_quality(
        &mut png_bytes,
        CompressionType::Fast,
        FilterType::NoFilter,
    );
    encoder
        .write_image(
            img.as_raw(),
            img.width(),
            img.height(),
            ColorType::Rgba8.into(),
        )
        .context("failed to encode crop image to PNG for Apple Vision")?;

    let blocks = unsafe {
        let ns_data = NSData::with_bytes(&png_bytes);
        let request = VNRecognizeTextRequest::new();

        let level = match mode {
            OcrMode::Fast => VNRequestTextRecognitionLevel::Fast,
            OcrMode::Accurate => VNRequestTextRecognitionLevel::Accurate,
        };
        request.setRecognitionLevel(level);
        request.setUsesLanguageCorrection(true);
        request.setAutomaticallyDetectsLanguage(true);

        if !languages.is_empty() {
            let lang_strings: Vec<_> = languages
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map(NSString::from_str)
                .collect();
            if !lang_strings.is_empty() {
                let ns_langs = NSArray::from_retained_slice(&lang_strings);
                request.setRecognitionLanguages(&ns_langs);
            }
        }

        let base_request: &VNRequest = &request;
        let requests = NSArray::from_slice(&[base_request]);
        let options = NSDictionary::new();

        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &ns_data,
            &options,
        );
        handler
            .performRequests_error(&requests)
            .map_err(|err| anyhow::anyhow!("Apple Vision OCR failed: {}", err))?;

        let mut out = Vec::new();
        if let Some(results) = request.results() {
            for obs in results.iter() {
                let candidates = obs.topCandidates(1);
                if let Some(top) = candidates.firstObject() {
                    let text = top.string().to_string();
                    let confidence = top.confidence();
                    let bbox = obs.boundingBox();
                    // Vision origin is bottom-left normalized [0..1]; flip to top-left.
                    let y_top = (1.0 - (bbox.origin.y + bbox.size.height)).clamp(0.0, 1.0);
                    out.push(OcrBlock {
                        text,
                        x: bbox.origin.x.clamp(0.0, 1.0),
                        y_top,
                        width: bbox.size.width.clamp(0.0, 1.0),
                        height: bbox.size.height.clamp(0.0, 1.0),
                        confidence,
                    });
                }
            }
        }
        out
    };

    let parsed = trivia_core::parse_question_from_blocks(&blocks);
    let elapsed_ms = started.elapsed().as_millis() as u64;

    Ok(OcrResult { parsed, elapsed_ms })
}

#[cfg(not(target_os = "macos"))]
pub fn recognize_rgba(
    _img: &RgbaImage,
    _mode: OcrMode,
    _languages: &[String],
) -> Result<OcrResult> {
    anyhow::bail!("Apple Vision OCR is only supported on macOS")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn apple_vision_runs_on_blank_image_without_error() {
        let img = RgbaImage::from_pixel(320, 120, Rgba([255, 255, 255, 255]));
        let langs = vec!["ru-RU".to_string(), "en-US".to_string()];
        let res = recognize_rgba(&img, OcrMode::Fast, &langs).expect("Vision Fast failed");
        assert!(res.parsed.blocks.is_empty());

        let res_acc =
            recognize_rgba(&img, OcrMode::Accurate, &langs).expect("Vision Accurate failed");
        assert!(res_acc.parsed.blocks.is_empty());
    }
}
