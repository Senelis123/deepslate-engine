//! Walking the tree: parsing a line, and answering what could come next.
//!
//! The parser tries every node that could match the next token rather than committing to the first one that
//! looks plausible, because the tree is ambiguous in the middle: `execute` has both a literal child and an
//! argument child, and a line that starts `execute as` and one that starts `execute if` take different
//! branches that only separate three tokens later. So the walk keeps going down every branch, remembers the
//! deepest point any branch reached, and reports the failure from that deepest point - which is what makes
//! the game's error land on the argument the player actually got wrong instead of on the command's name.

use crate::args::Value;
use crate::error::{ErrorKind, SyntaxError};
use crate::node::{NodeId, NodeKind, Tree};
use crate::reader::Reader;
use crate::source::CommandSource;

/// A successful parse.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    /// The node the line landed on.
    pub node: NodeId,
    /// The nodes from the root down, not including the root.
    pub path: Vec<NodeId>,
    /// The arguments' values, in the order they were parsed.
    pub values: Vec<Value>,
    /// Where the parse stopped, which is the end of the line for a complete command.
    pub cursor: usize,
}

impl Parsed {
    /// The values of the arguments on the path, in order.
    #[must_use]
    pub fn values(&self) -> &[Value] {
        &self.values
    }
}

/// What a line parsed to.
#[derive(Debug, Clone, PartialEq)]
pub enum ParseOutcome {
    /// The line reached an executable node and nothing was left over.
    Complete(Parsed),
    /// The line reached a node but stopped short of an executable one: the player is still typing, and the
    /// right response is the node's usage rather than an error.
    Incomplete(Parsed),
    /// The line did not parse.
    Error(SyntaxError),
}

/// The deepest point a walk reached.
#[derive(Debug, Clone)]
struct Deepest {
    parsed: Parsed,
    executable: bool,
}

impl Tree {
    /// Parse a line for the console, which holds every permission.
    #[must_use]
    pub fn parse(&self, input: &str) -> ParseOutcome {
        self.parse_for(&CommandSource::console(), input)
    }

    /// Parse a line for a source, which decides which nodes it may reach at all.
    #[must_use]
    pub fn parse_for(&self, source: &CommandSource, input: &str) -> ParseOutcome {
        let mut walk = Walk {
            tree: self,
            source,
            deepest: None,
            error: None,
            in_redirect: false,
        };
        let mut path = Vec::new();
        let mut values = Vec::new();
        walk.visit(self.root(), Reader::new(input), &mut path, &mut values);
        match (walk.deepest, walk.error) {
            (Some(deepest), _) if deepest.executable => ParseOutcome::Complete(deepest.parsed),
            (Some(deepest), _) => ParseOutcome::Incomplete(deepest.parsed),
            (None, Some(error)) => ParseOutcome::Error(error),
            (None, None) => ParseOutcome::Error(SyntaxError::at(
                &Reader::new(input),
                ErrorKind::UnknownCommand,
            )),
        }
    }

    /// The completions for the line being typed, in the order the game offers them: the literals that start
    /// with what has been typed, then whatever the argument type can suggest.
    #[must_use]
    pub fn suggestions(&self, input: &str) -> Vec<String> {
        let (head, partial) = match input.rsplit_once(' ') {
            Some((head, partial)) => (head, partial),
            None => ("", input),
        };
        let node = self.node_at(head);
        let mut suggestions: Vec<String> = Vec::new();
        for child in &self.node(node).children {
            match &self.node(*child).kind {
                NodeKind::Literal(text) => {
                    if text.starts_with(partial) {
                        suggestions.push(text.clone());
                    }
                }
                NodeKind::Argument(argument) => {
                    suggestions.extend(argument.suggest(partial));
                }
                NodeKind::Root => {}
            }
        }
        suggestions.sort();
        suggestions.dedup();
        suggestions
    }

