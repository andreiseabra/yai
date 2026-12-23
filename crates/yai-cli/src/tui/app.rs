//! State of the TUI. It draws nothing and does no I/O: keys and agent events
//! come in, actions and finished text go out.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use yai_core::PastTurn;
use yai_protocol::Usage;
use yai_protocol::{
    Answer, ApprovalId, Decision, Event, Language, PermissionMode, QuestionId, ToolCallId,
};

use super::commands::{self, Command, Menu};
use super::markdown::{printable, visible};
use super::question::QuestionCard;
use super::tools::{self, Task};
use yai_core::workflow::{self, Stage};

/// A code block longer than this goes out in pieces.
const MAX_OPEN_LINES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    None,
    Send(String),
    /// A message for one way of working, after its mode.
    Stage {
        mode: Option<PermissionMode>,
        text: String,
    },
    Interrupt,
    Quit,
    Decide(ApprovalId, Decision),
    Answer(QuestionId, std::collections::BTreeMap<String, Answer>),
    /// A guess of the next prompt is wanted.
    Suggest,
    Mode(PermissionMode),
    /// The user is mentioning a file: the list is wanted.
    Files,
    Shell(String),
    Remember(String),
    /// A command that needs the core.
    Command(Command),
    Turns,
    Rewind {
        index: usize,
        restore: bool,
    },
}

/// Finished text, on its way to the scrollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    You(String),
    Answer(String),
    Note(String),
    Tool {
        summary: String,
        output: String,
        diff: Option<String>,
        is_error: bool,
    },
    Thought {
        seconds: u64,
        text: String,
    },
    /// What a card is about.
    Request {
        summary: String,
        preview: Vec<String>,
        pattern: Option<String>,
    },
    /// The history written out again, everything open.
    Open(Vec<Block>),
}

/// A call waiting for the user (`docs/plano/10-permissoes.md` §3.4).
pub struct Card {
    id: ApprovalId,
    /// The rule offered as "don't ask again".
    pub pattern: Option<String>,
    pub summary: String,
    /// Since it was last drawn for the first time or typed at.
    since: Instant,
    /// Written above the options when it reaches the front.
    request: Option<Block>,
    drawn: bool,
    /// Writing what to do instead.
    pub refusing: Option<String>,
}

/// A longer rule would not fit the card.
const MAX_PATTERN: usize = 200;

/// What Ctrl+R keeps, in bytes of text.
const MAX_HISTORY: usize = 1 << 20;

impl Block {
    fn size(&self) -> usize {
        match self {
            Self::You(text) | Self::Answer(text) | Self::Note(text) => text.len(),
            Self::Tool {
                summary,
                output,
                diff,
                ..
            } => summary.len() + output.len() + diff.as_ref().map_or(0, String::len),
            Self::Thought { text, .. } => text.len(),
            Self::Request { .. } | Self::Open(_) => 0,
        }
    }
}

/// What happened to the suggestions, counted here and nowhere else.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub shown: u32,
    pub accepted: u32,
    pub edited: u32,
    pub dismissed: u32,
}

pub struct App {
    pub language: Language,
    input: String,
    /// Byte position in `input`, always on a character boundary.
    cursor: usize,
    pub busy: bool,
    /// Said on screen while the session asks for no approval.
    pub warning: Option<&'static str>,
    /// Ctrl+C was pressed once.
    pub leaving: bool,
    pending: String,
    finished: Vec<Block>,
    history: VecDeque<Block>,
    kept: usize,
    /// Calls without a result yet, by id.
    calls: Vec<(ToolCallId, String)>,
    /// The calls that are questions to the user.
    asked: Vec<ToolCallId>,
    pub tasks: Vec<Task>,
    thought: Option<(Instant, String)>,
    cards: VecDeque<Card>,
    /// Whether to ask for suggestions, and whether Enter alone takes one.
    pub suggesting: bool,
    pub tab_enter: bool,
    /// The next prompt guessed, shown in the empty box.
    ghost: Option<String>,
    /// Since the guess could be read.
    ghost_since: Option<Instant>,
    /// The suggestion taken into the box, until it is sent.
    taken: Option<String>,
    pub counts: Counts,
    /// The agent's question, open until it is answered or withdrawn.
    question: Option<QuestionCard>,
    /// Keys typed before the card could be read do not answer it.
    pub guard: Duration,
    pub mode: PermissionMode,
    model: String,
    window: Option<u32>,
    context: u32,
    speed: Option<u32>,
    pub server_ready: bool,
    pub loading: bool,
    /// The model could not be loaded: nothing will restart.
    pub broken: bool,
    menu: Option<Menu>,
    /// The files of the `@` being typed, once they arrive.
    files: Option<Vec<String>>,
    /// Where the `@` is whose list was asked for, and whether Esc closed it.
    mention: Option<(usize, bool)>,
    /// Esc was just pressed with nothing to interrupt.
    escaped: bool,
    used: Usage,
    working: Duration,
    since: Option<Instant>,
}

