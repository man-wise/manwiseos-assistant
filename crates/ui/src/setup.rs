//! The setup wizard screen. It only asks; the caller saves the answers.
//!
//! Pages: choose local or cloud -> the details for that choice -> done.
//! Keys: arrows to move, Enter to go on, Space for the checkbox,
//! Esc to go back, Ctrl+C to stop.
//!
//! Only characters the plain Linux console can show are used (simple box
//! lines and ASCII): on manwiseOS this runs without a graphics system.

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use manwise_config::Provider;
use ratatui::DefaultTerminal;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Padding, Paragraph};

/// What the user chose in the wizard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupChoice {
    /// A local model: its download link, and whether to download it now.
    Local { url: String, download_now: bool },
    /// A cloud AI: the provider, the model (empty = built-in default), the API key.
    Cloud {
        provider: Provider,
        model: String,
        key: String,
    },
}

/// The brand colours (like the logo). Named colours, not RGB: the Linux
/// console only has 16 colours.
const CYAN: Color = Color::Cyan;
const VIOLET: Color = Color::Magenta;
const PINK: Color = Color::LightMagenta;
const GREY: Color = Color::DarkGray;

/// Longest part of a text field shown; longer text shows its end.
const MAX_FIELD_CHARS: usize = 54;

const CLOUD_PROVIDERS: [Provider; 3] = [Provider::Claude, Provider::OpenAi, Provider::Gemini];

/// The wizard pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Choose,
    Local,
    Cloud,
    Done,
}

/// The fields on the local and cloud pages, in the order Tab moves through them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Model,
    Download,
    Provider,
    Key,
}

/// Everything the wizard remembers while it runs.
struct Wizard {
    page: Page,
    /// 0 = local, 1 = cloud.
    choice: usize,
    field: Field,
    /// The local model name (starts with the default model).
    local_model: String,
    /// The cloud model name (empty = the provider's default model).
    cloud_model: String,
    download_now: bool,
    provider: usize,
    key: String,
    /// Shown under the fields when something is wrong.
    error: String,
    result: Option<SetupChoice>,
}

/// Runs the wizard on the whole screen. `default_model` fills the model field;
/// `check_model` turns what the user typed into a download link, or explains
/// why it cannot be used. Returns `None` if the user stopped it (Ctrl+C).
pub fn run_setup(
    default_model: &str,
    check_model: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Option<SetupChoice>, String> {
    let mut terminal =
        ratatui::try_init().map_err(|err| format!("the setup needs a screen: {err}"))?;
    let result = run_loop(&mut terminal, default_model, check_model);
    ratatui::restore();
    // The Linux console has no second screen, so clear what the wizard drew.
    let _ = terminal.clear();
    result
}

fn run_loop(
    terminal: &mut DefaultTerminal,
    default_model: &str,
    check_model: &dyn Fn(&str) -> Result<String, String>,
) -> Result<Option<SetupChoice>, String> {
    let mut wizard = Wizard {
        page: Page::Choose,
        choice: 0,
        field: Field::Model,
        local_model: default_model.to_string(),
        cloud_model: String::new(),
        download_now: true,
        provider: 0,
        key: String::new(),
        error: String::new(),
        result: None,
    };

    loop {
        terminal
            .draw(|frame| draw(frame, &wizard))
            .map_err(|err| err.to_string())?;

        let Event::Key(key) = event::read().map_err(|err| err.to_string())? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Ok(None);
        }
        // An error is shown until the next key press.
        wizard.error.clear();

        match wizard.page {
            Page::Choose => on_choose_key(&mut wizard, key),
            Page::Local => on_local_key(&mut wizard, key, check_model),
            Page::Cloud => on_cloud_key(&mut wizard, key),
            Page::Done => match key.code {
                KeyCode::Enter => return Ok(wizard.result),
                // Back to the page before, to change something.
                KeyCode::Esc => {
                    wizard.page = match wizard.result {
                        Some(SetupChoice::Cloud { .. }) => Page::Cloud,
                        _ => Page::Local,
                    };
                }
                _ => {}
            },
        }
    }
}

fn on_choose_key(wizard: &mut Wizard, key: KeyEvent) {
    match key.code {
        KeyCode::Up | KeyCode::Down => wizard.choice = 1 - wizard.choice,
        KeyCode::Char('1') => wizard.choice = 0,
        KeyCode::Char('2') => wizard.choice = 1,
        KeyCode::Enter => {
            if wizard.choice == 0 {
                wizard.page = Page::Local;
                wizard.field = Field::Model;
            } else {
                wizard.page = Page::Cloud;
                wizard.field = Field::Provider;
            }
        }
        _ => {}
    }
}

