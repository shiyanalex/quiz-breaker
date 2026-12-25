use trivia_core::{ModelSlot, UiLanguage};

pub struct Strings {
    // Menu
    pub quit_menu: &'static str,

    // Common
    pub on: &'static str,
    pub off: &'static str,
    pub camera_default: &'static str,

    // Main view header & banners
    pub source_screen: &'static str,
    pub source_camera: &'static str,
    pub pick_region: &'static str,
    pub switch_camera: &'static str,
    pub missing_keys_banner: &'static str,
    pub configure: &'static str,
    pub no_region_selected: &'static str,
    pub send_photo_to_ai: &'static str,
    pub error_short: &'static str,
    pub screen_capture_off: &'static str,
    pub camera_off: &'static str,
    pub pick_region_hint: &'static str,
    pub waiting_camera_frame: &'static str,
    pub mode_manual: &'static str,
    pub mode_auto: &'static str,
    pub scan: &'static str,
    pub rescan: &'static str,

    // Consensus & model cards
    pub waiting_dots: &'static str,
    pub raw_ocr_title: &'static str,
    pub quit_toast: &'static str,

    // Status lines
    pub no_cameras_found: &'static str,
    pub capture_disabled_hint: &'static str,
    pub select_region_first: &'static str,
    pub capturing_screen: &'static str,
    pub no_camera_frame_wait: &'static str,
    pub ocr_running: &'static str,
    pub ocr_ready_no_key: &'static str,
    pub no_active_models: &'static str,

    // Settings view
    pub settings_title: &'static str,
    pub back: &'static str,
    pub section_hotkey: &'static str,
    pub section_providers: &'static str,
    pub provider_custom: &'static str,
    pub base_url_label: &'static str,
    pub model_id_label: &'static str,
    pub api_key_optional_label: &'static str,
    pub custom_vision_label: &'static str,
    pub custom_url_placeholder: &'static str,
    pub custom_model_placeholder: &'static str,
    pub section_models: &'static str,
    pub test_all: &'static str,
    pub testing_all: &'static str,
    pub vision_badge: &'static str,
    pub reasoning_badge: &'static str,
    pub free_badge: &'static str,
    pub search_or_placeholder: &'static str,
    pub models_empty_pool: &'static str,
    pub catalog_loading: &'static str,
    pub catalog_no_matches: &'static str,
    pub models_none_selected: &'static str,
    pub models_no_vision_selected: &'static str,
    pub models_hint_multi: &'static str,
    pub key_set: &'static str,
    pub api_key_label: &'static str,
    pub ocr_fast: &'static str,
    pub ocr_accurate: &'static str,
    pub ocr_fast_short: &'static str,
    pub ocr_accurate_short: &'static str,
    pub no_ocr_text_yet: &'static str,
    pub enter_provider_key_first: &'static str,
    pub section_other: &'static str,
    pub language_label: &'static str,
    pub lang_ru: &'static str,
    pub lang_en: &'static str,
    pub always_on_top: &'static str,
    pub proxy_label: &'static str,
    pub proxy_placeholder: &'static str,
    pub proxy_invalid: &'static str,
    pub auto_saved_hint: &'static str,
    pub open_macos_settings: &'static str,
    pub reselect_region: &'static str,
    pub err_screen_permission: &'static str,
    pub err_camera_permission: &'static str,
    pub err_camera_pending: &'static str,
    pub err_camera_not_found: &'static str,
    pub err_monitor_disconnected: &'static str,
    pub saved: &'static str,
}

