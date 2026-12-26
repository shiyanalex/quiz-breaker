# QuizBreaker

Quiz/Trivia solver built with Rust, GPUI, and native Apple Vision OCR.\
Inspired by [robbinghood_live](https://github.com/vikvang/robbinghood_live/).

![QuizBreaker Demo](assets/demo.gif)

## Features

- **Native macOS capture (60 FPS):** Screen region via `ScreenCaptureKit` or webcam via `AVFoundation`, with instant frame reuse on scan.
- **Local Apple Vision OCR:** `VNRecognizeTextRequest` with `Fast` (Latin) and `Accurate` (English + Russian) modes. Empty OCR skips API calls.
- **Manual & timer-proof Auto modes:** Global hotkey with instant cancel/rescan, plus a `32×18` cell-diff Auto detector that ignores ticking countdown timers.
- **Multi-provider streaming:** OpenRouter (with `fzf`-style catalog search, checkboxes, and `Free` filter), Google Gemini, Groq, and Custom OpenAI-compatible endpoints (OpenAI, DeepSeek, Ollama, LM Studio).
- **Compact dark UI:** English / Russian interface, always-on-top toggle, built-in HTTP/SOCKS5 proxy, and auto-saved settings.

## Download

Grab the latest `arm64` (Apple Silicon) or `x86_64` (Intel) archive from [GitHub Releases](https://github.com/shiyanalex/quiz-breaker/releases).

Because releases are ad-hoc signed, clear the quarantine attribute once before the first launch:

```bash
xattr -cr "/Applications/QuizBreaker.app"
```

## Build from Source

Requires macOS 13+, Xcode Command Line Tools, and Rust.

```bash
# Run in release mode
cargo run --release -p trivia-app

# Build QuizBreaker.app and release archive in dist/
./scripts/bundle-macos.sh
```

### CLI

```bash
quizbreaker --list-devices
quizbreaker --bench-ocr /path/to/question.png
quizbreaker --solve /path/to/question.png
```

## Permissions & Shortcuts

- Grant **Screen Recording** and **Camera** access under *System Settings → Privacy & Security* (the app includes direct shortcut buttons when denied).
- Global trigger hotkey is configurable in Settings (`⌘⇧Space`, `⌥Space`, `F6`, `F8`, `⌘⇧X`).
- `Esc` closes Settings; double-press `⌘Q` quits.

## License

[MIT](LICENSE)
