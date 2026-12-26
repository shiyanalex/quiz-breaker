# QuizBreaker

Real-time AI quiz solver for your screen or camera on macOS. Built with Rust, [GPUI](https://www.gpui.rs/), and native Apple Vision OCR.\
Inspired by [robbinghood_live](https://github.com/vikvang/robbinghood_live/).

![QuizBreaker Demo](assets/demo.gif)

## Providers (BYOK)

QuizBreaker is **Bring Your Own Key** — no account, no backend, no subscription. Requests go directly from your Mac to your configured providers (with optional HTTP/HTTPS/SOCKS5 proxy support), and API keys are stored locally with `0600` permissions.

| Provider | Supported Models / Notes |
| --- | --- |
| **OpenRouter** | Full live catalog search with a `Free` filter (works out of the box with free models) |
| **Google Gemini** | Gemini 2.5 Flash-Lite, Gemini 2.5 Flash (+ optional Web Search) |
| **Groq** | Llama 3.3 70B, Llama 3.1 8B Instant |
| **Custom (OpenAI-compatible)** | Any `/v1/chat/completions` endpoint — OpenAI, DeepSeek, Ollama, LM Studio (optional API key & vision toggle) |

Enabled models run in parallel so you can compare answers side by side. Optional **Vision mode** sends the captured image directly to vision-capable models.

## Install

Download the latest `arm64` (Apple Silicon) or `x86_64` (Intel) archive from [GitHub Releases](https://github.com/shiyanalex/quiz-breaker/releases), move `QuizBreaker.app` to `/Applications`, and clear macOS quarantine once (releases are ad-hoc signed):

```bash
xattr -cr "/Applications/QuizBreaker.app"
```

Requires macOS 13+. On first launch, grant **Screen Recording** and/or **Camera** access in *System Settings → Privacy & Security* (the app includes direct settings shortcuts if permission is missing).

## Controls

- **Modes:** **Auto** detects new questions while ignoring ticking timers; **Manual** scans on hotkey press (cancels and restarts immediately on re-press).
- **Global hotkey:** Configurable in Settings (`⌘⇧Space`, `⌥Space`, `F6`, `F8`, `⌘⇧X`).
- **OCR:** Local Apple Vision `Fast` (Latin) or `Accurate` (English + Russian).
- **Window:** `Esc` closes Settings, double-press `⌘Q` quits, always-on-top and English / Russian UI toggles in Settings.

## Build from Source

Requires macOS 13+, Xcode Command Line Tools, and Rust.

```bash
# Run locally
cargo run --release -p trivia-app

# Build QuizBreaker.app and release archive in dist/
./scripts/bundle-macos.sh
```

CLI helpers:

```bash
quizbreaker --list-devices
quizbreaker --bench-ocr /path/to/question.png
quizbreaker --solve /path/to/question.png
```

## License

[MIT](LICENSE)
