//! The layout pass: turns indentation into explicit `Indent` / `Newline` /
//! `Dedent` tokens so the parser never looks at whitespace (SPEC §2, Layout).
//!
//! - A line ending in `->`, `=`, `match ...`, or `enum Name`, followed by a
//!   line indented further than the line it is on, opens a block (`Indent`).
//! - A line at a block's column starts a new item (`Newline`).
//! - A line indented further than its block continues the current item.
//! - A line starting with `|`, `>>`, `++`, `and`, `or`, or following a line
//!   that ends in a binary operator, continues the innermost open item that
//!   starts at or left of it, at any indentation.
//! - Inside `( )`, `[ ]`, `{ }`, `#{ }` newlines are ignored, except that a
//!   block can still be opened there.

use super::lexer::{Tok, Token};
use super::{Error, R};

enum Ctx {
    Block(u32),
    Bracket,
}

fn is_cont_start(t: &Tok) -> bool {
    matches!(t, Tok::Pipe | Tok::Compose | Tok::PlusPlus | Tok::And | Tok::Or)
}

fn synth(tok: Tok, at: &Token) -> Token {
    Token { tok, line: at.line, col: at.col, end_line: at.line, space_before: true }
}

pub fn layout(toks: Vec<Token>) -> R<Vec<Token>> {
    let mut out: Vec<Token> = Vec::with_capacity(toks.len() + toks.len() / 4);
    let base = toks.first().map_or(0, |t| t.col);
    let mut stack = vec![Ctx::Block(base)];
    let mut pending_kw = false; // `match` / `enum` seen on this line without `{`
    let mut line_start_col = base;
    let mut prev: Option<(Tok, u32)> = None; // previous token and its end line

    for t in toks {
        if let Some((ptok, pend)) = &prev {
            if t.line > *pend {
                let c = t.col;
                let opener = matches!(ptok, Tok::Arrow | Tok::Assign) || pending_kw;
                pending_kw = false;
                let prev_start = line_start_col;
                line_start_col = c;
                if opener && c > prev_start {
                    stack.push(Ctx::Block(c));
                    out.push(synth(Tok::Indent, &t));
                } else if matches!(stack.last(), Some(Ctx::Bracket)) {
                    // newlines inside brackets are ignored
                } else if is_cont_start(&t.tok) || ptok.is_binop() {
                    // operator continuation: close blocks that start right of it
                    while stack.len() > 1 {
                        match stack.last() {
                            Some(Ctx::Block(b)) if *b > c => {
                                stack.pop();
                                out.push(synth(Tok::Dedent, &t));
                            }
                            _ => break,
                        }
                    }
                } else {
                    let mut popped = false;
                    while stack.len() > 1 {
                        match stack.last() {
                            Some(Ctx::Block(b)) if *b > c => {
                                stack.pop();
                                out.push(synth(Tok::Dedent, &t));
                                popped = true;
                            }
                            _ => break,
                        }
                    }
                    match stack.last() {
                        Some(Ctx::Block(b)) if *b == c => out.push(synth(Tok::Newline, &t)),
                        Some(Ctx::Block(b)) if *b > c => {
                            return Err(Error::new(
                                "this line is indented less than the first line of the file",
                            )
                            .at(t.line, t.col));
                        }
                        Some(Ctx::Block(_)) if popped => {
                            return Err(Error::new(
                                "inconsistent indentation: this line doesn't line up with any enclosing block",
                            )
                            .at(t.line, t.col));
                        }
                        _ => {} // indented further: continues the current item
                    }
                }
            }
        }

        match t.tok {
            Tok::RParen | Tok::RBracket | Tok::RBrace => {
                // close any blocks opened inside the bracket
                while let Some(Ctx::Block(_)) = stack.last() {
                    if stack.len() == 1 {
                        return Err(Error::new(format!("unmatched {}", t.tok.describe()))
                            .at(t.line, t.col));
                    }
                    stack.pop();
                    out.push(synth(Tok::Dedent, &t));
                }
                stack.pop();
            }
            Tok::Comma | Tok::Semi => {
                let in_bracket = stack.iter().any(|c| matches!(c, Ctx::Bracket));
                if in_bracket {
                    while let Some(Ctx::Block(_)) = stack.last() {
                        stack.pop();
                        out.push(synth(Tok::Dedent, &t));
                    }
                }
            }
            _ => {}
        }
        match t.tok {
            Tok::Match | Tok::Enum => pending_kw = true,
            Tok::LBrace | Tok::HashBrace => pending_kw = false,
            _ => {}
        }
        if matches!(t.tok, Tok::LParen | Tok::LBracket | Tok::LBrace | Tok::HashBrace) {
            stack.push(Ctx::Bracket);
        }
        prev = Some((t.tok.clone(), t.end_line));
        out.push(t);
    }

    let end = out.last().cloned().unwrap_or(Token {
        tok: Tok::Eof,
        line: 1,
        col: 0,
        end_line: 1,
        space_before: true,
    });
    while stack.len() > 1 {
        match stack.pop() {
            Some(Ctx::Block(_)) => out.push(synth(Tok::Dedent, &end)),
            _ => return Err(Error::new("unclosed bracket at end of file").at(end.line, end.col)),
        }
    }
    out.push(synth(Tok::Newline, &end));
    out.push(synth(Tok::Eof, &end));
    Ok(out)
}