impl App {
    pub fn new(language: Language) -> Self {
        Self {
            language,
            input: String::new(),
            cursor: 0,
            busy: false,
            warning: None,
            leaving: false,
            pending: String::new(),
            finished: Vec::new(),
            history: VecDeque::new(),
            kept: 0,
            asked: Vec::new(),
            calls: Vec::new(),
            tasks: Vec::new(),
            thought: None,
            question: None,
            suggesting: false,
            tab_enter: false,
            ghost: None,
            ghost_since: None,
            taken: None,
            counts: Counts::default(),
            cards: VecDeque::new(),
            guard: Duration::from_millis(600),
            mode: PermissionMode::default(),
            model: String::new(),
            window: None,
            context: 0,
            speed: None,
            server_ready: true,
            loading: false,
            broken: false,
            menu: None,
            files: None,
            mention: None,
            escaped: false,
            used: Usage::default(),
            working: Duration::ZERO,
            since: None,
        }
    }

    pub fn set_mode(&mut self, mode: PermissionMode) {
        self.mode = mode;
        self.warning = warning(mode, self.language);
    }

    /// `name` is the display name; `window` the context size in tokens.
    pub fn set_model(&mut self, name: &str, window: Option<u32>) {
        self.model = printable(name);
        self.window = window.filter(|window| *window > 0);
    }

    pub fn card(&self) -> Option<&Card> {
        self.cards.front()
    }

    pub fn question(&self) -> Option<&QuestionCard> {
        self.question.as_ref()
    }

    pub fn ghost(&self) -> Option<&str> {
        self.ghost.as_deref()
    }

    /// The guess arrived; it is shown only if nothing else is going on.
    pub fn suggestion(&mut self, text: Option<String>) {
        let quiet = !self.busy
            && self.input.is_empty()
            && self.cards.is_empty()
            && self.question.is_none()
            && self.menu.is_none();
        if let Some(text) = text.filter(|_| quiet) {
            self.counts.shown += 1;
            self.ghost = Some(text);
            self.ghost_since = None;
        }
    }

    fn dismiss(&mut self) {
        if self.ghost.take().is_some() {
            self.counts.dismissed += 1;
        }
    }

    /// The conversation or the box is being thrown away.
    fn forget_guess(&mut self) {
        self.dismiss();
        self.taken = None;
    }

    /// Into the box, where it can be edited; sending is another key.
    fn accept(&mut self) {
        if let Some(text) = self.ghost.take() {
            self.counts.accepted += 1;
            self.cursor = text.len();
            self.taken = Some(text.clone());
            self.input = text;
        }
    }

    /// Model, mode, share of the window, speed and server.
    pub fn status(&self) -> (String, &'static str, String) {
        let before = match self.model.as_str() {
            "" => String::new(),
            name => format!("{name} · "),
        };
        let mut after = String::new();
        if let Some(window) = self.window {
            let used = u64::from(self.context) * 100 / u64::from(window);
            let label = self.text("contexto", "context");
            after.push_str(&format!(" · {label} {used}%"));
        }
        if let Some(speed) = self.speed {
            after.push_str(&format!(" · {speed} tok/s"));
        }
        let server = match self.server_ready {
            _ if self.loading => self.text("carregando o modelo", "loading the model"),
            _ if self.broken => self.text("modelo não carregado", "model not loaded"),
            true => self.text("pronto", "ready"),
            false => self.text("reiniciando", "restarting"),
        };
        after.push_str(&format!(" · {server}"));
        (before, mode_name(self.mode, self.language), after)
    }

    /// In full above the options, where nothing is cut.
    fn show_request(&mut self) {
        if let Some(block) = self.cards.front_mut().and_then(|c| c.request.take()) {
            self.finished.push(block);
        }
    }

    /// The screen was drawn: the card can be read from now on.
    pub fn drawn(&mut self) {
        if self.ghost.is_some() {
            self.ghost_since.get_or_insert_with(Instant::now);
        }
        if let Some(card) = &mut self.question
            && !card.drawn
        {
            card.drawn = true;
            card.since = Instant::now();
        }
        if let Some(card) = self.cards.front_mut()
            && !card.drawn
        {
            card.drawn = true;
            card.since = Instant::now();
        }
    }

    fn answer_card(&mut self, decision: Decision) -> Action {
        match self.cards.pop_front() {
            Some(card) => {
                if let Some(next) = self.cards.front_mut() {
                    next.since = Instant::now();
                }
                self.show_request();
                Action::Decide(card.id, decision)
            }
            None => Action::None,
        }
    }