const RU: Strings = Strings {
    quit_menu: "Выйти (⌘Q ×2)",

    on: "Вкл",
    off: "Выкл",
    camera_default: "Камера",

    source_screen: "Экран",
    source_camera: "Камера",
    pick_region: "Выбрать зону",
    switch_camera: "Сменить",
    missing_keys_banner: "Настройте API-ключ провайдера (OpenRouter, Gemini, Groq или Custom)",
    configure: "Настроить",
    no_region_selected: "Зона не выбрана",
    send_photo_to_ai: "Отправлять фото в ИИ",
    error_short: "Ошибка",
    screen_capture_off: "Захват экрана выключен",
    camera_off: "Камера выключена",
    pick_region_hint: "Нажмите «Выбрать зону», чтобы выделить вопрос на экране",
    waiting_camera_frame: "Ожидание кадра с камеры...",
    mode_manual: "Вручную",
    mode_auto: "Авто",
    scan: "Сканировать",
    rescan: "Заново",

    waiting_dots: "Ожидание…",
    raw_ocr_title: "Текст с экрана (OCR)",
    quit_toast: "Нажмите ⌘Q ещё раз для выхода",

    no_cameras_found: "Камеры не найдены (проверьте разрешение macOS)",
    capture_disabled_hint: "Захват выключен — включите переключатель над превью",
    select_region_first: "Сначала нажмите «Выбрать зону»",
    capturing_screen: "Захват экрана...",
    no_camera_frame_wait: "Нет кадра с камеры — подождите секунду",
    ocr_running: "OCR (Apple Vision)...",
    ocr_ready_no_key: "OCR готов, но нет API-ключа — откройте Настройки",
    no_active_models: "Нет активных моделей — откройте Настройки",

    settings_title: "Настройки",
    back: "Назад",
    section_hotkey: "Клавиша запуска",
    section_providers: "Подключения",
    provider_custom: "Свой API",
    base_url_label: "Base URL",
    model_id_label: "Модель",
    api_key_optional_label: "Ключ (опц.)",
    custom_vision_label: "Поддержка фото (Vision)",
    custom_url_placeholder: "https://api.openai.com/v1 или http://127.0.0.1:11434/v1",
    custom_model_placeholder: "gpt-4.1-mini или qwen2.5:14b",
    section_models: "Модели",
    test_all: "Тест",
    testing_all: "Тест…",
    vision_badge: "Фото",
    reasoning_badge: "Reasoning",
    free_badge: "Free",
    search_or_placeholder: "Поиск моделей OpenRouter (fzf): gem fl, gpt 4.1, free...",
    models_empty_pool: "Список пуст — выберите модели в поиске ниже",
    catalog_loading: "Загрузка каталога OpenRouter...",
    catalog_no_matches: "Модели не найдены",
    models_none_selected: "Выберите хотя бы 1 модель",
    models_no_vision_selected: "Нет включённых моделей с поддержкой фото",
    models_hint_multi: "Кнопка «Тест» проверяет доступность и помечает медленные Reasoning-модели",
    key_set: "Ключ задан",
    api_key_label: "API-ключ",
    ocr_fast: "Быстрый — только латиница",
    ocr_accurate: "Точный — русский и английский",
    ocr_fast_short: "Быстрый",
    ocr_accurate_short: "Точный",
    no_ocr_text_yet: "Текст ещё не распознан",
    enter_provider_key_first: "Сначала настройте хотя бы один провайдер",
    section_other: "Другие",
    language_label: "Язык",
    lang_ru: "Русский",
    lang_en: "English",
    always_on_top: "Поверх всех окон",
    proxy_label: "Прокси",
    proxy_placeholder: "http://127.0.0.1:2080",
    proxy_invalid: "Неверный адрес прокси (пример: http://127.0.0.1:2080)",
    auto_saved_hint: "Настройки сохраняются автоматически • ключ хранится локально (0600)",
    open_macos_settings: "Открыть настройки macOS",
    reselect_region: "Выбрать зону заново",
    err_screen_permission: "Нет доступа к записи экрана. Включите разрешение в Системных настройках и перезапустите приложение.",
    err_camera_permission: "Нет доступа к камере. Включите разрешение в Системных настройках и перезапустите приложение.",
    err_camera_pending: "Подтвердите доступ к камере в системном окне macOS...",
    err_camera_not_found: "Камера не найдена. Подключите камеру или переключитесь на «Экран».",
    err_monitor_disconnected: "Монитор с выбранной зоной отключён. Выберите область заново.",
    saved: "Сохранено",
};

