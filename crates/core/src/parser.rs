use crate::types::{OcrBlock, ParsedQuestion};

const LINE_BUCKET_THRESHOLD: f64 = 0.018;

/// Assembles all recognized OCR blocks into clean top-to-bottom text lines
/// without attempting heuristic option splitting or synthetic A/B/C/D labeling.
pub fn parse_question_from_blocks(blocks: &[OcrBlock]) -> ParsedQuestion {
    let mut non_empty: Vec<&OcrBlock> = blocks
        .iter()
        .filter(|b| !b.text.trim().is_empty())
        .collect();

    if non_empty.is_empty() {
        return ParsedQuestion::default();
    }

    non_empty.sort_by(|a, b| a.y_top.total_cmp(&b.y_top).then_with(|| a.x.total_cmp(&b.x)));

    let mut line_buckets: Vec<(f64, Vec<&OcrBlock>)> = Vec::new();
    for block in non_empty {
        if let Some((anchor_y, bucket)) = line_buckets.last_mut() {
            if (block.y_top - *anchor_y).abs() <= LINE_BUCKET_THRESHOLD {
                bucket.push(block);
                continue;
            }
        }
        line_buckets.push((block.y_top, vec![block]));
    }

    let mut lines: Vec<String> = Vec::with_capacity(line_buckets.len());
    for (_, mut bucket) in line_buckets {
        bucket.sort_by(|a, b| a.x.total_cmp(&b.x));
        let joined = bucket
            .iter()
            .map(|b| b.text.trim())
            .filter(|t| !is_noise_token(t))
            .collect::<Vec<_>>()
            .join(" ");
        let trimmed = joined.trim();
        if !trimmed.is_empty() {
            lines.push(trimmed.to_string());
        }
    }

    let raw_text = lines.join("\n");

    ParsedQuestion {
        question: raw_text.clone(),
        raw_text,
        options: Vec::new(),
        blocks: blocks.to_vec(),
    }
}

fn is_noise_token(token: &str) -> bool {
    let t = token.trim();
    if t.is_empty() {
        return true;
    }
    if t.chars().count() == 1 && !t.chars().all(|c| c.is_alphanumeric()) {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blk(text: &str, x: f64, y_top: f64) -> OcrBlock {
        OcrBlock {
            text: text.to_string(),
            x,
            y_top,
            width: 0.4,
            height: 0.04,
            confidence: 0.99,
        }
    }

    #[test]
    fn assembles_all_blocks_top_to_bottom_without_splitting_options() {
        let blocks = vec![
            blk("Какая столица", 0.1, 0.10),
            blk("Франции?", 0.45, 0.105),
            blk("•", 0.05, 0.25),
            blk("Берлин", 0.1, 0.25),
            blk("Париж", 0.5, 0.25),
            blk("Мадрид", 0.1, 0.35),
            blk("Рим", 0.5, 0.35),
        ];

        let parsed = parse_question_from_blocks(&blocks);
        assert_eq!(
            parsed.raw_text,
            "Какая столица Франции?\nБерлин Париж\nМадрид Рим"
        );
        assert_eq!(parsed.question, parsed.raw_text);
        assert!(parsed.options.is_empty());
    }

    #[test]
    fn empty_blocks_produce_empty_question() {
        let parsed = parse_question_from_blocks(&[]);
        assert!(parsed.is_empty());
        assert!(parsed.options.is_empty());
    }
}