    fn card_key(&mut self, key: KeyEvent) -> Action {
        let guard = self.guard;
        let Some(card) = self.cards.front_mut() else {
            return Action::None;
        };
        if key.code == KeyCode::Esc {
            return Action::Interrupt;
        }
        if let Some(text) = &mut card.refusing {
            match key.code {
                KeyCode::Char(c) => text.push_str(&printable(c.encode_utf8(&mut [0; 4]))),
                KeyCode::Backspace => {
                    text.pop();
                }
                KeyCode::Enter => {
                    let instruction = Some(text.trim().to_owned()).filter(|t| !t.is_empty());
                    return self.answer_card(Decision::Deny { instruction });
                }
                _ => {}
            }
            return Action::None;
        }
        // Whoever is still typing has not read it: the wait starts over.
        if card.since.elapsed() < guard {
            card.since = Instant::now();
            return Action::None;
        }
        match key.code {
            KeyCode::Char('1') => self.answer_card(Decision::AllowOnce),
            KeyCode::Char('2') => match card.pattern.clone() {
                Some(pattern) => self.answer_card(Decision::AllowAlways { pattern }),
                None => Action::None,
            },
            KeyCode::Char('3') => {
                card.refusing = Some(String::new());
                Action::None
            }
            _ => Action::None,
        }
    }

