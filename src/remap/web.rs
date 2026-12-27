use super::{clipboard, executor::open_url};
use super::{
    executor::{chord_inputs, send},
    RemapUiEvent, Shared,
};
use crate::types::{AiEndpointConfig, AiPromptAction, HttpMethod};
use crate::types::{AiExecutionMode, AiOutputMode, AiProvider, AiScreenshotMode};
use std::time::Duration;
use std::{ffi::c_void, ptr};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Data::Json::{JsonObject, JsonValue},
    Foundation::Uri,
    Win32::Networking::WinHttp::*,
};
use windows::{
    Security::Cryptography::CryptographicBuffer as Buffer,
    Win32::{
        Foundation::{LocalFree, HLOCAL, HWND},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
        UI::{
            Input::KeyboardAndMouse::VK_RETURN,
            WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowTextW},
        },
    },
};

fn wipe<T: Default>(values: &mut [T]) {
    for value in values {
        unsafe { ptr::write_volatile(value, T::default()) }
    }
}
struct Secret(String);
impl Drop for Secret {
    fn drop(&mut self) {
        // Replacing every byte with NUL preserves UTF-8.
        wipe(unsafe { self.0.as_bytes_mut() });
    }
}
#[derive(Default)]
struct Blob(CRYPT_INTEGER_BLOB);
impl Blob {
    fn bytes(&self) -> &[u8] {
        if self.0.pbData.is_null() {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }
    }
}
impl Drop for Blob {
    fn drop(&mut self) {
        unsafe {
            if !self.0.pbData.is_null() {
                wipe(std::slice::from_raw_parts_mut(
                    self.0.pbData,
                    self.0.cbData as usize,
                ));
                let _ = LocalFree(HLOCAL(self.0.pbData.cast()));
            }
        }
    }
}
fn base64(data: &[u8]) -> windows::core::Result<String> {
    Ok(Buffer::EncodeToBase64String(&Buffer::CreateFromByteArray(data)?)?.to_string())
}
pub fn protect_owned_key(plain: String) -> Result<String, String> {
    let key = Secret(plain);
    protect_api_key(key.0.trim())
}
pub fn protect_api_key(plain: &str) -> Result<String, String> {
    if plain.is_empty() || plain.chars().any(char::is_control) {
        return Err("Enter a nonempty, single-line API key".into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len().try_into().map_err(|_| "Key too long")?,
        pbData: plain.as_ptr().cast_mut(),
    };
    let mut output = Blob::default();
    unsafe {
        CryptProtectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output.0,
        )
    }
    .map_err(|_| "Windows could not protect the key")?;
    base64(output.bytes()).map_err(|_| "Could not encode protected key".into())
}
pub fn unprotect_api_key(protected: &str) -> Result<String, String> {
    let mut bytes = windows::core::Array::new();
    let buffer = Buffer::DecodeFromBase64String(&HSTRING::from(protected))
        .map_err(|_| "Invalid saved key")?;
    Buffer::CopyToByteArray(&buffer, &mut bytes).map_err(|_| "Invalid saved key")?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = Blob::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output.0,
        )
    }
    .map_err(|_| "Cannot open saved key for this Windows account")?;
    std::str::from_utf8(output.bytes())
        .map(str::to_owned)
        .map_err(|_| "Invalid saved key".into())
}
fn headers(provider: AiProvider, token: &str) -> Secret {
    let mut s = String::with_capacity(token.len() + 160);
    s.push_str("Content-Type: application/json; charset=utf-8\r\n");
    if provider == AiProvider::Claude {
        s.push_str("anthropic-version: 2023-06-01\r\n");
    }
    if !token.is_empty() {
        s.push_str(match provider {
            AiProvider::Claude => "x-api-key: ",
            AiProvider::Gemini => "x-goog-api-key: ",
            _ => "Authorization: Bearer ",
        });
        s.push_str(token);
        s.push_str("\r\n");
    }
    Secret(s)
}
struct WideHeaders(Vec<u16>);
impl Drop for WideHeaders {
    fn drop(&mut self) {
        wipe(&mut self.0)
    }
}

