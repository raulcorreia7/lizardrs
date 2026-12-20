//! Faithful port of Python `lizard_languages/rubylike.py` (`RubylikeStateMachine`)
//! plus `RubyReader.preprocess` line-end callback semantics, operating on the
//! zero-allocation `TokenBuf` stream.

use crate::domain::context::AnalysisContext;
use crate::lex::buf::{FLAG_MEMBER_NAME, TokenBuf};
use crate::lex::scan::has_byte;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RState {
    Global,
    Def,
    DefContinue,
    DefClassMethod,
    DefParameters,
    Endless,
    It,
    ItExample,
    ForWhile,
    EndlessLoop,
    If,
    EmbeddedDoc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Callback {
    None,
    EndDef,
    EndlessValue,
}

#[derive(Clone, Debug)]
struct Frame {
    id: u64,
    state: RState,
    last_token: Option<usize>,
    on_exit: Callback,
    br_count: i64,
    name_on_def_line: bool,
    loop_br_count: usize,
    touched: bool,
}

impl Frame {
    fn new(id: u64, state: RState, on_exit: Callback) -> Self {
        Self {
            id,
            state,
            last_token: None,
            on_exit,
            br_count: 0,
            name_on_def_line: true,
            loop_br_count: 0,
            touched: false,
        }
    }
}

enum Flow {
    Done,
    Reprocess(RState),
    Push {
        child_state: RState,
        callback: Callback,
        process_token: bool,
    },
    Exit,
}

struct Runner<'a> {
    ctx: &'a mut AnalysisContext,
    buf: &'a TokenBuf,
    source: &'a str,
    frames: Vec<Frame>,
    next_id: u64,
    end_at_line: Option<u64>,
}

#[inline]
fn text_at<'a>(buf: &'a TokenBuf, source: &'a str, idx: usize) -> &'a str {
    buf.text(source, buf.tokens[idx])
}

#[inline]
fn is_block_keyword(text: &str) -> bool {
    matches!(
        text,
        "begin" | "do" | "class" | "module" | "case" | "{" | "${"
    )
}

#[inline]
fn is_loop_keyword(text: &str) -> bool {
    matches!(text, "while" | "until" | "for")
}

fn ends_value(buf: &TokenBuf, source: &str, idx: usize) -> bool {
    let tok = buf.tokens[idx];
    if tok.flag(FLAG_MEMBER_NAME) {
        return true;
    }
    let text = text_at(buf, source, idx);
    if matches!(
        text,
        "and"
            | "or"
            | "not"
            | "then"
            | "else"
            | "elsif"
            | "do"
            | "begin"
            | "ensure"
            | "case"
            | "when"
            | "in"
            | "if"
            | "unless"
            | "while"
            | "until"
            | "for"
    ) {
        return false;
    }
    let Some(end) = text.chars().last() else {
        return false;
    };
    let char_count = text.chars().count();
    end.is_alphanumeric()
        || matches!(end, '_' | ')' | ']' | '}' | '"' | '\'' | '`')
        || (char_count > 1 && (matches!(end, '?' | '!' | '/') || matches!(text, ":*" | ":**")))
        || (text.starts_with('%') && char_count > 2)
}

fn next_significant<'a>(buf: &'a TokenBuf, source: &'a str, start: usize) -> Option<usize> {
    (start..buf.tokens.len()).find(|&i| {
        let tok = buf.tokens[i];
        if tok.is_comment() || tok.is_newline() || tok.is_whitespace() {
            return false;
        }
        let _ = source;
        true
    })
}

impl<'a> Runner<'a> {
    fn new(ctx: &'a mut AnalysisContext, buf: &'a TokenBuf, source: &'a str) -> Self {
        let root = Frame::new(0, RState::Global, Callback::None);
        Self {
            ctx,
            buf,
            source,
            frames: vec![root],
            next_id: 1,
            end_at_line: None,
        }
    }