    pub fn text<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        match self.language {
            Language::PtBr => pt,
            Language::En => en,
        }
    }

    pub fn input(&self) -> (&str, usize) {
        (&self.input, self.cursor)
    }

    /// The part of the answer still being written.
    pub fn pending(&self) -> &str {
        &self.pending
    }

    pub fn take_finished(&mut self) -> Vec<Block> {
        std::mem::take(&mut self.finished)
    }

    pub fn paste(&mut self, text: &str) {
        // A paste never answers a card; it may be the instruction of a refusal.
        if let Some(card) = self.cards.front_mut() {
            if let Some(all) = &mut card.refusing {
                all.push_str(&printable(text).replace('\n', " "));
            }
            return;
        }
        if let Some(card) = &mut self.question {
            card.type_text(&printable(text));
            return;
        }
        self.dismiss();
        // The list was about what was there before; typing rebuilds it.
        if matches!(self.menu, Some(Menu::Files { .. })) {
            self.menu = None;
        }
        let text = printable(&text.replace("\r\n", "\n").replace('\r', "\n"));
        self.input.insert_str(self.cursor, &text);
        self.cursor += text.len();
    }

    /// Starts a turn with `text`, as if it had been typed and sent.
    pub fn menu(&self) -> Option<&Menu> {
        self.menu.as_ref()
    }

    /// The `@word` the cursor ends, and where it starts.
    fn mentioning(&self) -> Option<(usize, &str)> {
        let before = &self.input[..self.cursor];
        let start = before.rfind(char::is_whitespace).map_or(0, |i| {
            i + before[i..].chars().next().map_or(1, char::len_utf8)
        });
        let query = before[start..].strip_prefix('@')?;
        Some((start, query))
    }

    pub fn set_files(&mut self, mut files: Vec<String>) {
        // A mention ends at a space, so these could not be written.
        files.retain(|path| !path.contains(char::is_whitespace));
        self.files = Some(files);
        self.matching();
    }

    /// Opens, narrows or closes the list of files for what is typed.
    fn matching(&mut self) -> Action {
        let Some((start, query)) = self.mentioning().map(|(s, q)| (s, q.to_owned())) else {
            self.mention = None;
            self.files = None;
            if matches!(self.menu, Some(Menu::Files { .. })) {
                self.menu = None;
            }
            return Action::None;
        };
        match self.mention {
            Some((at, closed)) if at == start => {
                if !closed && let Some(all) = &self.files {
                    let matches = commands::search(all, &query);
                    self.menu = (!matches.is_empty()).then_some(Menu::Files {
                        matches,
                        selected: 0,
                    });
                }
                Action::None
            }
            _ => {
                self.mention = Some((start, false));
                self.files = None;
                self.menu = None;
                Action::Files
            }
        }
    }

    /// Keys the open list takes; `None` leaves them to the input.
    fn menu_key(&mut self, key: KeyEvent) -> Option<Action> {
        match self.menu.as_mut()? {
            Menu::Files { matches, selected } => {
                let last = matches.len().saturating_sub(1);
                match key.code {
                    KeyCode::Up => *selected = selected.saturating_sub(1),
                    KeyCode::Down => *selected = (*selected + 1).min(last),
                    KeyCode::Tab | KeyCode::Enter => {
                        let path = matches.get(*selected)?.clone();
                        let start = self.mention?.0;
                        self.input
                            .replace_range(start..self.cursor, &format!("@{path} "));
                        self.cursor = start + path.len() + 2;
                        self.menu = None;
                        self.matching();
                    }
                    KeyCode::Esc => {
                        self.menu = None;
                        if let Some(mention) = &mut self.mention {
                            mention.1 = true;
                        }
                    }
                    _ => return None,
                }
                Some(Action::None)
            }
            Menu::Turns { turns, selected } => {
                match key.code {
                    KeyCode::Up => *selected = selected.saturating_sub(1),
                    KeyCode::Down => *selected = (*selected + 1).min(turns.len().saturating_sub(1)),
                    KeyCode::Enter => {
                        let index = *selected;
                        let files = turns.get(index)?.files.clone();
                        if files.is_empty() {
                            self.menu = None;
                            return Some(Action::Rewind {
                                index,
                                restore: false,
                            });
                        }
                        self.menu = Some(Menu::Confirm { index, files });
                    }
                    KeyCode::Esc => self.menu = None,
                    _ => {}
                }
                Some(Action::None)
            }
            Menu::Confirm { index, .. } => {
                let index = *index;
                let restore = match key.code {
                    KeyCode::Char('1') => true,
                    KeyCode::Char('2') => false,
                    KeyCode::Esc => {
                        self.menu = None;
                        return Some(Action::None);
                    }
                    _ => return Some(Action::None),
                };
                self.menu = None;
                Some(Action::Rewind { index, restore })
            }
        }
    }

    pub fn set_turns(&mut self, turns: Vec<PastTurn>) {
        match turns.len().checked_sub(1) {
            Some(selected) => self.menu = Some(Menu::Turns { turns, selected }),
            None => {
                self.note(self.text("Não há mensagem para voltar.", "No message to go back to."))
            }
        }
    }

    /// The conversation is now before `text`, which is ready to be edited.
    pub fn went_back(&mut self, text: &str) {
        self.forget_guess();
        self.note(self.text(
            "Voltei para antes desta mensagem; o que está acima dela continua valendo.",
            "Back to before this message; what is above it still holds.",
        ));
        self.input = text.to_owned();
        self.cursor = self.input.len();
        self.tasks.clear();
    }

    pub fn note(&mut self, text: &str) {
        self.push(Block::Note(printable(text)));
    }

    /// The end of a command the user ran.
    pub fn shell_done(&mut self, output: &str, failed: bool) {
        self.busy = false;
        let mark = if failed { "✗ " } else { "" };
        self.note(&format!("{mark}{output}"));
    }

    /// A new conversation starts here.
    pub fn cleared(&mut self) {
        self.forget_guess();
        self.context = 0;
        self.speed = None;
        self.used = Usage::default();
        self.working = Duration::ZERO;
        self.tasks.clear();
        self.note(self.text("── conversa nova ──", "── new conversation ──"));
    }

    pub fn compacted(&mut self, sizes: Option<(u32, u32)>) {
        let note = match (sizes, self.language) {
            (Some((before, after)), Language::PtBr) => {
                format!("Conversa resumida para caber no contexto: ~{before} → ~{after} tokens.")
            }
            (Some((before, after)), Language::En) => {
                format!("Conversation summarised to fit the context: ~{before} → ~{after} tokens.")
            }
            (None, Language::PtBr) => "Ainda não há o que resumir.".to_owned(),
            (None, Language::En) => "There is nothing to summarise yet.".to_owned(),
        };
        if let Some((_, after)) = sizes {
            self.context = after;
        }
        self.note(&note);
    }

    pub fn context_report(&mut self, used: yai_core::ContextUse) {
        let parts = [
            used.total(),
            used.window,
            used.system,
            used.conversation,
            used.tool_results,
        ];
        let [total, window, system, conversation, results] = parts;
        // The server counts exactly; before the first answer only the estimate.
        let real = self.context.max(total);
        let mut text = match self.language {
            Language::PtBr => format!(
                "~{real} de {window} tokens. Instruções {system}, conversa {conversation}, saídas de ferramentas {results} (estimativas)."
            ),
            Language::En => format!(
                "~{real} of {window} tokens. Instructions {system}, conversation {conversation}, tool output {results} (estimates)."
            ),
        };
        if used.limit > 0 {
            text.push_str(&match self.language {
                Language::PtBr => format!(" Resumo automático perto de {}.", used.limit),
                Language::En => format!(" Compacts by itself near {}.", used.limit),
            });
        }
        self.note(&text);
    }

    /// Words the request for a way of working and sends it.
    fn stage(&mut self, stage: Stage, request: &str) -> Action {
        if self.busy {
            let wait = self.text("Espere o turno terminar.", "Wait for the turn to end.");
            self.note(wait);
            return Action::None;
        }
        let (mode, text) = workflow::start(stage, request, self.language, self.mode);
        if let Some(mode) = mode {
            self.set_mode(mode);
        }
        self.since = Some(Instant::now());
        self.busy = true;
        Action::Stage { mode, text }
    }

    fn command(&mut self, command: Option<Command>, argument: &str) -> Action {
        let text = match command {
            None => self
                .text(
                    "Comando desconhecido. Veja /ajuda.",
                    "Unknown command. See /help.",
                )
                .to_owned(),
            Some(Command::Soon) => self.text("Disponível em breve.", "Coming soon.").to_owned(),
            Some(Command::Help) => commands::help(self.language),
            Some(Command::Model) => match self.model.as_str() {
                "" => self.text("Sem modelo.", "No model.").to_owned(),
                name => name.to_owned(),
            },
            Some(Command::Plan) if !argument.is_empty() => {
                return self.stage(Stage::Plan, argument);
            }
            Some(Command::Explore) if argument.is_empty() => {
                self.set_mode(PermissionMode::Plan);
                return Action::Mode(PermissionMode::Plan);
            }
            Some(Command::Explore) => return self.stage(Stage::Explore, argument),
            Some(Command::Implement) => return self.stage(Stage::Implement, argument),
            Some(Command::Review) => return self.stage(Stage::Review, argument),
            Some(Command::Plan) => {
                self.set_mode(PermissionMode::Plan);
                return Action::Mode(PermissionMode::Plan);
            }
            Some(Command::Mode) => {
                let mode = match argument.to_lowercase().as_str() {
                    "manual" => PermissionMode::Manual,
                    "edicoes" | "edições" | "edits" => PermissionMode::AcceptEdits,
                    "planejar" | "plan" => PermissionMode::Plan,
                    "automatico" | "automático" | "auto" => PermissionMode::Auto,
                    _ => {
                        let how = self.text(
                            "Use /modo manual, edicoes, planejar ou automatico (ou Shift+Tab).",
                            "Use /mode manual, edits, plan or auto (or Shift+Tab).",
                        );
                        self.note(how);
                        return Action::None;
                    }
                };
                self.set_mode(mode);
                return Action::Mode(mode);
            }
            Some(Command::Permissions) => {
                let mode = mode_name(self.mode, self.language);
                let rules = self.text(
                    "Regras: .yai/settings.json, .yai/settings.local.json e a pasta da Yai.",
                    "Rules: .yai/settings.json, .yai/settings.local.json and Yai's folder.",
                );
                format!("{mode}. {rules}")
            }
            Some(Command::Usage) => {
                let used = self.used;
                let (input, output) = (used.input, used.output);
                let speed = self.speed.map_or_else(|| "–".into(), |s| s.to_string());
                let seconds = self.working.as_secs();
                let c = self.counts;
                let guesses = match self.language {
                    _ if c.shown == 0 => String::new(),
                    Language::PtBr => format!(
                        "\nSugestões: {} mostradas, {} aceitas, {} editadas, {} descartadas",
                        c.shown, c.accepted, c.edited, c.dismissed
                    ),
                    Language::En => format!(
                        "\nSuggestions: {} shown, {} accepted, {} edited, {} dismissed",
                        c.shown, c.accepted, c.edited, c.dismissed
                    ),
                };
                let line = match self.language {
                    Language::PtBr => format!(
                        "{input} tokens de entrada, {output} de saída · {speed} tok/s · {seconds} s trabalhando"
                    ),
                    Language::En => format!(
                        "{input} input tokens, {output} output · {speed} tok/s · {seconds} s working"
                    ),
                };
                line + &timing(used, self.language) + &guesses
            }
            Some(Command::Exit) => return Action::Quit,
            Some(
                core @ (Command::Memory
                | Command::Agents
                | Command::Mcp
                | Command::Clear
                | Command::Undo
                | Command::Context
                | Command::Compact),
            ) => {
                return Action::Command(core);
            }
        };
        self.note(&text);
        Action::None
    }

    pub fn submit(&mut self, text: String) -> Action {
        self.dismiss();
        if let Some(taken) = self.taken.take()
            && taken != text
        {
            self.counts.edited += 1;
        }
        self.menu = None;
        self.mention = None;
        self.files = None;
        let line = text.trim();
        if let Some((command, argument)) = commands::parse(line) {
            self.push(Block::You(printable(line)));
            return self.command(command, argument);
        }
        // Only a single line: a pasted script or heading is a message.
        if !line.contains('\n') {
            if let Some(command) = line.strip_prefix('!').map(str::trim)
                && !command.is_empty()
            {
                self.busy = true;
                self.push(Block::You(visible(line)));
                return Action::Shell(command.to_owned());
            }
            if let Some(memory) = line.strip_prefix('#').map(str::trim)
                && !memory.is_empty()
            {
                self.push(Block::You(printable(line)));
                return Action::Remember(memory.to_owned());
            }
        }
        self.since = Some(Instant::now());
        self.busy = true;
        self.push(Block::You(printable(&text)));
        Action::Send(text)
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if control && key.code == KeyCode::Char('c') {
            if self.leaving {
                return Action::Quit;
            }
            self.leaving = true;
            self.forget_guess();
            // With a question open, Esc skips it: this is what stops the turn.
            if self.question.is_some() && self.busy {
                return Action::Interrupt;
            }
            self.menu = None;
            self.mention = None;
            self.files = None;
            self.input.clear();
            self.cursor = 0;
            return Action::None;
        }
        self.leaving = false;
        let escaped = std::mem::take(&mut self.escaped);
        if key.code == KeyCode::BackTab {
            let next = match self.mode {
                PermissionMode::Manual => PermissionMode::AcceptEdits,
                PermissionMode::AcceptEdits => PermissionMode::Plan,
                PermissionMode::Plan => PermissionMode::Auto,
                _ => PermissionMode::Manual,
            };
            self.set_mode(next);
            return Action::Mode(next);
        }
        if !self.cards.is_empty() && !control {
            return self.card_key(key);
        }
        if let Some(card) = &mut self.question
            && !control
        {
            // Whoever is still typing has not read it: the wait starts over.
            if card.since.elapsed() < self.guard {
                card.since = Instant::now();
                return Action::None;
            }
            return match card.key(key.code, key.modifiers) {
                Some(answers) => Action::Answer(card.id.clone(), answers),
                None => Action::None,
            };
        }
        if control && key.code == KeyCode::Char('r') {
            if !self.history.is_empty() {
                let all = self.history.iter().cloned().collect();
                self.finished.push(Block::Open(all));
            }
            return Action::None;
        }
        if let Some(action) = self.menu_key(key) {
            return action;
        }
        if self.ghost.is_some() && self.input.is_empty() {
            match key.code {
                KeyCode::Tab | KeyCode::Right => {
                    self.accept();
                    return Action::None;
                }
                KeyCode::Enter if self.tab_enter && key.modifiers.is_empty() => {
                    // Sent only once it could have been read.
                    let read = self
                        .ghost_since
                        .is_some_and(|at| at.elapsed() >= self.guard);
                    if !read {
                        return Action::None;
                    }
                    self.accept();
                    self.cursor = 0;
                    let text = std::mem::take(&mut self.input);
                    return self.submit(text);
                }
                KeyCode::Char(_) => self.dismiss(),
                _ => {}
            }
        }
        if key.code == KeyCode::Esc && !self.busy && self.input.is_empty() {
            self.escaped = !escaped;
            return match escaped {
                true => Action::Turns,
                false => Action::None,
            };
        }
        let before = self.input[..self.cursor].chars().next_back();
        let after = self.input[self.cursor..].chars().next();
        let line_start = self.input[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
        let line_end = self.input[self.cursor..]
            .find('\n')
            .map_or(self.input.len(), |i| self.cursor + i);
        match key.code {
            KeyCode::Enter
                if key
                    .modifiers
                    .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT) =>
            {
                self.paste("\n");
            }
            KeyCode::Enter if before == Some('\\') => {
                self.cursor -= 1;
                self.input.remove(self.cursor);
                self.paste("\n");
            }
            KeyCode::Enter if !self.busy && !self.input.trim().is_empty() => {
                self.cursor = 0;
                let text = std::mem::take(&mut self.input);
                return self.submit(text);
            }
            // Ctrl+J is what some terminals send for Shift+Enter.
            KeyCode::Char('j') if control => self.paste("\n"),
            // AltGr arrives as Ctrl+Alt on Windows.
            KeyCode::Char(c) if !control || key.modifiers.contains(KeyModifiers::ALT) => {
                self.paste(c.encode_utf8(&mut [0; 4]))
            }
            KeyCode::Backspace => {
                if let Some(c) = before {
                    self.cursor -= c.len_utf8();
                    self.input.remove(self.cursor);
                }
            }
            KeyCode::Delete if after.is_some() => {
                self.input.remove(self.cursor);
            }
            KeyCode::Left => self.cursor -= before.map_or(0, char::len_utf8),
            KeyCode::Right => self.cursor += after.map_or(0, char::len_utf8),
            KeyCode::Home => self.cursor = line_start,
            KeyCode::End => self.cursor = line_end,
            KeyCode::Up if line_start > 0 => {
                let column = self.input[line_start..self.cursor].chars().count();
                let above = self.input[..line_start - 1]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                self.cursor = column_in(&self.input, above, line_start - 1, column);
            }
            KeyCode::Down if line_end < self.input.len() => {
                let column = self.input[line_start..self.cursor].chars().count();
                let below = line_end + 1;
                let end = self.input[below..]
                    .find('\n')
                    .map_or(self.input.len(), |i| below + i);
                self.cursor = column_in(&self.input, below, end, column);
            }
            KeyCode::Esc if self.busy => return Action::Interrupt,
            _ => {}
        }
        self.matching()
    }

    /// Finished text: to the scrollback now, and to the history.
    fn push(&mut self, block: Block) {
        self.kept += block.size();
        self.history.push_back(block.clone());
        while self.kept > MAX_HISTORY && self.history.len() > 1 {
            if let Some(old) = self.history.pop_front() {
                self.kept -= old.size();
            }
        }
        self.finished.push(block);
    }

    /// The thinking is over when anything else arrives.
    fn end_thought(&mut self) {
        if let Some((since, text)) = self.thought.take() {
            let seconds = since.elapsed().as_secs();
            self.push(Block::Thought {
                seconds,
                text: printable(&text),
            });
        }
    }

    /// What is written so far goes out before something else is shown.
    fn end_text(&mut self) {
        self.end_thought();
        if !self.pending.trim().is_empty() {
            let rest = std::mem::take(&mut self.pending);
            self.push(Block::Answer(rest));
        }
        self.pending.clear();
    }

    pub fn event(&mut self, event: Event) -> Action {
        match event {
            Event::Reasoning { text } => {
                let (_, all) = self
                    .thought
                    .get_or_insert_with(|| (Instant::now(), String::new()));
                if all.len() < MAX_HISTORY {
                    all.push_str(&text);
                }
            }
            Event::ToolCall { call } => {
                self.end_text();
                if call.name == "todo_write"
                    && let Some(tasks) = tools::tasks(&call)
                {
                    self.tasks = tasks;
                }
                // The question and its answer are shown as such.
                if call.name == "ask_user" {
                    self.asked.push(call.id.clone());
                }
                let summary = tools::summary(&call, self.language);
                self.calls.push((call.id, summary));
            }
            Event::QuestionRequested { request } => {
                self.end_text();
                let card = QuestionCard::new(request.question_id, request.questions);
                let asked = card.transcript(self.language);
                self.push(Block::Note(asked));
                self.question = Some(card);
            }
            Event::QuestionAnswered {
                question_id,
                answers,
            } => {
                if let Some(card) = self.question.take_if(|c| c.id == question_id) {
                    let said = card.summary(&answers, self.language);
                    self.push(Block::You(said));
                }
            }
            Event::QuestionCancelled { question_id } => {
                drop(self.question.take_if(|c| c.id == question_id));
            }
            Event::ToolResult { result }
                if !result.is_error && self.asked.contains(&result.call_id) =>
            {
                self.calls.retain(|(id, _)| *id != result.call_id);
            }
            Event::ToolResult { result } => {
                let found = self.calls.iter().position(|(id, _)| *id == result.call_id);
                let summary = found.map_or_else(String::new, |i| self.calls.remove(i).1);
                self.push(Block::Tool {
                    summary,
                    output: printable(&result.content),
                    diff: result.diff.as_deref().map(printable),
                    is_error: result.is_error,
                });
            }
            Event::ApprovalNeeded { request } => {
                self.end_text();
                let summary = visible(&tools::summary(&request.call, self.language));
                // A rule that cannot be shown exactly, and in full, is not offered.
                let pattern = request
                    .allow_always_pattern
                    .filter(|p| p.chars().count() <= MAX_PATTERN && visible(p) == *p);
                let block = Block::Request {
                    summary: summary.clone(),
                    preview: tools::preview(&request.call),
                    pattern: pattern.clone(),
                };
                self.cards.push_back(Card {
                    id: request.id,
                    pattern,
                    summary,
                    since: Instant::now(),
                    request: Some(block),
                    drawn: false,
                    refusing: None,
                });
                self.show_request();
            }
            Event::Progress {
                context_tokens,
                tokens_per_second,
            } => {
                self.context = context_tokens;
                self.speed = tokens_per_second.or(self.speed);
            }
            Event::Compacted {
                before_tokens,
                after_tokens,
            } => self.compacted(Some((before_tokens, after_tokens))),
            Event::PermissionDenied { call } => {
                let what = tools::summary(&call, self.language);
                let why = self.text("negado pelas permissões", "denied by the permissions");
                let note = format!("{what}: {why}");
                self.push(Block::Note(note));
            }
            Event::Token { text } => {
                self.end_thought();
                self.pending.push_str(&text);
                self.commit_complete();
            }
            Event::Result {
                truncated, usage, ..
            } => {
                self.used += usage;
                self.end_turn();
                if truncated {
                    let note = self.text(
                        "(resposta cortada no limite de tokens)",
                        "(answer cut at the token limit)",
                    );
                    self.push(Block::Note(note.to_owned()));
                } else if self.suggesting && self.input.is_empty() {
                    return Action::Suggest;
                }
            }
            Event::Interrupted => {
                self.end_turn();
                let note = self.text("interrompido", "interrupted").to_owned();
                self.push(Block::Note(note));
            }
            Event::Error { message, .. } => {
                self.end_turn();
                self.push(Block::Note(format!("✗ {}", printable(&message))));
            }
            // For interfaces that show a call being written, or queue messages.
            Event::ToolPreparing { .. }
            | Event::UserMessage { .. }
            | Event::QueuedDropped { .. }
            | Event::Discarded => {}
        }
        Action::None
    }

    fn end_turn(&mut self) {
        self.busy = false;
        if let Some(since) = self.since.take() {
            self.working += since.elapsed();
        }
        self.end_text();
        self.calls.clear();
        self.asked.clear();
        self.cards.clear();
        self.question = None;
    }

    /// Moves whole blocks out of the open text, so it stays small.
    fn commit_complete(&mut self) {
        let mut fence: Option<Fence> = None;
        // Where the last blank line ended, until what follows it is known.
        let mut blank = None;
        let (mut at, mut cut, mut lines, mut list) = (0, 0, 0, false);
        for line in self.pending.split_inclusive('\n') {
            let complete = line.ends_with('\n');
            if let Some(open) = &fence {
                if !complete {
                    break;
                }
                at += line.len();
                if open.closes(line) {
                    fence = None;
                    cut = at;
                } else {
                    lines += 1;
                }
                continue;
            }
            if line.trim().is_empty() {
                if !complete {
                    break;
                }
                at += line.len();
                blank = Some(at);
                continue;
            }
            // A list or an indented line may continue what is above the blank.
            let item = is_item(line);
            if !complete && list && line.chars().all(|c| c.is_ascii_digit()) {
                break;
            }
            if let Some(end) = blank.take()
                && !line.starts_with([' ', '\t'])
                && !(list && item)
            {
                cut = end;
                list = false;
                lines = 0;
            }
            if !complete {
                break;
            }
            list |= item;
            lines += 1;
            fence = Fence::open(line, at);
            at += line.len();
        }
        if cut > 0 {
            let done: String = self.pending.drain(..cut).collect();
            // A lone blank line would only add space on screen.
            if !done.trim().is_empty() {
                self.push(Block::Answer(done));
            }
        } else if lines > MAX_OPEN_LINES {
            match fence {
                // Close this piece and reopen the fence for the rest.
                Some(Fence { start, marker }) => {
                    let header = self.pending[start..]
                        .split_inclusive('\n')
                        .next()
                        .unwrap_or_default()
                        .to_owned();
                    let done = format!("{}{marker}\n", &self.pending[..at]);
                    self.pending.replace_range(..at, &header);
                    self.push(Block::Answer(done));
                }
                None => {
                    let done = self.pending.drain(..at).collect();
                    self.push(Block::Answer(done));
                }
            }
        }
    }

    /// Before leaving: what was being written is kept.
    pub fn close(&mut self) {
        self.end_turn();
    }

    /// A key that arrived glued to others, as a paste does where the terminal
    /// does not mark it: there, Enter is part of the text.
    pub fn pasted_key(&mut self, key: KeyEvent) -> Action {
        if let Some(card) = self.cards.front_mut() {
            card.since = Instant::now();
            if let (Some(text), KeyCode::Char(c)) = (&mut card.refusing, key.code) {
                text.push_str(&printable(c.encode_utf8(&mut [0; 4])));
            }
            return Action::None;
        }
        if let Some(card) = &mut self.question {
            card.since = Instant::now();
            if let KeyCode::Char(c) = key.code {
                card.type_text(&printable(c.encode_utf8(&mut [0; 4])));
            }
            return Action::None;
        }
        // A Tab or an arrow inside a paste takes no suggestion.
        self.dismiss();
        if key.code == KeyCode::Enter {
            self.paste("\n");
            return Action::None;
        }
        self.key(key)
    }
}