type Outcome = Result<&'static str, &'static str>;
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> windows::core::Result<Self> {
        if p.is_null() {
            Err(windows::core::Error::from_win32())
        } else {
            Ok(Self(p))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}
fn request(
    method: HttpMethod,
    url: &str,
    body: &str,
    token: &str,
) -> windows::core::Result<String> {
    provider_request(AiProvider::CustomApi, method, url, body, token)
}
fn provider_request(
    provider: AiProvider,
    method: HttpMethod,
    url: &str,
    body: &str,
    token: &str,
) -> windows::core::Result<String> {
    let invalid = || windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG);
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    let host = uri.Host()?;
    let scheme = uri.SchemeName()?.to_string();
    let secure = scheme == "https";
    if (!secure && scheme != "http")
        || host.is_empty()
        || !uri.UserName()?.is_empty()
        || !uri.Password()?.is_empty()
        || token.chars().any(char::is_control)
        || url.contains('\0')
    {
        return Err(invalid());
    }
    if !secure
        && !token.is_empty()
        && !matches!(
            host.to_string().as_str(),
            "localhost" | "127.0.0.1" | "[::1]"
        )
    {
        return Err(invalid());
    }
    let port = u16::try_from(uri.Port()?)
        .ok()
        .filter(|p| *p != 0)
        .unwrap_or(if secure { 443 } else { 80 });
    let resource = HSTRING::from(format!("{}{}", uri.Path()?, uri.Query()?));
    let headers = WideHeaders(headers(provider, token).0.encode_utf16().collect());
    let len = body.len().try_into().map_err(|_| invalid())?;
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("LogiFeather"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 15000, 60000)?;
        let conn = Handle::new(WinHttpConnect(session.0, &host, port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            &HSTRING::from(method.as_str()),
            &resource,
            None,
            None,
            ptr::null(),
            if secure {
                WINHTTP_FLAG_SECURE
            } else {
                Default::default()
            },
        ))?;
        WinHttpSetOption(
            Some(req.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()),
        )?;
        WinHttpSendRequest(
            req.0,
            Some(&headers.0),
            (!body.is_empty()).then_some(body.as_ptr().cast()),
            len,
            len,
            0,
        )?;
        WinHttpReceiveResponse(req.0, ptr::null_mut())?;
        let mut status = 0u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut 4,
            ptr::null_mut(),
        )?;
        if !(200..300).contains(&status) {
            return Err(windows::Win32::Foundation::E_FAIL.into());
        }
        let mut buf = [0u8; 8192];
        let mut out = Vec::new();
        loop {
            let mut n = 0;
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n)?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > 8 * 1024 * 1024 {
                return Err(invalid());
            }
        }
        String::from_utf8(out).map_err(|_| invalid())
    }
}
fn quote(text: &str) -> Result<String, &'static str> {
    JsonValue::CreateStringValue(&HSTRING::from(text))
        .and_then(|v| v.Stringify())
        .map(|s| s.to_string())
        .map_err(|_| "Invalid text")
}
const SLOT: &str = "{{clipboard}}";
fn substitute(body: &str, text: &str) -> Result<String, &'static str> {
    if !body.contains(SLOT) {
        return Ok(body.to_owned());
    }
    if !body.trim_start().starts_with(['{', '[']) || body.trim() == SLOT {
        return Ok(body.replace(SLOT, text));
    }
    let escaped = quote(text)?;
    let mut out = String::new();
    let mut quoted = false;
    let mut escape = false;
    for (i, part) in body.split(SLOT).enumerate() {
        if i > 0 {
            out.push_str(if quoted {
                &escaped[1..escaped.len() - 1]
            } else {
                &escaped
            })
        }
        for c in part.chars() {
            if c == '"' && !escape {
                quoted = !quoted
            }
            escape = !escape && c == '\\';
        }
        out.push_str(part);
    }
    JsonValue::Parse(&HSTRING::from(&out)).map_err(|_| "Invalid JSON body")?;
    Ok(out)
}
pub(super) fn webhook(method: HttpMethod, url: &str, body: &str, copy: bool) -> Outcome {
    let text = if url.contains(SLOT) || body.contains(SLOT) {
        clipboard::read().ok_or("No clipboard text")?
    } else {
        String::new()
    };
    let endpoint = url.replace(SLOT, &clipboard::encode(&text));
    let response =
        request(method, &endpoint, &substitute(body, &text)?, "").map_err(|_| "Webhook failed")?;
    if copy {
        clipboard::write(&response).ok_or("Clipboard unavailable")?;
        Ok("Response copied")
    } else {
        Ok("Webhook completed")
    }
}
fn payload(
    provider: AiProvider,
    model: &str,
    system: &str,
    prompt: &str,
    png: Option<&[u8]>,
) -> Result<String, &'static str> {
    let text = quote(prompt)?;
    let model = quote(model)?;
    let image = png
        .map(base64)
        .transpose()
        .map_err(|_| "Cannot encode screenshot")?;
    let system = if system.trim().is_empty() {
        None
    } else {
        Some(quote(system)?)
    };
    Ok(match provider {
        AiProvider::Claude => {
            let prefix = system.map_or_else(String::new, |s| format!(r#""system":{s},"#));
            let image=image.map_or_else(String::new,|b|format!(r#"{{"type":"image","source":{{"type":"base64","media_type":"image/png","data":"{b}"}}}},"#));
            format!(
                r#"{{"model":{model},"max_tokens":16000,{prefix}"messages":[{{"role":"user","content":[{image}{{"type":"text","text":{text}}}]}}]}}"#
            )
        }
        AiProvider::Gemini => {
            let prefix = system.map_or_else(String::new, |s| {
                format!(r#""systemInstruction":{{"parts":[{{"text":{s}}}]}},"#)
            });
            let image = image.map_or_else(String::new, |b| {
                format!(r#"{{"inline_data":{{"mime_type":"image/png","data":"{b}"}}}},"#)
            });
            format!(r#"{{{prefix}"contents":[{{"parts":[{image}{{"text":{text}}}]}}]}}"#)
        }
        _ => {
            let prefix = system.map_or_else(String::new, |s| {
                format!(r#"{{"role":"system","content":{s}}},"#)
            });
            let content = if let Some(b) = image {
                format!(
                    r#"[{{"type":"text","text":{text}}},{{"type":"image_url","image_url":{{"url":"data:image/png;base64,{b}"}}}}]"#
                )
            } else {
                text
            };
            format!(
                r#"{{"model":{model},"messages":[{prefix}{{"role":"user","content":{content}}}]}}"#
            )
        }
    })
}
fn reply(provider: AiProvider, json: &str) -> Result<String, &'static str> {
    let invalid = |_| "Unexpected assistant response";
    let obj = JsonObject::Parse(&json.into()).map_err(invalid)?;
    if provider == AiProvider::Claude {
        match obj
            .GetNamedString(&"stop_reason".into())
            .unwrap_or_default()
            .to_string()
            .as_str()
        {
            "refusal" => return Err("Claude declined this request"),
            "max_tokens" => return Err("Claude reached the output limit. Try a shorter request."),
            _ => {}
        }
        let blocks = obj.GetNamedArray(&"content".into()).map_err(invalid)?;
        let mut parts = Vec::new();
        for index in 0..blocks.Size().map_err(invalid)? {
            let block = blocks.GetObjectAt(index).map_err(invalid)?;
            if block.GetNamedString(&"type".into()).map_err(invalid)? == "text" {
                parts.push(
                    block
                        .GetNamedString(&"text".into())
                        .map_err(invalid)?
                        .to_string(),
                );
            }
        }
        return Ok(parts.join("\n"));
    }
    let value = match provider {
        AiProvider::Gemini => obj
            .GetNamedArray(&"candidates".into())
            .map_err(invalid)?
            .GetObjectAt(0)
            .map_err(invalid)?
            .GetNamedObject(&"content".into())
            .map_err(invalid)?
            .GetNamedArray(&"parts".into())
            .map_err(invalid)?
            .GetObjectAt(0)
            .map_err(invalid)?
            .GetNamedString(&"text".into())
            .map_err(invalid)?,
        _ => obj
            .GetNamedArray(&"choices".into())
            .map_err(invalid)?
            .GetObjectAt(0)
            .map_err(invalid)?
            .GetNamedObject(&"message".into())
            .map_err(invalid)?
            .GetNamedString(&"content".into())
            .map_err(invalid)?,
    };
    Ok(value.to_string())
}
fn model_names(provider: AiProvider, json: &str) -> windows::core::Result<Vec<String>> {
    let (list, field) = if provider == AiProvider::Ollama {
        ("models", "name")
    } else {
        ("data", "id")
    };
    let rows = JsonObject::Parse(&json.into())?.GetNamedArray(&list.into())?;
    let mut names = Vec::new();
    for index in 0..rows.Size()? {
        let name = rows
            .GetObjectAt(index)?
            .GetNamedString(&field.into())?
            .to_string();
        if !name.trim().is_empty() {
            names.push(name)
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}
pub fn detect_local_models(provider: AiProvider) -> Result<Vec<String>, String> {
    let url = match provider {
        AiProvider::Ollama => "http://127.0.0.1:11434/api/tags",
        AiProvider::LmStudio => "http://127.0.0.1:1234/v1/models",
        _ => return Err("Choose a local provider first".into()),
    };
    let data = request(HttpMethod::Get, url, "", "").map_err(|_| {
        format!(
            "Cannot reach {}. Start its local server first.",
            provider.label()
        )
    })?;
    model_names(provider, &data).map_err(|_| "Unexpected local model list".into())
}

fn foreground() -> HWND {
    unsafe { GetForegroundWindow() }
}
fn browser(provider: AiProvider, url: &str) -> Option<HWND> {
    let hwnd = foreground();
    let mut name = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut name) } as usize;
    let class = String::from_utf16_lossy(&name[..n]);
    if !matches!(
        class.as_str(),
        "Chrome_WidgetWin_1" | "MozillaWindowClass" | "ApplicationFrameWindow"
    ) {
        return None;
    }
    // A browser HWND can survive tab changes. Re-check the title at each
    // simulated input instead of relying only on elapsed time or window class.
    let mut title = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut title) } as usize;
    let title = String::from_utf16_lossy(&title[..n]).to_lowercase();
    let host = Uri::CreateUri(&HSTRING::from(url))
        .ok()?
        .Host()
        .ok()?
        .to_string();
    let brand = host.trim_start_matches("www.").split('.').next()?;
    (!brand.is_empty()
        && (title.contains(brand) || title.contains(&provider.label().to_lowercase())))
    .then_some(hwnd)
}
fn paste(target: HWND) -> bool {
    if target.is_invalid() || foreground() != target {
        return false;
    }
    super::press_paste();
    true
}
fn web_chat(
    config: &AiEndpointConfig,
    provider: AiProvider,
    fallback: &str,
    prompt: &str,
    image: Option<&crate::ui::capture::CapturedImage>,
    submit: bool,
) -> Outcome {
    let chat = config.effective_web_url(provider, fallback);
    let query = if image.is_none()
        && !prompt.is_empty()
        && prompt.chars().count() <= 1600
        && chat == provider.default_web_url()
    {
        provider.web_query_url(&clipboard::encode(prompt))
    } else {
        None
    };
    let prefilled = query.is_some() || chat.contains(SLOT);
    let url = query.unwrap_or_else(|| chat.replace(SLOT, &clipboard::encode(prompt)));
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("Configure a web chat URL");
    }
    if !prompt.is_empty() {
        clipboard::write(prompt).ok_or("Clipboard unavailable")?;
    }
    open_url(&url);
    if !config.auto_paste_web && !prefilled {
        if let Some(img) = image {
            clipboard::write_dib(&img.dib_bytes).ok_or("Cannot copy screenshot")?;
            return Ok("Screenshot copied. Paste it in the chat.");
        }
        return Ok("Prompt copied. Paste it in the chat.");
    }
    if prefilled && !submit && image.is_none() {
        return Ok("Chat opened. Prompt copied.");
    }
    std::thread::sleep(Duration::from_millis(
        config.web_paste_delay_ms.clamp(500, 8000).into(),
    ));
    let Some(target) = browser(provider, &url) else {
        return Ok("Chat not focused. Paste manually.");
    };
    if let Some(img) = image {
        clipboard::write_dib(&img.dib_bytes).ok_or("Cannot copy screenshot")?;
        if !config.auto_paste_web || browser(provider, &url) != Some(target) || !paste(target) {
            return Ok("Screenshot copied. Paste it in the chat.");
        }
        std::thread::sleep(Duration::from_millis(350));
    }
    if !prefilled && !prompt.is_empty() {
        clipboard::write(prompt).ok_or("Clipboard unavailable")?;
        if browser(provider, &url) != Some(target) || !paste(target) {
            return Ok("Prompt copied. Paste it in the chat.");
        }
    }
    if submit {
        std::thread::sleep(Duration::from_millis(180));
        if browser(provider, &url) != Some(target) {
            return Ok("Focus changed. Submit manually.");
        }
        send(&chord_inputs(&[VK_RETURN]));
    }
    Ok("Chat opened")
}
fn preset_mode(
    config: &AiEndpointConfig,
    provider: AiProvider,
    mode: Option<AiExecutionMode>,
) -> AiExecutionMode {
    mode.unwrap_or_else(|| {
        if provider != config.provider && !provider.is_local() && provider.supports_web_chat() {
            AiExecutionMode::WebAutoPaste
        } else {
            config.mode
        }
    })
}

#[test]
fn preset_without_its_own_key_uses_web() {
    use AiExecutionMode::*;
    let config = AiEndpointConfig {
        provider: AiProvider::ChatGpt,
        mode: DirectApi,
        ..Default::default()
    };
    assert_eq!(preset_mode(&config, AiProvider::Claude, None), WebAutoPaste);
    assert_eq!(
        preset_mode(&config, AiProvider::Claude, Some(DirectApi)),
        DirectApi
    );
    assert_eq!(preset_mode(&config, config.provider, None), DirectApi);
}

#[test]
fn claude_text_blocks_and_incomplete_answers() {
    let parse = |s: &str| reply(AiProvider::Claude, s);
    assert_eq!(parse(r#"{"content":[{"type":"thinking","thinking":"hidden"},{"type":"text","text":"one"},{"type":"text","text":"two"}]}"#).unwrap(), "one\ntwo");
    for reason in ["max_tokens", "refusal"] {
        assert!(parse(&format!(
            r#"{{"stop_reason":"{reason}","content":[{{"type":"text","text":"partial"}}]}}"#
        ))
        .is_err());
    }
}

pub(super) fn prompt(
    shared: &Shared,
    config: &AiEndpointConfig,
    fallback: &str,
    action: &AiPromptAction,
) -> Outcome {
    use AiPromptAction::*;
    let original = foreground();
    let mut provider = config.provider;
    let mut mode = config.effective_mode();
    let mut screenshot = config.default_screenshot;
    let mut copy = config.auto_copy_selection;
    let mut include = true;
    let mut submit = config.auto_submit_web;
    let instruction = match action {
        OpenAssistant => {
            let chat = config.effective_web_url(provider, fallback);
            if !provider.supports_web_chat() {
                return Err("Choose a prompt to use a direct API");
            }
            let selected = if chat.contains(SLOT) {
                clipboard::read().ok_or("No clipboard text")?
            } else {
                String::new()
            };
            open_url(&chat.replace(SLOT, &clipboard::encode(&selected)));
            return Ok("Assistant opened");
        }
        SummarizeClipboard => "Summarize this text:".into(),
        RewriteClipboard => "Rewrite this text clearly:".into(),
        FixGrammarClipboard => "Correct the grammar in this text:".into(),
        ExplainCodeClipboard => "Explain this code:".into(),
        TranslateClipboard { language } => format!("Translate into {language}:"),
        CustomPrompt { prompt } => prompt.clone(),
        ScreenshotAsk {
            prompt,
            screenshot: selection,
        } => {
            screenshot = *selection;
            include = prompt.contains(SLOT);
            prompt.clone()
        }
        AskWithOptions {
            provider: p,
            mode: m,
            screenshot: selection,
            include_selection,
            auto_submit,
            prompt,
            ..
        } => {
            provider = p.unwrap_or(provider);
            mode = preset_mode(config, provider, *m);
            screenshot = *selection;
            include = *include_selection || prompt.contains(SLOT);
            copy |= *include_selection;
            submit |= *auto_submit;
            prompt.clone()
        }
    };
    if !provider.supports_web_chat() {
        mode = AiExecutionMode::DirectApi
    }
    if !provider.supports_direct_api() {
        mode = AiExecutionMode::WebAutoPaste
    }
    let selected = if !include {
        String::new()
    } else {
        let value = if copy {
            clipboard::copy_selection_or_read()
        } else {
            clipboard::read()
        };
        if value.is_none()
            && matches!(
                action,
                SummarizeClipboard
                    | RewriteClipboard
                    | FixGrammarClipboard
                    | ExplainCodeClipboard
                    | TranslateClipboard { .. }
            )
        {
            return Err("Select text or copy it first");
        }
        value.unwrap_or_default()
    };
    let prompt = if instruction.contains(SLOT) {
        instruction.replace(SLOT, &selected)
    } else if selected.is_empty() {
        instruction
    } else {
        format!("{instruction}\n\n{selected}")
    };
    let image = if screenshot == AiScreenshotMode::None {
        None
    } else {
        let Some(img) =
            crate::ui::capture::capture_screenshot(screenshot).map_err(|_| "Screenshot failed")?
        else {
            return Ok("Capture cancelled");
        };
        Some(img)
    };
    if prompt.trim().is_empty() && image.is_none() {
        return Err("Enter a prompt or select text");
    }
    if mode == AiExecutionMode::WebAutoPaste {
        return web_chat(config, provider, fallback, &prompt, image.as_ref(), submit);
    }
    let url = config.effective_api_url(provider);
    let model = config.effective_model(provider);
    if url.is_empty() || model.is_empty() {
        return Err("Configure an API URL and model first");
    }
    // A per-action provider override must not receive another provider's secret.
    let key = if provider != config.provider {
        None
    } else {
        unprotect_if_saved(config)
            .or_else(|| std::env::var(config.api_key_env.trim()).ok())
            .filter(|s| !s.is_empty())
    };
    let token = Secret(key.unwrap_or_default());
    if token.0.is_empty() && !provider.is_local() && provider != AiProvider::CustomApi {
        return Err("Set an API key for the selected provider");
    }
    let body = payload(
        provider,
        model,
        &config.system_prompt,
        &prompt,
        image.as_ref().map(|i| i.png_bytes.as_slice()),
    )?;
    let response = provider_request(provider, HttpMethod::Post, &url, &body, &token.0)
        .map_err(|_| "Assistant request failed")?;
    drop(token);
    let answer = reply(provider, &response)?;
    if answer.is_empty() {
        return Err("Empty assistant response");
    }
    if config.output_mode == AiOutputMode::Popup {
        (shared.callback)(RemapUiEvent::AiResult {
            title: action.label(),
            provider: format!("{} \u{b7} {model}", provider.label()),
            text: answer,
        });
        return Ok("Response ready");
    }
    if !super::copy_text(&answer) {
        return Err("Clipboard unavailable");
    }
    if config.output_mode == AiOutputMode::PasteDirect && paste(original) {
        return Ok("Response pasted");
    }
    Ok("AI response copied")
}
fn unprotect_if_saved(config: &AiEndpointConfig) -> Option<String> {
    if config.has_saved_key() {
        unprotect_api_key(&config.api_key_protected).ok()
    } else {
        None
    }
}
#[test]
fn json_substitution() {
    let body = substitute(
        r#"{"text":"{{clipboard}}","other":{{clipboard}}}"#,
        "a\"\nb",
    )
    .unwrap();
    let parsed = JsonObject::Parse(&body.into()).unwrap();
    for key in ["text", "other"] {
        assert_eq!(
            parsed.GetNamedString(&key.into()).unwrap().to_string(),
            "a\"\nb"
        );
    }
    assert_eq!(
        reply(
            AiProvider::ChatGpt,
            r#"{"choices":[{"message":{"content":"hi"}}]}"#
        )
        .unwrap(),
        "hi"
    );
    assert!(reply(AiProvider::ChatGpt, "{}").is_err());
}

#[test]
fn local_request_preserves_query_and_utf8() {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    let body = "sample \u{2603}";
    let peer = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut data = Vec::new();
        let mut buf = [0; 1024];
        while !data.ends_with(body.as_bytes()) {
            let n = stream.read(&mut buf).unwrap();
            assert_ne!(n, 0);
            data.extend_from_slice(&buf[..n]);
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .unwrap();
        assert!(data.starts_with(b"POST /actions?test=1 HTTP/1.1"));
    });
    let response = request(
        HttpMethod::Post,
        &format!("http://127.0.0.1:{port}/actions?test=1"),
        body,
        "",
    )
    .unwrap();
    peer.join().unwrap();
    assert_eq!(response, "ok");
}

#[test]
fn protected_key_roundtrip_and_redacted_backup() {
    use crate::config::AppConfig;
    let key = "synthetic-test-key";
    let encrypted = protect_api_key(key).unwrap();
    assert_ne!(encrypted, key);
    assert_eq!(unprotect_api_key(&encrypted).unwrap(), key);
    assert!(unprotect_api_key("invalid!").is_err());
    let path = std::env::temp_dir().join(format!("lf-export-test-{}.toml", std::process::id()));
    let mut config = AppConfig::default();
    config.general.ai_endpoint.api_key_protected = encrypted.clone();
    config.export_to(&path).unwrap();
    let data = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(!data.contains("api_key_protected") && !data.contains(&encrypted));
    assert_eq!(config.general.ai_endpoint.api_key_protected, encrypted);
}
#[test]
fn native_vision_requests_and_responses() {
    use AiProvider::*;
    for provider in [
        ChatGpt, Grok, Perplexity, Ollama, LmStudio, CustomApi, Claude, Gemini,
    ] {
        let text = payload(provider, "m", "", "hi", None).unwrap();
        JsonObject::Parse(&text.clone().into()).unwrap();
        assert!(!text.contains("image"));
        let body = payload(provider, "m", "system", "hi \"x\"\n", Some(b"png")).unwrap();
        JsonObject::Parse(&body.clone().into()).unwrap();
        assert!(body.contains("cG5n"));
        let header = headers(provider, "dummy");
        let json = match provider {
            Claude => {
                assert!(
                    header.0.contains("x-api-key: dummy\r\n")
                        && header.0.contains("anthropic-version: 2023-06-01")
                );
                assert!(
                    body.contains("\"max_tokens\":16000")
                        && body.contains("\"media_type\":\"image/png\"")
                );
                r#"{"content":[{"type":"text","text":"ok"}]}"#
            }
            Gemini => {
                assert!(header.0.contains("x-goog-api-key: dummy"));
                assert!(body.contains("systemInstruction") && body.contains("inline_data"));
                r#"{"candidates":[{"content":{"parts":[{"text":"ok"}]}}]}"#
            }
            _ => {
                assert!(header.0.contains("Authorization: Bearer dummy"));
                assert!(body.contains("data:image/png;base64,cG5n"));
                r#"{"choices":[{"message":{"content":"ok"}}]}"#
            }
        };
        assert_eq!(reply(provider, json).unwrap(), "ok");
    }
    assert!(!headers(Ollama, "").0.contains("Authorization"));
}
#[test]
fn local_model_lists() {
    assert_eq!(
        model_names(
            AiProvider::Ollama,
            r#"{"models":[{"name":"b"},{"name":"a"},{"name":"a"}]}"#
        )
        .unwrap(),
        ["a", "b"]
    );
    assert_eq!(
        model_names(AiProvider::LmStudio, r#"{"data":[{"id":"vision"}]}"#).unwrap(),
        ["vision"]
    );
    assert!(model_names(AiProvider::LmStudio, "{}").is_err());
}