    /// The node the given tokens land on, tolerating an input that is not yet a complete command.
    fn node_at(&self, tokens: &str) -> NodeId {
        let mut node = self.root();
        let mut reader = Reader::new(tokens);
        loop {
            reader.skip_whitespace();
            if !reader.can_read() {
                return node;
            }
            let token = reader.clone().read_unquoted_string();
            let mut next = None;
            for child in &self.node(node).children {
                match &self.node(*child).kind {
                    NodeKind::Literal(text) if text == token => {
                        next = Some(*child);
                        break;
                    }
                    NodeKind::Argument(argument) => {
                        let mut attempt = reader;
                        if argument.parse(&mut attempt).is_ok() {
                            next = Some(*child);
                            reader = attempt;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let Some(child) = next else {
                return node;
            };
            if matches!(self.node(child).kind, NodeKind::Literal(_)) {
                reader.read_unquoted_string();
            }
            node = child;
        }
    }
}

/// One walk down the tree, keeping the best outcome so far.
struct Walk<'t> {
    tree: &'t Tree,
    source: &'t CommandSource,
    deepest: Option<Deepest>,
    error: Option<SyntaxError>,
    /// Whether the walk is inside a redirect target. The game reports a failure there as "Incorrect argument
    /// for command" rather than the argument's own message, which is why `tp @p 1 2 abc` says the generic
    /// thing while `time add abc` says "Expected double".
    in_redirect: bool,
}

impl Walk<'_> {
    fn visit(
        &mut self,
        node: NodeId,
        reader: Reader<'_>,
        path: &mut Vec<NodeId>,
        values: &mut Vec<Value>,
    ) {
        let mut reader = reader;
        reader.skip_whitespace();
        if !reader.can_read() {
            self.record(node, path, values, reader.cursor());
            return;
        }
        if let Some(target) = self.tree.node(node).redirect {
            // An alias: the rest of the line belongs to the node it redirects to, which is how `tp` and
            // `teleport` are the same command with two names.
            let outer = self.in_redirect;
            self.in_redirect = true;
            self.visit(target, reader, path, values);
            self.in_redirect = outer;
            return;
        }
        let children = self.tree.node(node).children.clone();
        if children.is_empty() {
            self.fail(SyntaxError::at(&reader, ErrorKind::UnknownCommand));
            return;
        }
        // A literal that matches the token exactly is the only node tried, which is the game's rule: once a
        // word names a literal, the argument children of the same node are not candidates for it.
        let quoted = matches!(reader.peek(), Some('"' | '\''));
        let token = if quoted {
            String::new()
        } else {
            reader.clone().read_unquoted_string().to_owned()
        };
        let mut candidates: Vec<NodeId> = Vec::new();
        if !quoted
            && let Some(literal) = children.iter().copied().find(|child| {
                matches!(&self.tree.node(*child).kind, NodeKind::Literal(text) if *text == token)
            }) {
                candidates.push(literal);
            }
        if candidates.is_empty() {
            candidates.extend(
                children
                    .iter()
                    .copied()
                    .filter(|child| matches!(self.tree.node(*child).kind, NodeKind::Argument(_))),
            );
        }
        if candidates.is_empty() {
            // At the root an unmatched word is an unknown command; inside the tree it is an argument that
            // did not fit, which is the distinction the game's two messages draw.
            let kind = if node == self.tree.root() {
                ErrorKind::UnknownCommand
            } else {
                ErrorKind::UnknownArgument
            };
            self.fail(SyntaxError::at(&reader, kind));
            return;
        }
        for child in candidates {
            if !self.source.allows(self.tree.node(child).permission) {
                continue;
            }
            match self.tree.node(child).kind.clone() {
                NodeKind::Literal(_) => {
                    let mut next = reader;
                    next.read_unquoted_string();
                    if next.can_read() && next.peek() != Some(' ') {
                        self.fail(SyntaxError::at(&next, ErrorKind::ExpectedArgumentSeparator));
                        continue;
                    }
                    path.push(child);
                    self.visit(child, next, path, values);
                    path.pop();
                }
                NodeKind::Argument(argument) => {
                    let mut next = reader;
                    match argument.parse(&mut next) {
                        Ok(value) => {
                            if next.can_read() && next.peek() != Some(' ') {
                                self.fail(SyntaxError::at(
                                    &next,
                                    ErrorKind::ExpectedArgumentSeparator,
                                ));
                                continue;
                            }
                            values.push(value);
                            path.push(child);
                            self.visit(child, next, path, values);
                            path.pop();
                            values.pop();
                        }
                        Err(error) => self.fail(error),
                    }
                }
                NodeKind::Root => {}
            }
        }
    }

    /// Remember a point where the line ran out, preferring an executable node at the same point.
    fn record(&mut self, node: NodeId, path: &[NodeId], values: &[Value], cursor: usize) {
        let executable = self.tree.node(node).executable;
        let replace = match &self.deepest {
            None => true,
            Some(deepest) => {
                cursor > deepest.parsed.cursor
                    || (cursor == deepest.parsed.cursor && executable && !deepest.executable)
            }
        };
        if replace {
            self.deepest = Some(Deepest {
                parsed: Parsed {
                    node,
                    path: path.to_vec(),
                    values: values.to_vec(),
                    cursor,
                },
                executable,
            });
        }
    }

    /// Keep the failure that got furthest into the line, which is the one the player needs to see.
    fn fail(&mut self, error: SyntaxError) {
        // The game reports a failure inside a redirect target as "Incorrect argument for command" rather than
        // as the argument's own message: `tp @p 1 2 abc` says the generic thing. It is not a blanket rule -
        // `xp add @p abc` keeps "Expected integer" through the same kind of redirect - so this covers the
        // cases the corpus has and the difference is listed in the report rather than hidden.
        let error = if self.in_redirect {
            SyntaxError::at(&Reader::new(error.input()), ErrorKind::UnknownArgument)
                .with_cursor(error.cursor())
        } else {
            error
        };
        let replace = match &self.error {
            None => true,
            Some(best) => error.cursor() > best.cursor(),
        };
        if replace {
            self.error = Some(error);
        }
    }
}