const EN: Strings = Strings {
    quit_menu: "Quit (⌘Q ×2)",

    on: "On",
    off: "Off",
    camera_default: "Camera",

    source_screen: "Screen",
    source_camera: "Camera",
    pick_region: "Select region",
    switch_camera: "Switch",
    missing_keys_banner: "Configure a provider API key (OpenRouter, Gemini, Groq, or Custom)",
    configure: "Configure",
    no_region_selected: "No region selected",
    send_photo_to_ai: "Send photo to AI",
    error_short: "Error",
    screen_capture_off: "Screen capture is off",
    camera_off: "Camera is off",
    pick_region_hint: "Click \"Select region\" to pick the question area",
    waiting_camera_frame: "Waiting for camera frame...",
    mode_manual: "Manual",
    mode_auto: "Auto",
    scan: "Scan",
    rescan: "Rescan",

    waiting_dots: "Waiting…",
    raw_ocr_title: "Screen text (OCR)",
    quit_toast: "Press ⌘Q again to quit",

    no_cameras_found: "No cameras found (check macOS permission)",
    capture_disabled_hint: "Capture is off — turn on the switch above preview",
    select_region_first: "Click \"Select region\" first",
    capturing_screen: "Capturing screen...",
    no_camera_frame_wait: "No camera frame yet — wait a second",
    ocr_running: "OCR (Apple Vision)...",
    ocr_ready_no_key: "OCR done, no API key — open Settings",
    no_active_models: "No active models — open Settings",

    settings_title: "Settings",
    back: "Back",
    section_hotkey: "Trigger hotkey",
    section_providers: "Providers",
    provider_custom: "Custom",
    base_url_label: "Base URL",
    model_id_label: "Model",
    api_key_optional_label: "Key (opt.)",
    custom_vision_label: "Supports images (Vision)",
    custom_url_placeholder: "https://api.openai.com/v1 or http://127.0.0.1:11434/v1",
    custom_model_placeholder: "gpt-4.1-mini or qwen2.5:14b",
    section_models: "Models",
    test_all: "Test",
    testing_all: "Testing…",
    vision_badge: "Vision",
    reasoning_badge: "Reasoning",
    free_badge: "Free",
    search_or_placeholder: "Search OpenRouter (fzf): gem fl, gpt 4.1, free...",
    models_empty_pool: "No models in list — pick from search below",
    catalog_loading: "Loading OpenRouter catalog...",
    catalog_no_matches: "No matching models",
    models_none_selected: "Select at least 1 model",
    models_no_vision_selected: "No enabled models support photos",
    models_hint_multi: "\"Test\" checks availability and marks slow Reasoning models",
    key_set: "Key set",
    api_key_label: "API key",
    ocr_fast: "Fast — Latin only",
    ocr_accurate: "Accurate — Russian & English",
    ocr_fast_short: "Fast",
    ocr_accurate_short: "Accurate",
    no_ocr_text_yet: "No OCR text yet",
    enter_provider_key_first: "Configure at least one provider first",
    section_other: "Other",
    language_label: "Language",
    lang_ru: "Русский",
    lang_en: "English",
    always_on_top: "Always on top",
    proxy_label: "Proxy",
    proxy_placeholder: "http://127.0.0.1:2080",
    proxy_invalid: "Invalid proxy URL (e.g. http://127.0.0.1:2080)",
    auto_saved_hint: "Changes save automatically • key stored locally (0600)",
    open_macos_settings: "Open System Settings",
    reselect_region: "Select region again",
    err_screen_permission: "Screen Recording permission is required. Enable it in System Settings and restart the app.",
    err_camera_permission: "Camera permission is required. Enable it in System Settings and restart the app.",
    err_camera_pending: "Allow camera access in the macOS prompt...",
    err_camera_not_found: "No camera found. Connect a camera or switch to Screen.",
    err_monitor_disconnected: "The monitor for the selected region was disconnected. Select a new region.",
    saved: "Saved",
};

