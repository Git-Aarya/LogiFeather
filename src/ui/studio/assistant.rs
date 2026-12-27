//! The AI assistant: which tool answers and how, in the settings and for a single action.

use super::settings::{is_variable_name, web_address};
use super::*;
use crate::types::{
    AiEndpointConfig, AiExecutionMode, AiOutputMode, AiPromptAction, AiScreenshotMode,
};
use AiExecutionMode::{DirectApi, WebAutoPaste};

/// Prompts to start from, with whether they are about a picture.
const QUICK: [(&str, &str, bool); 6] = [
    ("Summarize", "Summarize this text:", false),
    ("Rewrite", "Rewrite this text clearly:", false),
    ("Fix Grammar", "Correct the grammar in this text:", false),
    ("Explain Code", "Explain this code:", false),
    (
        "Explain Screenshot",
        "Explain what is shown in this screenshot:",
        true,
    ),
    (
        "Extract Text (OCR)",
        "Extract all visible text from this screenshot, word for word:",
        true,
    ),
];

/// The ways in which a tool can be asked. `chosen` is the tool of a single action.
fn modes(settings: &AiEndpointConfig, chosen: Option<AiProvider>) -> &'static [AiExecutionMode] {
    let provider = chosen.unwrap_or(settings.provider);
    if !provider.supports_web_chat() {
        &[DirectApi]
    } else if !provider.supports_direct_api() || provider != settings.provider {
        // The saved key belongs to the tool in the settings and goes to no other.
        &[WebAutoPaste]
    } else {
        AiExecutionMode::all()
    }
}

/// Changes the tool. Addresses, the model and the key belong to the one before.
fn switch_provider(ai: &mut AiEndpointConfig, provider: AiProvider) {
    let had_choice = modes(ai, None).len() > 1;
    ai.provider = provider;
    ai.mode = match modes(ai, None) {
        [only] => *only,
        _ if had_choice => ai.mode,
        _ => WebAutoPaste,
    };
    for text in [&mut ai.chat_url, &mut ai.api_url, &mut ai.model] {
        text.clear();
    }
    forget_key(ai);
}

/// Returns whether there was a key.
fn forget_key(ai: &mut AiEndpointConfig) -> bool {
    let had_key = ai.has_saved_key() || !ai.api_key_env.is_empty();
    ai.api_key_protected.clear();
    ai.api_key_env.clear();
    had_key
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or_default()
}

/// Completes an address. Servers on this computer rarely use encryption.
fn api_address(typed: &str, is_local: bool) -> Option<String> {
    if is_local && !typed.is_empty() && !typed.contains("://") {
        return web_address(&format!("http://{typed}"));
    }
    web_address(typed)
}

fn labels<T: Copy>(all: &[T], label: fn(T) -> &'static str) -> Vec<String> {
    all.iter().map(|item| label(*item).to_owned()).collect()
}

fn screenshot_row(ui: &mut Ui, card: &mut Card, title: (&str, &str), mode: &mut AiScreenshotMode) {
    let all = AiScreenshotMode::all();
    let current = all.iter().position(|m| m == mode);
    let items = || labels(all, AiScreenshotMode::label);
    let id = Id("ai-screenshot", 0);
    if let Some(i) = ui.select_row(card, id, title, mode.label(), current, items) {
        *mode = all[i];
    }
}