/// An open code block: where it starts and what closes it.
struct Fence {
    start: usize,
    marker: String,
}

impl Fence {
    fn open(line: &str, start: usize) -> Option<Self> {
        let text = line.trim_start_matches(' ');
        let c = text.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let length = text.len() - text.trim_start_matches(c).len();
        // Backticks after the run make it inline code, not a fence.
        let inline = c == '`' && text[length..].contains('`');
        (line.len() - text.len() < 4 && length >= 3 && !inline).then(|| Self {
            start,
            marker: c.to_string().repeat(length),
        })
    }

    fn closes(&self, line: &str) -> bool {
        let text = line.trim();
        line.len() - line.trim_start_matches(' ').len() < 4
            && text.starts_with(&self.marker)
            && text.chars().all(|c| self.marker.starts_with(c))
    }
}

fn is_item(line: &str) -> bool {
    let after_number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    match after_number.len() < line.len() {
        true => after_number.starts_with(['.', ')']),
        false => line.starts_with(['-', '*', '+']),
    }
}

/// The modes that run things without asking (`docs/plano/10-permissoes.md` §2).
pub fn warning(mode: PermissionMode, language: Language) -> Option<&'static str> {
    let (pt, en) = match mode {
        PermissionMode::FullAccess => (
            "⚠ ACESSO TOTAL: comandos rodam sem perguntar",
            "⚠ FULL ACCESS: commands run without asking",
        ),
        PermissionMode::Auto => (
            "⚠ Automático: ações rodam sem perguntar",
            "⚠ Auto: actions run without asking",
        ),
        _ => return None,
    };
    Some(match language {
        Language::PtBr => pt,
        Language::En => en,
    })
}