fn on_local_key(
    wizard: &mut Wizard,
    key: KeyEvent,
    check_model: &dyn Fn(&str) -> Result<String, String>,
) {
    match key.code {
        KeyCode::Esc => wizard.page = Page::Choose,
        KeyCode::Tab | KeyCode::Down | KeyCode::Up => {
            wizard.field = if wizard.field == Field::Model {
                Field::Download
            } else {
                Field::Model
            };
        }
        KeyCode::Char(' ') if wizard.field == Field::Download => {
            wizard.download_now = !wizard.download_now;
        }
        KeyCode::Enter => match check_model(&wizard.local_model) {
            Ok(url) => {
                wizard.result = Some(SetupChoice::Local {
                    url,
                    download_now: wizard.download_now,
                });
                wizard.page = Page::Done;
            }
            Err(err) => wizard.error = err,
        },
        _ if wizard.field == Field::Model => edit_text(&mut wizard.local_model, key),
        _ => {}
    }
}

fn on_cloud_key(wizard: &mut Wizard, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => wizard.page = Page::Choose,
        KeyCode::Tab | KeyCode::Down => wizard.field = next_cloud_field(wizard.field),
        KeyCode::Up => wizard.field = previous_cloud_field(wizard.field),
        KeyCode::Left if wizard.field == Field::Provider => {
            wizard.provider = (wizard.provider + CLOUD_PROVIDERS.len() - 1) % CLOUD_PROVIDERS.len();
        }
        KeyCode::Right if wizard.field == Field::Provider => {
            wizard.provider = (wizard.provider + 1) % CLOUD_PROVIDERS.len();
        }
        KeyCode::Enter => {
            if wizard.key.trim().is_empty() {
                wizard.error = "Please enter your API key.".to_string();
                wizard.field = Field::Key;
                return;
            }
            wizard.result = Some(SetupChoice::Cloud {
                provider: CLOUD_PROVIDERS[wizard.provider],
                model: wizard.cloud_model.trim().to_string(),
                key: wizard.key.trim().to_string(),
            });
            wizard.page = Page::Done;
        }
        _ if wizard.field == Field::Model => edit_text(&mut wizard.cloud_model, key),
        _ if wizard.field == Field::Key => edit_text(&mut wizard.key, key),
        _ => {}
    }
}

fn next_cloud_field(field: Field) -> Field {
    match field {
        Field::Provider => Field::Model,
        Field::Model => Field::Key,
        _ => Field::Provider,
    }
}

fn previous_cloud_field(field: Field) -> Field {
    match field {
        Field::Key => Field::Model,
        Field::Model => Field::Provider,
        _ => Field::Key,
    }
}

/// Typing and Backspace in a text field. Keys held with Ctrl or Alt are not typed.
fn edit_text(text: &mut String, key: KeyEvent) {
    let plain = key.modifiers == KeyModifiers::NONE || key.modifiers == KeyModifiers::SHIFT;
    match key.code {
        KeyCode::Char(c) if plain => text.push(c),
        KeyCode::Backspace => {
            text.pop();
        }
        _ => {}
    }
}

// ----- Drawing -----

fn draw(frame: &mut Frame, wizard: &Wizard) {
    let [header, body, footer] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Min(10),
        Constraint::Length(2),
    ])
    .areas(frame.area());

    draw_header(frame, header);
    let panel = centered(body, 76);
    match wizard.page {
        Page::Choose => draw_choose(frame, panel, wizard),
        Page::Local => draw_local(frame, panel, wizard),
        Page::Cloud => draw_cloud(frame, panel, wizard),
        Page::Done => draw_done(frame, panel, wizard),
    }
    draw_footer(frame, footer, wizard.page);
}

fn draw_header(frame: &mut Frame, area: Rect) {
    let title = Line::from(vec![
        Span::styled("( ", Style::new().fg(CYAN)),
        Span::styled(
            "o",
            Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" )  ", Style::new().fg(PINK)),
        Span::styled(
            "manwiseOS",
            Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
        ),
    ]);
    let subtitle = Line::styled("An operating system you talk to.", Style::new().fg(GREY));
    let header =
        Paragraph::new(vec![Line::default(), title, subtitle]).alignment(Alignment::Center);
    frame.render_widget(header, area);
}

fn draw_footer(frame: &mut Frame, area: Rect, page: Page) {
    let help = match page {
        Page::Choose => "Up/Down choose   Enter continue   Ctrl+C stop",
        Page::Local => "Tab next field   Space tick the box   Enter save   Esc back",
        Page::Cloud => "Tab next field   Left/Right provider   Enter save   Esc back",
        Page::Done => "Enter start the assistant   Esc back",
    };
    frame.render_widget(
        Paragraph::new(Line::styled(help, Style::new().fg(GREY))).alignment(Alignment::Center),
        area,
    );
}