impl Studio {
    pub(super) fn assistant_card(&mut self, ui: &mut Ui, (x, y, w): At) -> f32 {
        let now = self.data.config.general.ai_endpoint.clone();
        let mut new = now.clone();
        let mut card = ui.card(Id("assistant", 0), x, y, w, "AI Assistant");

        let all = AiProvider::all();
        let current = all.iter().position(|p| *p == now.provider);
        let items = || labels(all, AiProvider::label);
        let id = Id("ai-provider", 0);
        let name = now.provider.label();
        let picked = ui.select_row(&mut card, id, ("AI tool", ""), name, current, items);
        if let Some(provider) = picked.map(|i| all[i]).filter(|p| *p != now.provider) {
            switch_provider(&mut new, provider);
            self.ai_key.clear();
            if now.has_saved_key() {
                self.notice(format!("The API key of {name} was removed from this PC"));
            }
        }

        let direct = now.effective_mode() == DirectApi;
        let modes = modes(&now, None);
        if modes.len() > 1 {
            let options = [0, 1].map(|i| (modes[i].label(), direct == (modes[i] == DirectApi)));
            let row = card.row(34.0);
            if let Some(i) = ui.segmented(row, &options) {
                new.mode = modes[i];
            }
            card.y += 6.0;
        }

        let sub = "Presses Ctrl+C before a prompt is sent.";
        if ui.toggle(&mut card, "Copy the selected text", sub, now.auto_copy_selection) {
            new.auto_copy_selection = !now.auto_copy_selection;
        }
        screenshot_row(ui, &mut card, ("Screenshot", ""), &mut new.default_screenshot);
        if direct {
            self.direct_rows(ui, &mut card, &now, &mut new);
        } else {
            self.web_rows(ui, &mut card, &now, &mut new);
        }

        let text = match (direct, now.provider.is_local()) {
            (true, true) if now.api_url.is_empty() => {
                "Text and screenshots stay on this PC. The server has to be running.".to_owned()
            }
            (true, true) => format!("Text and screenshots are sent to {}.", host(&now.api_url)),
            (true, false) => format!("Text and screenshots are sent to the API of {name}."),
            (false, _) => format!(
                "Opens {name} in your browser, where you are signed in, and pastes the prompt, \
                 the text and the screenshot. No API key is needed."
            ),
        };
        ui.note(&mut card, &text);
        ui.note(&mut card, "Actions can have settings of their own.");

        // A key must not reach another server than the one it was entered for.
        let [old, target] = [&now, &new].map(|ai| ai.effective_api_url(ai.provider));
        let moved = now.provider == new.provider && host(&old) != host(&target);
        if moved && !host(&old).is_empty() && forget_key(&mut new) {
            self.notice("The API key was removed, because the address leads to another server");
        }
        if new != now {
            self.edit(move |config| config.general.ai_endpoint = new);
        }
        ui.end_card(card)
    }