pub fn strings(lang: UiLanguage) -> &'static Strings {
    match lang {
        UiLanguage::Ru => &RU,
        UiLanguage::En => &EN,
    }
}

pub fn region_pill(lang: UiLanguage, width: u32, height: u32) -> String {
    match lang {
        UiLanguage::Ru => format!("Зона {width}×{height}"),
        UiLanguage::En => format!("Region {width}×{height}"),
    }
}

pub fn region_selected(lang: UiLanguage, width: u32, height: u32, x: u32, y: u32) -> String {
    match lang {
        UiLanguage::Ru => format!("Зона выбрана: {width}×{height} @ ({x}, {y})"),
        UiLanguage::En => format!("Region selected: {width}×{height} @ ({x}, {y})"),
    }
}

pub fn camera_selected(lang: UiLanguage, name: &str) -> String {
    match lang {
        UiLanguage::Ru => format!("Камера: {name}"),
        UiLanguage::En => format!("Camera: {name}"),
    }
}

pub fn scan_with_hotkey(lang: UiLanguage, hotkey: &str) -> String {
    format!("{}  {hotkey}", strings(lang).scan)
}

pub fn rescan_with_hotkey(lang: UiLanguage, hotkey: &str) -> String {
    format!("{}  {hotkey}", strings(lang).rescan)
}

pub fn ocr_empty_text(lang: UiLanguage, ocr_ms: u64) -> String {
    match lang {
        UiLanguage::Ru => format!("OCR {ocr_ms} ms — текст не распознан"),
        UiLanguage::En => format!("OCR {ocr_ms} ms — no text detected"),
    }
}

pub fn capture_issue_message(lang: UiLanguage, issue: &trivia_capture::CaptureIssue) -> String {
    let t = strings(lang);
    match issue {
        trivia_capture::CaptureIssue::ScreenPermissionDenied => t.err_screen_permission.to_string(),
        trivia_capture::CaptureIssue::CameraPermissionDenied => t.err_camera_permission.to_string(),
        trivia_capture::CaptureIssue::CameraPermissionPending => t.err_camera_pending.to_string(),
        trivia_capture::CaptureIssue::CameraNotFound => t.err_camera_not_found.to_string(),
        trivia_capture::CaptureIssue::MonitorDisconnected => t.err_monitor_disconnected.to_string(),
        trivia_capture::CaptureIssue::Other(msg) => msg.clone(),
    }
}

pub fn ocr_querying(lang: UiLanguage, ocr_ms: u64, with_photo: bool) -> String {
    match (lang, with_photo) {
        (UiLanguage::Ru, true) => format!("OCR {ocr_ms} ms + фото → опрос моделей..."),
        (UiLanguage::Ru, false) => format!("OCR {ocr_ms} ms → опрос моделей..."),
        (UiLanguage::En, true) => format!("OCR {ocr_ms} ms + photo → querying models..."),
        (UiLanguage::En, false) => format!("OCR {ocr_ms} ms → querying models..."),
    }
}

pub fn done_summary(lang: UiLanguage, ocr_ms: u64, ai_ms: u64) -> String {
    match lang {
        UiLanguage::Ru => format!("Готово: OCR {ocr_ms} ms • ИИ {ai_ms} ms"),
        UiLanguage::En => format!("Done: OCR {ocr_ms} ms • AI {ai_ms} ms"),
    }
}

pub fn timing_full(lang: UiLanguage, ocr_ms: u64, ai_ms: u64) -> String {
    let total_ms = ocr_ms.saturating_add(ai_ms);
    match lang {
        UiLanguage::Ru => format!("OCR {ocr_ms} ms • ИИ {ai_ms} ms • всего {total_ms} ms"),
        UiLanguage::En => format!("OCR {ocr_ms} ms • AI {ai_ms} ms • total {total_ms} ms"),
    }
}