    fn push_frame(&mut self, state: RState, callback: Callback, touched: bool) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mut frame = Frame::new(id, state, callback);
        frame.touched = touched;
        self.frames.push(frame);
        id
    }

    fn invoke_callback(&mut self, parent: usize, callback: Callback) {
        match callback {
            Callback::None => {}
            Callback::EndDef => {
                self.ctx.end_of_function();
                self.frames[parent].state = RState::Global;
            }
            Callback::EndlessValue => {
                let id = self.frames[parent].id;
                self.end_at_line = if self.frames[parent].br_count == 0 {
                    Some(id)
                } else {
                    None
                };
            }
        }
    }

    fn invoke_end_def(&mut self, id: u64) {
        if let Some(pos) = self.frames.iter().position(|f| f.id == id) {
            self.ctx.end_of_function();
            self.frames[pos].state = RState::Global;
        }
    }

    fn is_newline(&self, top: usize, is_nl_ctx: bool) -> bool {
        if is_nl_ctx {
            return true;
        }
        self.frames[top]
            .last_token
            .is_some_and(|i| text_at(self.buf, self.source, i) == ";")
    }

    fn follows_value(&self, top: usize, is_nl_ctx: bool) -> bool {
        let Some(last) = self.frames[top].last_token else {
            return false;
        };
        !self.is_newline(top, is_nl_ctx) && ends_value(self.buf, self.source, last)
    }

    fn touches_name(&self, top: usize, eq: usize) -> bool {
        let buf = self.buf;
        let Some(name_idx) = self.frames[top].last_token else {
            return true;
        };
        let name = buf.tokens[name_idx];
        if name.is_synthetic() {
            return true;
        }
        let eq_tok = buf.tokens[eq];
        if eq_tok.is_synthetic() {
            return false;
        }
        u64::from(name.start) + name.byte_len() as u64 == u64::from(eq_tok.start)
    }

    fn last_text(&self, top: usize) -> Option<&'a str> {
        self.frames[top]
            .last_token
            .map(|i| text_at(self.buf, self.source, i))
    }

    fn dispatch(&mut self, tok_idx: usize, is_nl_ctx: bool) {
        for f in &mut self.frames {
            f.touched = true;
        }
        let mut reprocess = true;
        while reprocess {
            reprocess = false;
            let top = self.frames.len() - 1;
            match self.step(top, tok_idx, is_nl_ctx) {
                Flow::Done => {}
                Flow::Reprocess(state) => {
                    self.frames[top].state = state;
                    reprocess = true;
                }
                Flow::Push {
                    child_state,
                    callback,
                    process_token,
                } => {
                    self.push_frame(child_state, callback, process_token);
                    if process_token {
                        reprocess = true;
                    }
                }
                Flow::Exit => {
                    if self.frames.len() > 1 {
                        let child = self.frames.pop().expect("nonempty child");
                        if self.end_at_line == Some(child.id) {
                            self.end_at_line = None;
                        }
                        let parent = self.frames.len() - 1;
                        self.invoke_callback(parent, child.on_exit);
                    }
                }
            }
        }
        for f in &mut self.frames {
            if f.touched {
                f.last_token = Some(tok_idx);
                f.touched = false;
            }
        }
    }

    fn step(&mut self, top: usize, tok_idx: usize, is_nl_ctx: bool) -> Flow {
        let buf = self.buf;
        let source = self.source;
        let tok = buf.tokens[tok_idx];
        let text = text_at(buf, source, tok_idx);
        let member = tok.flag(FLAG_MEMBER_NAME);
        let state = self.frames[top].state;
        let last_idx = self.frames[top].last_token;
        let last_text = last_idx.map(|i| text_at(buf, source, i));
        let is_nl_here = self.is_newline(top, is_nl_ctx);
        let follows_value = self.follows_value(top, is_nl_ctx);
        match state {
            RState::Global => {
                if (text == "end" || text == "}") && !member {
                    return Flow::Exit;
                }
                if text == "def" && !member {
                    self.frames[top].state = RState::Def;
                    return Flow::Done;
                }
                if text == "it" && !member && (is_nl_here || self.frames[top].last_token.is_none())
                {
                    self.frames[top].state = RState::It;
                    return Flow::Done;
                }
                if is_block_keyword(text) && last_text != Some(".") {
                    return Flow::Push {
                        child_state: RState::Global,
                        callback: Callback::None,
                        process_token: false,
                    };
                }
                if is_loop_keyword(text) {
                    if !member && !follows_value {
                        self.frames[top].state = RState::ForWhile;
                    }
                    return Flow::Done;
                }
                if text == "if" || text == "unless" {
                    if member {
                        return Flow::Done;
                    }
                    if follows_value {
                        self.frames[top].state = RState::If;
                        return Flow::Done;
                    }
                    return Flow::Push {
                        child_state: RState::Global,
                        callback: Callback::None,
                        process_token: false,
                    };
                }
                if text == "=begin" {
                    return Flow::Push {
                        child_state: RState::EmbeddedDoc,
                        callback: Callback::None,
                        process_token: false,
                    };
                }
                Flow::Done
            }
            RState::Def => {
                if text == "(" {
                    self.ctx.push_new_function("(anonymous)");
                    self.frames[top].state = RState::DefParameters;
                } else {
                    self.ctx.push_new_function(text);
                    self.frames[top].name_on_def_line = !is_nl_here;
                    self.frames[top].state = RState::DefContinue;
                }
                Flow::Done
            }
            RState::DefContinue => {
                if text == "." {
                    self.ctx.add_to_function_name(".");
                    self.frames[top].state = RState::DefClassMethod;
                    return Flow::Done;
                }
                if text == "(" && !is_nl_here {
                    self.frames[top].state = RState::DefParameters;
                    return Flow::Done;
                }
                if text == "="
                    && self.frames[top].name_on_def_line
                    && (last_text == Some(")") || !self.touches_name(top, tok_idx))
                {
                    self.frames[top].state = RState::Endless;
                    return Flow::Done;
                }
                Flow::Push {
                    child_state: RState::Global,
                    callback: Callback::EndDef,
                    process_token: true,
                }
            }
            RState::DefClassMethod => {
                if is_nl_here {
                    self.frames[top].name_on_def_line = false;
                }
                self.ctx.add_to_function_name(text);
                self.frames[top].state = RState::DefContinue;
                Flow::Done
            }
            RState::DefParameters => {
                if text == ")" {
                    self.frames[top].state = RState::DefContinue;
                    self.ctx.add_to_long_name(" )");
                    Flow::Done
                } else {
                    self.ctx.parameter(text, None);
                    Flow::Done
                }
            }
            RState::Endless => {
                let last_dot = last_text == Some(".");
                if text == "(" || text == "[" {
                    self.frames[top].br_count += 1;
                } else if text == ")" || text == "]" {
                    self.frames[top].br_count -= 1;
                } else if (is_block_keyword(text) && !last_dot)
                    || ((text == "if" || text == "unless") && !follows_value && !member)
                {
                    self.end_at_line = None;
                    return Flow::Push {
                        child_state: RState::Global,
                        callback: Callback::EndlessValue,
                        process_token: false,
                    };
                } else if is_loop_keyword(text) && !follows_value && !member {
                    self.end_at_line = None;
                    self.frames[top].state = RState::EndlessLoop;
                    return Flow::Done;
                } else if text == "}" || text == ";" || (text == "end" && !member) {
                    self.end_at_line = None;
                    self.ctx.end_of_function();
                    return Flow::Reprocess(RState::Global);
                }
                if ends_value(buf, source, tok_idx) {
                    let id = self.frames[top].id;
                    self.end_at_line = if self.frames[top].br_count == 0 {
                        Some(id)
                    } else {
                        None
                    };
                } else {
                    self.end_at_line = None;
                }
                Flow::Done
            }
            RState::It => {
                let first = text.chars().next().unwrap_or('\0');
                let desc_start = matches!(text, "do" | "{" | "(")
                    || matches!(first, '"' | '\\' | '\'' | ':')
                    || (first == '%' && text.chars().count() > 2);
                if !desc_start || (is_nl_here && !text.contains('\n')) {
                    Flow::Reprocess(RState::Global)
                } else {
                    Flow::Reprocess(RState::ItExample)
                }
            }
            RState::ItExample => {
                if text == "do" || text == "{" {
                    let name = self.last_text(top).unwrap_or("it");
                    self.ctx.push_new_function(name);
                    self.frames[top].state = RState::DefContinue;
                    Flow::Done
                } else if text == "${" {
                    self.frames[top].br_count += 1;
                    Flow::Done
                } else if text == "}" && self.frames[top].br_count > 0 {
                    self.frames[top].br_count -= 1;
                    Flow::Done
                } else if text == "}" {
                    Flow::Reprocess(RState::Global)
                } else {
                    Flow::Done
                }
            }
            RState::ForWhile => self.loop_head(
                top,
                tok_idx,
                text,
                member,
                last_text,
                is_nl_here,
                RState::Global,
                Callback::None,
            ),
            RState::EndlessLoop => self.loop_head(
                top,
                tok_idx,
                text,
                member,
                last_text,
                is_nl_here,
                RState::Endless,
                Callback::EndlessValue,
            ),
            RState::If => {
                if is_nl_here || (text == "}" && self.frames[top].br_count == 0) {
                    self.frames[top].br_count = 0;
                    return Flow::Reprocess(RState::Global);
                }
                if text == "then" && !member {
                    self.frames[top].state = RState::Global;
                    return Flow::Push {
                        child_state: RState::Global,
                        callback: Callback::None,
                        process_token: false,
                    };
                }
                if text == "{" || text == "${" {
                    self.frames[top].br_count += 1;
                } else if text == "}" {
                    self.frames[top].br_count -= 1;
                }
                Flow::Done
            }
            RState::EmbeddedDoc => {
                if text == "=end" {
                    Flow::Exit
                } else {
                    Flow::Done
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn loop_head(
        &mut self,
        top: usize,
        _tok_idx: usize,
        text: &str,
        member: bool,
        last_text: Option<&str>,
        is_nl_here: bool,
        after_state: RState,
        callback: Callback,
    ) -> Flow {
        if self.frames[top].loop_br_count == 0 {
            if text == "do" && !member {
                self.frames[top].state = after_state;
                return Flow::Push {
                    child_state: RState::Global,
                    callback,
                    process_token: false,
                };
            }
            if is_nl_here {
                self.frames[top].state = after_state;
                return Flow::Push {
                    child_state: RState::Global,
                    callback,
                    process_token: true,
                };
            }
        }
        if matches!(text, "(" | "[" | "${") || (text == "{" && last_text != Some(")")) {
            self.frames[top].loop_br_count += 1;
        } else if matches!(text, ")" | "]" | "}") && self.frames[top].loop_br_count > 0 {
            self.frames[top].loop_br_count -= 1;
        }
        Flow::Done
    }
}

pub fn analyze(source: &str, buf: &TokenBuf, ctx: &mut AnalysisContext) -> Result<(), String> {
    ctx.discard_unclosed_function = true;
    let mut runner = Runner::new(ctx, buf, source);
    let tokens = &buf.tokens;
    for (idx, &tok) in tokens.iter().enumerate() {
        let text = text_at(buf, source, idx);
        if tok.is_comment() {
            runner.ctx.process_comment_direct(text);
            continue;
        }
        if tok.is_newline() {
            runner.ctx.process_newline_direct();
            if let Some(target) = runner.end_at_line {
                let next = next_significant(buf, source, idx + 1);
                let continues =
                    next.is_some_and(|ni| matches!(text_at(buf, source, ni), "." | "&"));
                if !continues {
                    runner.end_at_line = None;
                    runner.invoke_end_def(target);
                }
            }
            continue;
        }
        if tok.is_whitespace() {
            continue;
        }
        let was_newline = runner.ctx.newline;
        let has_nl = has_byte(text.as_bytes(), b'\n');
        let is_member = tok.flag(FLAG_MEMBER_NAME);
        let emitted = runner
            .ctx
            .process_code_direct_flagged(text, true, is_member);
        if emitted {
            let is_nl_ctx = was_newline || has_nl;
            runner.dispatch(idx, is_nl_ctx);
        }
    }
    if let Some(target) = runner.end_at_line.take() {
        runner.invoke_end_def(target);
    }
    Ok(())
}