    fn web_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        now: &AiEndpointConfig,
        new: &mut AiEndpointConfig,
    ) {
        let sub = "Otherwise you press Ctrl+V yourself.";
        if ui.toggle(card, "Paste into the chat", sub, now.auto_paste_web) {
            new.auto_paste_web = !now.auto_paste_web;
        }
        let sub = "Presses Enter after pasting.";
        if ui.toggle(card, "Send right away", sub, now.auto_submit_web) {
            new.auto_submit_web = !now.auto_submit_web;
        }
        let seconds = now.web_paste_delay_ms as f32 / 1000.0;
        let show = |v: f32| format!("{v:.1} s");
        let id = Id("ai-delay", 0);
        let title = "Wait for the page";
        if let Some(v) = ui.slider_row(card, id, title, seconds, (1.0, 5.0), show) {
            new.web_paste_delay_ms = (v * 10.0).round() as u32 * 100;
        }
        let hint = match now.provider.default_web_url() {
            "" => "https://",
            address => address,
        };
        let id = Id("assistant", 1);
        if let Some(typed) = ui.field_row(card, id, "Web address", &now.chat_url, hint) {
            self.set_address(&mut new.chat_url, &typed, false);
        }
    }

    fn direct_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        now: &AiEndpointConfig,
        new: &mut AiEndpointConfig,
    ) {
        let is_local = now.provider.is_local();
        if is_local {
            self.local_model_rows(ui, card, now, new);
        } else {
            self.key_rows(ui, card, now, new);
        }
        let model = now.provider.default_model();
        let hint = if model.is_empty() {
            "Name of the model"
        } else {
            model
        };
        if let Some(typed) = ui.field_row(card, Id("assistant", 2), "Model", &now.model, hint) {
            new.model = typed.trim().to_owned();
        }
        let hint = match now.provider.default_api_url() {
            "" => "https://\u{2026}/chat/completions",
            address => address,
        };
        let id = Id("assistant", 3);
        if let Some(typed) = ui.field_row(card, id, "API address", &now.api_url, hint) {
            self.set_address(&mut new.api_url, &typed, is_local);
        }
        let prompt = &now.system_prompt;
        let id = Id("assistant", 4);
        if let Some(typed) = ui.field_row(card, id, "System prompt", prompt, "Optional") {
            new.system_prompt = typed.trim().to_owned();
        }
        let all = AiOutputMode::all();
        let current = all.iter().position(|m| *m == now.output_mode);
        let items = || labels(all, AiOutputMode::label);
        let label = now.output_mode.label();
        let id = Id("ai-output", 0);
        if let Some(i) = ui.select_row(card, id, ("Show the answer", ""), label, current, items) {
            new.output_mode = all[i];
        }
    }

    /// Stores an address. An empty one stands for the usual address of the tool.
    fn set_address(&mut self, address: &mut String, typed: &str, is_local: bool) {
        match (typed.trim(), api_address(typed.trim(), is_local)) {
            ("", _) => address.clear(),
            (_, Some(complete)) => *address = complete,
            _ => self.notice("Enter a web address, for example https://example.com"),
        }
    }

    /// The key itself is only passed on. What comes back is whether one is saved.
    fn key_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        now: &AiEndpointConfig,
        new: &mut AiEndpointConfig,
    ) {
        let saved = now.has_saved_key();
        let hint = if saved {
            "Saved (encrypted on this PC)"
        } else {
            "Paste your key here"
        };
        let control = ui.label(card, "API key", "", (card.w * 0.62).min(300.0));
        let id = Id("ai-key", 0);
        if let Some(typed) = ui.secret_field(id, control, &self.ai_key, hint) {
            self.ai_key = typed.trim().to_owned();
        }
        let row = card.row(38.0);
        let button = |i: f32| RectF::xywh(row.right - 110.0 - i * 118.0, row.top + 2.0, 110.0, 30.0);
        if saved && ui.confirm_button(Id("ai-key-clear", 0), button(1.0), "Clear") {
            self.outbox.push(DeckEvent::ClearAiApiKey);
        }
        let style = if self.ai_key.is_empty() {
            Style::Normal
        } else {
            Style::Primary
        };
        if ui.button(button(0.0), "Save Key", style) {
            if self.ai_key.is_empty() {
                self.notice("Paste the API key into the field first");
            } else {
                let key = std::mem::take(&mut self.ai_key);
                self.outbox.push(DeckEvent::SaveAiApiKey(key));
            }
        }
        let (title, name) = ("Or from a variable", &now.api_key_env);
        if let Some(typed) = ui.field_row(card, Id("assistant", 5), title, name, "AI_API_KEY") {
            let typed = typed.trim();
            if is_variable_name(typed) {
                new.api_key_env = typed.to_owned();
            } else {
                self.notice("Enter the name of an environment variable, not the key itself");
            }
        }
    }

    fn local_model_rows(
        &mut self,
        ui: &mut Ui,
        card: &mut Card,
        now: &AiEndpointConfig,
        new: &mut AiEndpointConfig,
    ) {
        let control = ui.label(card, "Installed models", "", 170.0);
        if ui.button(control, "Detect Local Models", Style::Normal) {
            self.models_of = Some(now.provider);
            self.outbox.push(DeckEvent::DetectLocalAiModels(now.provider));
        }
        let models = self.data.local_ai_models.clone();
        // A list from the other server would only be confusing.
        if self.models_of != Some(now.provider) || models.is_empty() {
            return;
        }
        let current = models.iter().position(|m| *m == now.model);
        let label = current.map_or("Choose one", |i| &models[i]);
        let title = format!("{} found", models.len());
        let id = Id("ai-model", 0);
        let items = || models.to_vec();
        if let Some(i) = ui.select_row(card, id, (&title, ""), label, current, items) {
            new.model = models[i].clone();
        }
    }
}

// --- A single action -----------------------------------------------------------------------

/// What an AI action sends, and to whom.
#[derive(Debug, Clone, PartialEq)]
struct Ask {
    title: String,
    prompt: String,
    provider: Option<AiProvider>,
    mode: Option<AiExecutionMode>,
    screenshot: AiScreenshotMode,
    include_selection: bool,
    auto_submit: bool,
}

impl Ask {
    /// Spells out what the action does already, so that it can be changed from there.
    fn new(action: &AiPromptAction, settings: &AiEndpointConfig) -> Self {
        use AiPromptAction::*;
        let preset = |prompt: &str| Self {
            title: action.label(),
            prompt: prompt.to_owned(),
            provider: None,
            mode: None,
            screenshot: settings.default_screenshot,
            include_selection: true,
            auto_submit: false,
        };
        match action {
            OpenAssistant => preset(""),
            SummarizeClipboard => preset(QUICK[0].1),
            RewriteClipboard => preset(QUICK[1].1),
            FixGrammarClipboard => preset(QUICK[2].1),
            ExplainCodeClipboard => preset(QUICK[3].1),
            TranslateClipboard { language } => preset(&format!("Translate into {language}:")),
            CustomPrompt { prompt } => Self {
                title: String::new(),
                ..preset(prompt)
            },
            ScreenshotAsk { prompt, screenshot } => Self {
                title: String::new(),
                screenshot: *screenshot,
                include_selection: false,
                ..preset(prompt)
            },
            AskWithOptions {
                title,
                prompt,
                provider,
                mode,
                screenshot,
                include_selection,
                auto_submit,
            } => Self {
                title: title.clone(),
                prompt: prompt.clone(),
                provider: *provider,
                mode: *mode,
                screenshot: *screenshot,
                include_selection: *include_selection,
                auto_submit: *auto_submit,
            },
        }
    }