pub fn timing_streaming(lang: UiLanguage, ocr_ms: u64, first_ms: u64) -> String {
    match lang {
        UiLanguage::Ru => format!("OCR {ocr_ms} ms • 1-й ответ {first_ms} ms"),
        UiLanguage::En => format!("OCR {ocr_ms} ms • 1st {first_ms} ms"),
    }
}

pub fn hotkey_updated(lang: UiLanguage, display: &str) -> String {
    match lang {
        UiLanguage::Ru => format!("Клавиша запуска обновлена: {display}"),
        UiLanguage::En => format!("Trigger hotkey updated: {display}"),
    }
}

pub fn hotkey_error(lang: UiLanguage, err: &crate::hotkey::HotkeyError) -> String {
    use crate::hotkey::HotkeyError;
    match (lang, err) {
        (UiLanguage::Ru, HotkeyError::MultipleKeys(spec)) => {
            format!("В комбинации указано больше одной клавиши: {spec}")
        }
        (UiLanguage::Ru, HotkeyError::MissingKey(spec)) => {
            format!("Клавиша не распознана в «{spec}»")
        }
        (UiLanguage::Ru, HotkeyError::UnsupportedKey(key)) => {
            format!("Неподдерживаемая клавиша: {key}")
        }
        (UiLanguage::Ru, HotkeyError::ManagerUnavailable) => {
            "Менеджер глобальных клавиш недоступен".to_string()
        }
        (UiLanguage::Ru, HotkeyError::RegisterFailed { spec, reason }) => {
            format!("Не удалось зарегистрировать {spec}: {reason}")
        }
        (UiLanguage::En, _) => err.to_string(),
    }
}

pub fn save_error(lang: UiLanguage, err: &dyn std::fmt::Display) -> String {
    match lang {
        UiLanguage::Ru => format!("Ошибка сохранения: {err:#}"),
        UiLanguage::En => format!("Save error: {err:#}"),
    }
}

pub fn ocr_error(lang: UiLanguage, err: &dyn std::fmt::Display) -> String {
    match lang {
        UiLanguage::Ru => format!("Ошибка OCR: {err:#}"),
        UiLanguage::En => format!("OCR error: {err:#}"),
    }
}

pub fn active_models_summary(lang: UiLanguage, slots: &[ModelSlot]) -> String {
    if slots.is_empty() {
        return strings(lang).no_active_models.to_string();
    }
    match lang {
        UiLanguage::Ru => format!("Готово к запросу • моделей: {}", slots.len()),
        UiLanguage::En => format!("Ready • active models: {}", slots.len()),
    }
}

pub fn models_selected_badge(enabled: usize, total: usize) -> String {
    format!("{enabled}/{total}")
}

pub fn catalog_refreshed(lang: UiLanguage, total: usize, free_count: usize) -> String {
    match lang {
        UiLanguage::Ru => format!("Каталог обновлён: {total} моделей ({free_count} бесплатных)"),
        UiLanguage::En => format!("Catalog updated: {total} models ({free_count} free)"),
    }
}

