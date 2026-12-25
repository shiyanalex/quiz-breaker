use trivia_core::ParsedQuestion;

pub fn system_prompt() -> &'static str {
    "You are an ultra-fast, accurate trivia answer engine. \
You receive raw OCR text captured from a trivia screen (and optionally a screenshot image; it contains the question, possibly answer options, and minor UI noise). \
Ignore UI noise (timers, viewer counts, buttons) and determine the single correct answer.\n\
Follow the output format strictly:\n\
- Output ONLY ONE line with the single correct answer. ZERO comments, ZERO explanations, ZERO proof, ZERO markdown, ZERO prefixes like \"Answer:\" or \"Ответ:\".\n\
- If answer options are labeled with letters or numbers (A/B/C/D or 1/2/3/4), output ONLY that letter/number and at most 2-3 key words (or just the letter/number if the option is long).\n\
- If options are unlabeled or long sentences, output ONLY the concise answer (1-4 words) or the beginning of the correct option sentence (first 3-5 words)."
}

pub fn user_prompt(parsed: &ParsedQuestion, search_context: Option<&str>, has_image: bool) -> String {
    let mut out = String::new();

    if let Some(ctx) = search_context {
        if !ctx.trim().is_empty() {
            out.push_str("Web search snippets (use latest facts):\n");
            out.push_str(ctx.trim());
            out.push_str("\n\n");
        }
    }

    let raw = if !parsed.raw_text.trim().is_empty() {
        parsed.raw_text.trim()
    } else {
        parsed.question.trim()
    };

    if has_image {
        if raw.is_empty() {
            out.push_str(
                "No OCR text was detected. Inspect the attached screenshot image from the trivia screen.\n\n\
Respond with ONLY the single short correct answer on one line. No comments or explanations.",
            );
        } else {
            out.push_str(
                "An image of the trivia screen is attached. Use visual details from the image together with the OCR text below.\n\n\
Screen OCR text:\n",
            );
            out.push_str(raw);
            out.push_str(
                "\n\nRespond with ONLY the single short correct answer on one line. No comments or explanations.",
            );
        }
    } else {
        out.push_str("Screen OCR text:\n");
        out.push_str(raw);
        out.push_str(
            "\n\nRespond with ONLY the single short correct answer on one line. No comments or explanations.",
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_prompt_formats_text_only() {
        let parsed = ParsedQuestion {
            raw_text: "Capital of France?".to_string(),
            ..Default::default()
        };
        let p = user_prompt(&parsed, None, false);
        assert_eq!(
            p,
            "Screen OCR text:\nCapital of France?\n\nRespond with ONLY the single short correct answer on one line. No comments or explanations."
        );
    }

    #[test]
    fn user_prompt_formats_image_with_text() {
        let parsed = ParsedQuestion {
            raw_text: "Which flag is this?".to_string(),
            ..Default::default()
        };
        let p = user_prompt(&parsed, None, true);
        assert!(p.contains("An image of the trivia screen is attached."));
        assert!(p.contains("Screen OCR text:\nWhich flag is this?"));
    }

    #[test]
    fn user_prompt_formats_image_only_when_ocr_empty() {
        let parsed = ParsedQuestion::default();
        let p = user_prompt(&parsed, None, true);
        assert!(p.contains("No OCR text was detected."));
        assert!(p.contains("Inspect the attached screenshot image"));
    }
}