    fn into_action(self) -> AiPromptAction {
        AiPromptAction::AskWithOptions {
            title: self.title,
            prompt: self.prompt,
            provider: self.provider,
            mode: self.mode,
            screenshot: self.screenshot,
            include_selection: self.include_selection,
            auto_submit: self.auto_submit,
        }
    }

    fn use_quick_prompt(&mut self, (name, prompt, about_picture): (&str, &str, bool)) {
        self.title = format!("AI: {name}");
        self.prompt = prompt.to_owned();
        self.include_selection = !about_picture;
        self.screenshot = match (about_picture, self.screenshot) {
            (false, _) => AiScreenshotMode::None,
            (true, AiScreenshotMode::None) => AiScreenshotMode::SelectRegion,
            (true, chosen) => chosen,
        };
    }

    /// Ready-made names describe one prompt or tool and are wrong for any other.
    fn drop_ready_made_title(&mut self) {
        let prompts = ["Summarize Selection", "Rewrite Selection", "Custom Prompt"];
        let mut prompts = prompts.into_iter().chain(QUICK.map(|(name, ..)| name));
        let mut tools = AiProvider::all().iter().map(|p| p.label()).chain(["Local Model"]);
        let is_ready_made = match self.title.split_once(' ') {
            Some(("AI:", name)) => prompts.any(|p| p == name) || name.starts_with("Translate"),
            Some(("Ask", name)) => tools.any(|p| p == name),
            _ => false,
        };
        if is_ready_made {
            self.title.clear();
        }
    }

    fn runs_direct(&self, settings: &AiEndpointConfig) -> bool {
        let mode = match modes(settings, self.provider) {
            [only] => *only,
            _ => self.mode.unwrap_or(settings.effective_mode()),
        };
        mode == DirectApi
    }
}

/// What an AI action still needs before it can run.
pub(super) fn missing(action: &AiPromptAction) -> Option<&'static str> {
    use AiPromptAction::*;
    let empty = |text: &str| text.trim().is_empty();
    match action {
        TranslateClipboard { language } if empty(language) => Some("Enter a language first."),
        CustomPrompt { prompt } if empty(prompt) => Some("Enter a prompt first."),
        ScreenshotAsk { prompt, screenshot }
        | AskWithOptions {
            prompt, screenshot, ..
        } if empty(prompt) && *screenshot == AiScreenshotMode::None => {
            Some("Enter a prompt or choose a screenshot.")
        }
        _ => None,
    }
}