pub fn models_refresh_error(lang: UiLanguage, err: &dyn std::fmt::Display) -> String {
    match lang {
        UiLanguage::Ru => format!("Ошибка обновления списка: {err:#}"),
        UiLanguage::En => format!("Failed to refresh models: {err:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ru_and_en_strings_are_non_empty_and_localized() {
        let ru = strings(UiLanguage::Ru);
        let en = strings(UiLanguage::En);

        assert!(!ru.section_other.is_empty());
        assert!(!en.section_other.is_empty());
        assert_ne!(ru.section_other, en.section_other);
        assert_ne!(ru.send_photo_to_ai, en.send_photo_to_ai);
        assert_ne!(ru.error_short, en.error_short);
        assert_ne!(ru.section_models, en.section_models);
        assert_ne!(ru.vision_badge, en.vision_badge);
        assert_ne!(ru.models_no_vision_selected, en.models_no_vision_selected);
        assert_ne!(ru.ocr_fast_short, en.ocr_fast_short);
        assert_ne!(ru.ocr_accurate_short, en.ocr_accurate_short);
        assert_ne!(ru.no_ocr_text_yet, en.no_ocr_text_yet);
        assert_ne!(ru.section_providers, en.section_providers);
        assert_ne!(ru.provider_custom, en.provider_custom);
        assert_ne!(ru.test_all, en.test_all);
        assert_ne!(ru.enter_provider_key_first, en.enter_provider_key_first);
        assert_ne!(ru.search_or_placeholder, en.search_or_placeholder);
        assert_ne!(ru.models_empty_pool, en.models_empty_pool);
        assert_ne!(ru.catalog_loading, en.catalog_loading);
        assert_ne!(ru.catalog_no_matches, en.catalog_no_matches);
        assert_ne!(ru.always_on_top, en.always_on_top);
        assert_ne!(ru.mode_manual, en.mode_manual);
        assert_ne!(ru.mode_auto, en.mode_auto);
        assert_ne!(ru.rescan, en.rescan);
        assert_ne!(ru.proxy_label, en.proxy_label);
        assert_ne!(ru.proxy_invalid, en.proxy_invalid);
        assert_ne!(ru.auto_saved_hint, en.auto_saved_hint);
        assert_ne!(ru.open_macos_settings, en.open_macos_settings);
        assert_ne!(ru.reselect_region, en.reselect_region);
        assert_ne!(ru.err_screen_permission, en.err_screen_permission);
        assert_ne!(ru.err_camera_permission, en.err_camera_permission);
        assert_ne!(ru.err_monitor_disconnected, en.err_monitor_disconnected);
        assert_ne!(ru.settings_title, en.settings_title);
        assert_ne!(ru.quit_menu, en.quit_menu);
        assert_eq!(ru.lang_ru, "Русский");
        assert_eq!(en.lang_en, "English");
    }

    #[test]
    fn formatting_helpers_include_photo_flag_and_timings() {
        assert!(ocr_querying(UiLanguage::Ru, 120, true).contains("фото"));
        assert!(!ocr_querying(UiLanguage::Ru, 120, false).contains("фото"));
        assert!(ocr_querying(UiLanguage::En, 120, true).contains("photo"));
        assert!(!ocr_querying(UiLanguage::En, 120, false).contains("photo"));
        assert_eq!(rescan_with_hotkey(UiLanguage::En, "⌥Space"), "Rescan  ⌥Space");
        assert_eq!(rescan_with_hotkey(UiLanguage::Ru, "⌥Space"), "Заново  ⌥Space");
        assert_eq!(
            ocr_empty_text(UiLanguage::Ru, 180),
            "OCR 180 ms — текст не распознан"
        );
        assert_eq!(
            ocr_empty_text(UiLanguage::En, 180),
            "OCR 180 ms — no text detected"
        );
        assert_eq!(
            capture_issue_message(
                UiLanguage::En,
                &trivia_capture::CaptureIssue::ScreenPermissionDenied
            ),
            strings(UiLanguage::En).err_screen_permission
        );
        assert_eq!(
            timing_full(UiLanguage::En, 420, 702),
            "OCR 420 ms • AI 702 ms • total 1122 ms"
        );
        assert_eq!(
            timing_full(UiLanguage::Ru, 420, 702),
            "OCR 420 ms • ИИ 702 ms • всего 1122 ms"
        );
        assert_eq!(
            timing_streaming(UiLanguage::En, 420, 590),
            "OCR 420 ms • 1st 590 ms"
        );
        assert_eq!(
            timing_streaming(UiLanguage::Ru, 420, 590),
            "OCR 420 ms • 1-й ответ 590 ms"
        );
        assert_eq!(models_selected_badge(2, 10), "2/10");
        assert!(catalog_refreshed(UiLanguage::Ru, 490, 12).contains("490"));
        assert!(catalog_refreshed(UiLanguage::En, 490, 12).contains("12 free"));
        assert!(models_refresh_error(UiLanguage::En, &"timeout").contains("timeout"));
    }
}
