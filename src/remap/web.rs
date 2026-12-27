use super::{clipboard, executor::open_url};
use crate::types::{AiEndpointConfig, AiPromptAction, HttpMethod};
use std::{ffi::c_void, ptr};
use windows::{
    core::{w, HSTRING, PCWSTR},
    Data::Json::{JsonObject, JsonValue},
    Foundation::Uri,
    Win32::Networking::WinHttp::*,
};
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
    let mut headers = "Content-Type: application/json; charset=utf-8\r\n".to_owned();
    if !token.is_empty() {
        headers.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    let headers: Vec<u16> = headers.encode_utf16().collect();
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
            Some(&headers),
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
fn reply(json: &str) -> windows::core::Result<String> {
    Ok(JsonObject::Parse(&HSTRING::from(json))?
        .GetNamedArray(&"choices".into())?
        .GetObjectAt(0)?
        .GetNamedObject(&"message".into())?
        .GetNamedString(&"content".into())?
        .to_string())
}
pub(super) fn prompt(
    config: &AiEndpointConfig,
    fallback: &str,
    action: &AiPromptAction,
) -> Outcome {
    use AiPromptAction::*;
    let chat = if config.chat_url.trim().is_empty() {
        fallback
    } else {
        &config.chat_url
    };
    let instruction = match action {
        OpenAssistant => {
            let text = if chat.contains(SLOT) {
                clipboard::read().ok_or("No clipboard text")?
            } else {
                String::new()
            };
            open_url(&chat.replace(SLOT, &clipboard::encode(&text)));
            return Ok("Assistant opened");
        }
        SummarizeClipboard => "Summarize this text:".into(),
        RewriteClipboard => "Rewrite this text clearly:".into(),
        FixGrammarClipboard => "Correct the grammar in this text:".into(),
        ExplainCodeClipboard => "Explain this code:".into(),
        TranslateClipboard { language } => format!("Translate into {language}:"),
        CustomPrompt { prompt } => prompt.clone(),
    };
    let text = clipboard::read().ok_or("No clipboard text")?;
    let prompt = if instruction.contains(SLOT) {
        instruction.replace(SLOT, &text)
    } else {
        format!("{instruction}\n\n{text}")
    };
    if config.api_url.trim().is_empty() {
        clipboard::write(&prompt).ok_or("Clipboard unavailable")?;
        open_url(&chat.replace(SLOT, &clipboard::encode(&prompt)));
        return Ok("Prompt copied. Paste it into the assistant.");
    }
    let token = if config.api_key_env.trim().is_empty() {
        String::new()
    } else {
        std::env::var(&config.api_key_env).map_err(|_| "Missing API key environment variable")?
    };
    let system = if config.system_prompt.is_empty() {
        String::new()
    } else {
        format!(
            r#"{{"role":"system","content":{}}},"#,
            quote(&config.system_prompt)?
        )
    };
    let body = format!(
        r#"{{"model":{},"messages":[{}{{"role":"user","content":{}}}]}}"#,
        quote(&config.model)?,
        system,
        quote(&prompt)?
    );
    let response = request(HttpMethod::Post, &config.api_url, &body, &token)
        .map_err(|_| "Assistant request failed")?;
    let content = reply(&response).map_err(|_| "Unexpected assistant response")?;
    clipboard::write(&content).ok_or("Clipboard unavailable")?;
    Ok("Reply copied")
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
        reply(r#"{"choices":[{"message":{"content":"hi"}}]}"#).unwrap(),
        "hi"
    );
    assert!(reply("{}").is_err());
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