/// A rounded panel with a title.
fn panel(title: &str) -> Block<'_> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .padding(Padding::new(2, 2, 1, 0))
        .border_style(Style::new().fg(VIOLET))
        .title(Span::styled(
            format!(" {title} "),
            Style::new().fg(Color::White).add_modifier(Modifier::BOLD),
        ))
}

fn draw_choose(frame: &mut Frame, area: Rect, wizard: &Wizard) {
    let options = [
        (
            "Local model",
            "Runs on this computer: private, works offline. 3 GB download.",
        ),
        (
            "Cloud AI",
            "Claude, OpenAI or Gemini with your own API key. Needs internet.",
        ),
    ];
    let mut lines = vec![
        Line::styled(
            "How should the assistant think?",
            Style::new().fg(Color::White),
        ),
        Line::default(),
    ];
    for (index, (name, about)) in options.iter().enumerate() {
        let selected = index == wizard.choice;
        let marker = if selected { "> " } else { "  " };
        let style = if selected {
            Style::new().fg(CYAN).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(Color::White)
        };
        lines.push(Line::from(vec![
            Span::styled(marker, style),
            Span::styled(*name, style),
        ]));
        lines.push(Line::styled(format!("    {about}"), Style::new().fg(GREY)));
        lines.push(Line::default());
    }
    frame.render_widget(Paragraph::new(lines).block(panel("Welcome")), area);
}

fn draw_local(frame: &mut Frame, area: Rect, wizard: &Wizard) {
    let checkbox = if wizard.download_now { "[x]" } else { "[ ]" };
    let lines = vec![
        Line::styled(
            "Which model? A Hugging Face link, or owner/repository/file.gguf.",
            Style::new().fg(Color::White),
        ),
        Line::default(),
        field_line("Model", &wizard.local_model, wizard.field == Field::Model),
        Line::default(),
        field_line(
            "Download",
            &format!("{checkbox} Download it now"),
            wizard.field == Field::Download,
        ),
        Line::default(),
        error_line(&wizard.error),
    ];
    frame.render_widget(Paragraph::new(lines).block(panel("Local model")), area);
}

fn draw_cloud(frame: &mut Frame, area: Rect, wizard: &Wizard) {
    let provider = CLOUD_PROVIDERS[wizard.provider];
    let providers = format!("< {} >", provider_label(provider));
    let model = if wizard.cloud_model.is_empty() && wizard.field != Field::Model {
        format!("{} (default)", provider.default_model())
    } else {
        wizard.cloud_model.clone()
    };
    // The key is never shown; only one star per character.
    let hidden_key = "*".repeat(wizard.key.chars().count());
    let lines = vec![
        Line::styled(
            "Which AI, and your API key for it.",
            Style::new().fg(Color::White),
        ),
        Line::default(),
        field_line("Provider", &providers, wizard.field == Field::Provider),
        Line::default(),
        field_line("Model", &model, wizard.field == Field::Model),
        Line::default(),
        field_line("API key", &hidden_key, wizard.field == Field::Key),
        Line::default(),
        error_line(&wizard.error),
    ];
    frame.render_widget(Paragraph::new(lines).block(panel("Cloud AI")), area);
}

fn draw_done(frame: &mut Frame, area: Rect, wizard: &Wizard) {
    let summary = match &wizard.result {
        Some(SetupChoice::Local {
            download_now: true, ..
        }) => "Local model chosen. It downloads in the background.".to_string(),
        Some(SetupChoice::Local { .. }) => {
            "Local model chosen. It is not downloaded yet.".to_string()
        }
        Some(SetupChoice::Cloud { provider, .. }) => {
            format!(
                "{} chosen. Your key is kept private.",
                provider_label(*provider)
            )
        }
        None => String::new(),
    };
    let lines = vec![
        Line::styled(
            "All set.",
            Style::new().fg(CYAN).add_modifier(Modifier::BOLD),
        ),
        Line::default(),
        Line::styled(summary, Style::new().fg(Color::White)),
        Line::default(),
        Line::styled(
            "To change this later, run: manwise-assistant setup",
            Style::new().fg(GREY),
        ),
    ];
    frame.render_widget(Paragraph::new(lines).block(panel("Done")), area);
}

/// "Label  value" with the focused field highlighted and a cursor after it.
fn field_line<'a>(label: &'a str, value: &str, focused: bool) -> Line<'a> {
    let label_style = if focused {
        Style::new().fg(CYAN).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(GREY)
    };
    let mut value = visible_end(value);
    if focused {
        value.push('_');
    }
    Line::from(vec![
        Span::styled(format!("{label:>9}  "), label_style),
        Span::styled(value, Style::new().fg(Color::White)),
    ])
}