impl Studio {
    /// Fields of an AI action. One without options of its own gets them once they are changed.
    pub(super) fn ask_fields(&mut self, ui: &mut Ui, card: &mut Card, action: &mut AiPromptAction) {
        let settings = self.data.config.general.ai_endpoint.clone();
        let now = Ask::new(action, &settings);
        let mut ask = now.clone();

        let options = QUICK.map(|(name, prompt, _)| (name, now.prompt == prompt));
        if let Some(i) = ui.pills(card, &options) {
            ask.use_quick_prompt(QUICK[i]);
        }
        let mut field = |id, title, value: &str, hint: &str| {
            let control = ui.label(card, title, "", card.w * 0.7);
            ui.field(Id("ask", id), control, value, hint)
        };
        if let Some(typed) = field(0, "Prompt", &now.prompt, "Turn this into a list:") {
            ask.prompt = typed;
            ask.drop_ready_made_title();
        }
        let automatic = AiPromptAction::label(&{
            let title = String::new();
            Ask { title, ..now.clone() }.into_action()
        });
        if let Some(typed) = field(1, "Name", &now.title, &automatic) {
            ask.title = typed.trim().to_owned();
        }

        let sub = "Presses Ctrl+C first. Without a selection, the clipboard is used.";
        if ui.toggle(card, "Include the selected text", sub, now.include_selection) {
            ask.include_selection = !now.include_selection;
        }
        let title = ("Screenshot", "Taken when the action runs.");
        screenshot_row(ui, card, title, &mut ask.screenshot);

        // The addresses of custom tools are only known for the one in the settings.
        let is_custom = |p: &AiProvider| p.default_web_url().is_empty() && !p.is_local();
        let tools: Vec<_> = AiProvider::all().iter().filter(|p| !is_custom(p)).collect();
        let default = format!("Default ({})", settings.provider.label());
        let current = match now.provider {
            None => Some(0),
            Some(p) => tools.iter().position(|t| **t == p).map(|i| i + 1),
        };
        let label = now.provider.map_or(&*default, |p| p.label());
        let items = || {
            let names = tools.iter().map(|p| p.label().to_owned());
            [default.clone()].into_iter().chain(names).collect()
        };
        let id = Id("ask-provider", 0);
        if let Some(i) = ui.select_row(card, id, ("AI tool", ""), label, current, items) {
            ask.provider = i.checked_sub(1).map(|i| *tools[i]);
            if ask.provider != now.provider {
                ask.mode = match modes(&settings, ask.provider) {
                    [only] if ask.provider.is_some() => Some(*only),
                    _ => None,
                };
                ask.drop_ready_made_title();
            }
        }
        let modes = modes(&settings, now.provider);
        if modes.len() > 1 {
            let default = match settings.effective_mode() {
                WebAutoPaste => "Default (Free Web)",
                DirectApi => "Default (Direct API)",
            };
            let label = now.mode.map_or(default, |m| m.label());
            let current = now.mode.and_then(|mode| modes.iter().position(|m| *m == mode));
            let current = current.map_or(0, |i| i + 1);
            let items = || {
                let mut items = labels(modes, AiExecutionMode::label);
                items.insert(0, default.to_owned());
                items
            };
            let id = Id("ask-mode", 0);
            if let Some(i) = ui.select_row(card, id, ("Mode", ""), label, Some(current), items) {
                ask.mode = i.checked_sub(1).map(|i| modes[i]);
            }
        }

        let direct = now.runs_direct(&settings);
        // The settings can turn this on for every action, and then it is not a choice here.
        if !direct && !settings.auto_submit_web {
            let sub = "Presses Enter after pasting.";
            if ui.toggle(card, "Send right away", sub, now.auto_submit) {
                ask.auto_submit = !now.auto_submit;
            }
        }
        let provider = now.provider.unwrap_or(settings.provider);
        let name = provider.label();
        let has_key = settings.has_saved_key() || !settings.api_key_env.is_empty();
        let needs_key = !provider.is_local() && provider != AiProvider::CustomApi;
        if direct && needs_key && !has_key {
            let text = format!("Save an API key for {name} in the settings first.");
            ui.note_colored(card, &text, COLOR_WARNING);
        } else if direct {
            let model = settings.effective_model(provider);
            let answer = settings.output_mode.label().to_lowercase();
            ui.note(card, &format!("Asks {name} directly ({model}). Answer: {answer}."));
        } else {
            let text = if provider == settings.provider {
                format!("Opens {name} in your browser and pastes everything there.")
            } else {
                format!(
                    "Opens {name} in your browser. Its API can be used once it is the AI tool \
                     in the settings, where its key is saved."
                )
            };
            ui.note(card, &text);
        }
        if ask != now {
            *action = ask.into_action();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(provider: AiProvider) -> AiEndpointConfig {
        AiEndpointConfig {
            provider,
            ..Default::default()
        }
    }

    #[test]
    fn a_key_never_moves_to_another_tool() {
        for provider in AiProvider::all() {
            let mut ai = settings(AiProvider::Perplexity);
            ai.mode = DirectApi;
            ai.api_key_protected = "secret".into();
            ai.api_key_env = "PERPLEXITY_KEY".into();
            ai.model = "sonar-pro".into();
            ai.api_url = "https://example.com/v1".into();
            ai.chat_url = "https://example.com".into();
            switch_provider(&mut ai, *provider);
            assert!(!ai.has_saved_key() && ai.api_key_env.is_empty());
            assert!([&ai.model, &ai.api_url, &ai.chat_url].iter().all(|s| s.is_empty()));
            // The mode in use stays if the new tool has it too.
            let expected = match provider {
                AiProvider::CustomWeb => WebAutoPaste,
                _ => DirectApi,
            };
            assert_eq!((ai.mode, ai.effective_mode()), (expected, expected));
        }
        // Local servers only know one mode, which says nothing about the next tool.
        let mut ai = settings(AiProvider::Ollama);
        ai.mode = DirectApi;
        switch_provider(&mut ai, AiProvider::Claude);
        assert_eq!(ai.mode, WebAutoPaste);
    }

    #[test]
    fn single_actions_use_the_api_only_where_a_key_can_exist() {
        let ai = settings(AiProvider::ChatGpt);
        assert_eq!(modes(&ai, None).len(), 2);
        assert_eq!(modes(&ai, Some(AiProvider::ChatGpt)).len(), 2);
        assert_eq!(modes(&ai, Some(AiProvider::Grok)), [WebAutoPaste]);
        assert_eq!(modes(&ai, Some(AiProvider::Ollama)), [DirectApi]);
        assert_eq!(modes(&settings(AiProvider::CustomApi), None), [DirectApi]);
        assert_eq!(modes(&settings(AiProvider::CustomWeb), None), [WebAutoPaste]);
    }

    #[test]
    fn addresses_are_completed() {
        let local = api_address("127.0.0.1:1234/v1", true);
        assert_eq!(local.as_deref(), Some("http://127.0.0.1:1234/v1"));
        let cloud = api_address("api.example.com/v1", false);
        assert_eq!(cloud.as_deref(), Some("https://api.example.com/v1"));
        assert_eq!(api_address("https://pc/v1", true).as_deref(), Some("https://pc/v1"));
        assert_eq!(api_address("two words", true), None);
        for (url, name) in [
            ("https://a.com/v1?x", "a.com"),
            ("http://127.0.0.1:80", "127.0.0.1:80"),
            ("https://a.com?x", "a.com"),
            ("", ""),
        ] {
            assert_eq!(host(url), name);
        }
    }

    #[test]
    fn actions_keep_their_meaning_when_they_get_options() {
        let mut ai = settings(AiProvider::ChatGpt);
        ai.default_screenshot = AiScreenshotMode::ActiveWindow;
        let ask = Ask::new(&AiPromptAction::SummarizeClipboard, &ai);
        assert_eq!(ask.prompt, "Summarize this text:");
        assert!(ask.include_selection && ask.screenshot == AiScreenshotMode::ActiveWindow);
        assert_eq!(ask.clone().into_action().label(), "AI: Summarize Selection");
        // One with options comes back unchanged.
        let action = ask.into_action();
        assert_eq!(Ask::new(&action, &ai).into_action(), action);

        let picture = AiPromptAction::ScreenshotAsk {
            prompt: "What is this?".into(),
            screenshot: AiScreenshotMode::FullScreen,
        };
        let mut ask = Ask::new(&picture, &ai);
        assert!(!ask.include_selection && ask.screenshot == AiScreenshotMode::FullScreen);
        ask.use_quick_prompt(QUICK[5]);
        assert_eq!(ask.screenshot, AiScreenshotMode::FullScreen);
        ask.use_quick_prompt(QUICK[0]);
        assert!(ask.include_selection && ask.screenshot == AiScreenshotMode::None);
        ask.use_quick_prompt(QUICK[4]);
        assert!(!ask.include_selection && ask.screenshot == AiScreenshotMode::SelectRegion);
    }

    #[test]
    fn only_ready_made_names_are_dropped() {
        let mut ask = Ask::new(&AiPromptAction::OpenAssistant, &AiEndpointConfig::default());
        for (title, stays) in [
            ("AI: Fix Grammar", false),
            ("AI: Summarize Selection", false),
            ("AI: Translate to French", false),
            ("Ask ChatGPT", false),
            ("Ask Local Model", false),
            ("Ask about taxes", true),
            ("AI: My own", true),
            ("Mail", true),
        ] {
            ask.title = title.into();
            ask.drop_ready_made_title();
            assert_eq!(!ask.title.is_empty(), stays, "{title}");
        }
    }

    #[test]
    fn a_prompt_or_a_picture_is_needed() {
        let ask = |prompt: &str, screenshot| AiPromptAction::ScreenshotAsk {
            prompt: prompt.into(),
            screenshot,
        };
        assert!(missing(&ask(" ", AiScreenshotMode::None)).is_some());
        assert!(missing(&ask("", AiScreenshotMode::SelectWindow)).is_none());
        assert!(missing(&ask("Why?", AiScreenshotMode::None)).is_none());
        assert!(missing(&AiPromptAction::OpenAssistant).is_none());
    }
}