pub fn mode_name(mode: PermissionMode, language: Language) -> &'static str {
    let (pt, en) = match mode {
        PermissionMode::Plan => ("Planejar", "Plan"),
        PermissionMode::Manual => ("Manual", "Manual"),
        PermissionMode::AcceptEdits => ("Aceitar edições", "Accept edits"),
        PermissionMode::Auto => ("Automático", "Auto"),
        PermissionMode::DontAsk => ("Não perguntar", "Don't ask"),
        PermissionMode::FullAccess => ("Acesso total", "Full access"),
    };
    match language {
        Language::PtBr => pt,
        Language::En => en,
    }
}

/// Position of the `column`-th character of the line in `start..end`.
fn column_in(text: &str, start: usize, end: usize, column: usize) -> usize {
    text[start..end]
        .char_indices()
        .nth(column)
        .map_or(end, |(i, _)| start + i)
}

/// What the server reported about its own work; empty when it says nothing.
fn timing(used: Usage, language: Language) -> String {
    let per_second = |tokens: u64, ms: u64| (ms > 0).then(|| tokens * 1000 / ms);
    let read = per_second(used.input.saturating_sub(used.cached), used.prompt_ms);
    let written = per_second(used.output, used.output_ms);
    let (Some(read), Some(written)) = (read, written) else {
        return String::new();
    };
    let cached = used.cached;
    match language {
        Language::PtBr => format!(
            "\n{cached} tokens reaproveitados do cache · leitura {read} tok/s · escrita {written} tok/s"
        ),
        Language::En => format!(
            "\n{cached} tokens reused from the cache · reading {read} tok/s · writing {written} tok/s"
        ),
    }
}