/// A long value shows only its end (with "..." in front), so the part the
/// user is typing stays visible.
fn visible_end(value: &str) -> String {
    let count = value.chars().count();
    if count <= MAX_FIELD_CHARS {
        return value.to_string();
    }
    let end: String = value.chars().skip(count - (MAX_FIELD_CHARS - 3)).collect();
    format!("...{end}")
}

fn error_line(error: &str) -> Line<'_> {
    Line::styled(error, Style::new().fg(PINK))
}

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude (Anthropic)",
        Provider::OpenAi => "OpenAI",
        Provider::Gemini => "Gemini (Google)",
        Provider::Local => "Local",
    }
}

/// A box of `width` columns (or less on small screens) in the middle of `area`.
fn centered(area: Rect, width: u16) -> Rect {
    let width = width.min(area.width);
    let x = area.x + (area.width - width) / 2;
    Rect::new(x, area.y, width, area.height.min(15))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn new_wizard() -> Wizard {
        Wizard {
            page: Page::Choose,
            choice: 0,
            field: Field::Model,
            local_model: "a/b/c.gguf".to_string(),
            cloud_model: String::new(),
            download_now: true,
            provider: 0,
            key: String::new(),
            error: String::new(),
            result: None,
        }
    }

    fn check(model: &str) -> Result<String, String> {
        if model.ends_with(".gguf") {
            Ok(format!("https://x/{model}"))
        } else {
            Err("the model must be a .gguf file".to_string())
        }
    }

    #[test]
    fn local_choice_with_download_unticked() {
        let mut wizard = new_wizard();
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        on_local_key(&mut wizard, press(KeyCode::Tab), &check);
        on_local_key(&mut wizard, press(KeyCode::Char(' ')), &check);
        on_local_key(&mut wizard, press(KeyCode::Enter), &check);

        assert_eq!(wizard.page, Page::Done);
        assert_eq!(
            wizard.result,
            Some(SetupChoice::Local {
                url: "https://x/a/b/c.gguf".to_string(),
                download_now: false
            })
        );
    }

    #[test]
    fn bad_model_shows_an_error_and_stays() {
        let mut wizard = new_wizard();
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        for _ in 0..4 {
            on_local_key(&mut wizard, press(KeyCode::Backspace), &check);
        }
        on_local_key(&mut wizard, press(KeyCode::Enter), &check);

        assert_eq!(wizard.page, Page::Local);
        assert!(wizard.error.contains(".gguf"));
    }

    #[test]
    fn cloud_choice_needs_a_key() {
        let mut wizard = new_wizard();
        on_choose_key(&mut wizard, press(KeyCode::Down));
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        on_cloud_key(&mut wizard, press(KeyCode::Right)); // OpenAI
        on_cloud_key(&mut wizard, press(KeyCode::Enter));
        assert_eq!(wizard.page, Page::Cloud);
        assert_eq!(wizard.field, Field::Key);

        for c in "sk-1".chars() {
            on_cloud_key(&mut wizard, press(KeyCode::Char(c)));
        }
        on_cloud_key(&mut wizard, press(KeyCode::Enter));

        assert_eq!(
            wizard.result,
            Some(SetupChoice::Cloud {
                provider: Provider::OpenAi,
                model: String::new(),
                key: "sk-1".to_string()
            })
        );
    }

    #[test]
    fn going_to_cloud_and_back_keeps_the_local_model() {
        let mut wizard = new_wizard();
        on_choose_key(&mut wizard, press(KeyCode::Down));
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        on_cloud_key(&mut wizard, press(KeyCode::Esc));
        on_choose_key(&mut wizard, press(KeyCode::Up));
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        on_local_key(&mut wizard, press(KeyCode::Enter), &check);

        assert_eq!(
            wizard.result,
            Some(SetupChoice::Local {
                url: "https://x/a/b/c.gguf".to_string(),
                download_now: true
            })
        );
    }

    #[test]
    fn ctrl_keys_are_not_typed() {
        let mut text = String::from("ab");

        edit_text(
            &mut text,
            KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        );
        edit_text(
            &mut text,
            KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT),
        );

        assert_eq!(text, "abC");
    }

    #[test]
    fn long_values_show_their_end() {
        let long = format!("https://huggingface.co/{}/model.gguf", "x".repeat(80));

        let shown = visible_end(&long);

        assert!(shown.starts_with("..."));
        assert!(shown.ends_with("model.gguf"));
        assert_eq!(shown.chars().count(), MAX_FIELD_CHARS);
    }

    #[test]
    fn escape_goes_back() {
        let mut wizard = new_wizard();
        on_choose_key(&mut wizard, press(KeyCode::Enter));
        on_local_key(&mut wizard, press(KeyCode::Esc), &check);

        assert_eq!(wizard.page, Page::Choose);
    }
}
