// SPDX-License-Identifier: CC0-1.0

//! The pipeline expression a Flux read is written as, parsed out of the tokens.
//!
//! A read is one pipeline: a source call, then a stage per pipe-forward
//! (`from(bucket: "b") |> range(start: -5m) |> filter(fn: (r) => r._measurement == "cpu")`).
//! Every argument of a call is named, as the language requires, and the expressions an
//! argument carries are the literals, the column references (`r._value`, `r["host"]`), the
//! comparisons and the `and`/`or`/`not` a predicate is built from.
//!
//! Nothing is evaluated here: this is the shape of the query, which [`super::plan`] reduces
//! to the read it describes.

use super::lexer::{self, Token};
use super::{FluxFault, Value};

/// How deeply an expression may nest.
///
/// An EMULATOR bound: the parse below is recursive, so the depth a client's query can drive
/// it to is bounded rather than left to the stack. Far deeper than any predicate a read is
/// written with.
pub const MAX_DEPTH: usize = 32;

/// How many expression nodes one query may build.
///
/// An EMULATOR bound, and the one that bounds the SHAPE of the tree a query produces. The
/// depth counter below bounds the recursive descent, but a pipeline's operators are joined
/// in LOOPS (`a or b or c`, `r.a.b.c`), and each turn of such a loop re-wraps the tree it
/// has built so far — so the tree a request can build is deep in proportion to the terms it
/// writes rather than to that counter. Every node of every expression is counted against
/// this bound, which caps the depth of the tree, and so the depth of every later walk of it:
/// reducing it to a read ([`super::plan`]), evaluating it per record ([`super::eval`]) and
/// the compiler's own drop of its boxes. Far more nodes than any read a client writes.
pub const MAX_EXPRESSION_NODES: usize = 512;

/// One call of the pipeline: the function's name and its named arguments, in the order the
/// query wrote them.
#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    /// The function's name.
    pub name: String,
    /// Its arguments, each a name and the expression it was given.
    pub arguments: Vec<(String, Expr)>,
}

impl Call {
    /// The argument named `name`, or `None` when the call carries none.
    #[must_use]
    pub fn argument(&self, name: &str) -> Option<&Expr> {
        self.arguments
            .iter()
            .find(|(given, _)| given == name)
            .map(|(_, expression)| expression)
    }
}

/// One expression of the language, as far as a read uses them.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A literal.
    Literal(Value),
    /// A name — a parameter of the enclosing function literal, or a built-in.
    Identifier(String),
    /// A column of a record: `r._value`, or `r["host"]`, which is the same thing.
    Member {
        /// What the column is read off.
        base: Box<Expr>,
        /// The column's name.
        name: String,
    },
    /// A comparison or a logical join of two expressions.
    Binary {
        /// Which one.
        operator: BinaryOp,
        /// Its left operand.
        left: Box<Expr>,
        /// Its right operand.
        right: Box<Expr>,
    },
    /// A negation (`not`) or an arithmetic sign (`-`).
    Unary {
        /// Which one.
        operator: UnaryOp,
        /// What it is applied to.
        operand: Box<Expr>,
    },
    /// A function literal: `(r) => <body>`.
    Function {
        /// The record parameter's name.
        parameter: String,
        /// The expression its body is.
        body: Box<Expr>,
    },
    /// A call — `now()` in a `range`, or a nested pipeline's source.
    Call(Box<Call>),
}

/// The two-operand operators a read uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
    /// `and`
    And,
    /// `or`
    Or,
}

/// The one-operand operators a read uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    /// `not`
    Not,
    /// `-`
    Negate,
}

/// A read: its source call and the stages piped onto it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    /// The call the pipeline starts from.
    pub source: Call,
    /// The calls piped onto it, in order.
    pub stages: Vec<Call>,
}

/// Parse `source` as one pipeline expression.
pub fn parse(source: &str) -> Result<Pipeline, FluxFault> {
    let tokens = lexer::tokens(source)?;
    if tokens.is_empty() {
        return Err(FluxFault::Invalid(
            "the query carries no Flux at all".to_string(),
        ));
    }
    let mut reader = Reader {
        tokens,
        at: 0,
        nodes: 0,
    };
    if matches!(reader.peek(), Some(Token::Identifier(name)) if name == "import") {
        return Err(FluxFault::Unsupported(
            "this endpoint evaluates one pipeline expression and imports no package, so a \
             query that starts with import cannot be evaluated here"
                .to_string(),
        ));
    }
    let source_call = reader.call(0)?;
    let mut stages = Vec::new();
    while reader.take(&Token::Pipe) {
        stages.push(reader.call(0)?);
    }
    if reader.at < reader.tokens.len() {
        return Err(FluxFault::Invalid(format!(
            "this endpoint evaluates one pipeline expression, and the query carries more \
             after it: {:?}",
            reader.tokens[reader.at]
        )));
    }
    Ok(Pipeline {
        source: source_call,
        stages,
    })
}

/// The parse in progress: the tokens, how far they have been read, and how many expression
/// nodes the query has built so far.
struct Reader {
    tokens: Vec<Token>,
    at: usize,
    nodes: usize,
}

impl Reader {
    /// Count one expression node against [`MAX_EXPRESSION_NODES`] and report it, or refuse a
    /// query that builds more of them than this endpoint reads.
    ///
    /// Every expression this parse produces goes through here, so the bound holds for the
    /// nodes a LOOP builds as much as for the ones recursion does.
    fn counted(&mut self, expression: Expr) -> Result<Expr, FluxFault> {
        self.nodes += 1;
        if self.nodes > MAX_EXPRESSION_NODES {
            return Err(FluxFault::Invalid(format!(
                "the query builds more than the {MAX_EXPRESSION_NODES} expression terms this \
                 endpoint reads"
            )));
        }
        Ok(expression)
    }

    /// The token the parse stands on.
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    /// The token `ahead` positions past the one the parse stands on.
    fn peek_at(&self, ahead: usize) -> Option<&Token> {
        self.tokens.get(self.at + ahead)
    }

    /// Step over `token` if that is what the parse stands on.
    fn take(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.at += 1;
            return true;
        }
        false
    }

    /// Step over `token`, or report that the query does not carry it here.
    fn expect(&mut self, token: &Token) -> Result<(), FluxFault> {
        if self.take(token) {
            return Ok(());
        }
        Err(FluxFault::Invalid(format!(
            "the query is missing {token:?}, and carries {:?} instead",
            self.peek()
        )))
    }

    /// Step over the identifier the parse stands on and report it.
    fn identifier(&mut self) -> Result<String, FluxFault> {
        match self.peek() {
            Some(Token::Identifier(name)) => {
                let name = name.clone();
                self.at += 1;
                Ok(name)
            }
            other => Err(FluxFault::Invalid(format!(
                "the query carries {other:?} where a name belongs"
            ))),
        }
    }

    /// Parse one call: a name, then its named arguments in parentheses.
    fn call(&mut self, depth: usize) -> Result<Call, FluxFault> {
        let depth = deepened(depth)?;
        let name = self.identifier()?;
        self.expect(&Token::LeftParen)?;
        let mut arguments = Vec::new();
        while !self.take(&Token::RightParen) {
            let argument = self.identifier()?;
            self.expect(&Token::Colon)?;
            let value = self.expression(depth)?;
            arguments.push((argument, value));
            if self.take(&Token::Comma) {
                continue;
            }
            self.expect(&Token::RightParen)?;
            break;
        }
        Ok(Call { name, arguments })
    }

    /// Parse one expression: `or` binds loosest, then `and`, then the comparisons.
    fn expression(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        self.logical(depth, BinaryOp::Or)
    }

    /// Parse one level of the logical operators — `or` over `and` over the comparisons.
    fn logical(&mut self, depth: usize, level: BinaryOp) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        let keyword = if level == BinaryOp::Or { "or" } else { "and" };
        let mut left = if level == BinaryOp::Or {
            self.logical(depth, BinaryOp::And)?
        } else {
            self.negation(depth)?
        };
        while matches!(self.peek(), Some(Token::Identifier(name)) if name == keyword) {
            self.at += 1;
            let right = if level == BinaryOp::Or {
                self.logical(depth, BinaryOp::And)?
            } else {
                self.negation(depth)?
            };
            left = self.counted(Expr::Binary {
                operator: level,
                left: Box::new(left),
                right: Box::new(right),
            })?;
        }
        Ok(left)
    }

    /// Parse one negation. `not` binds looser than the comparisons, so
    /// `not r._measurement == "cpu"` negates the comparison rather than the column.
    fn negation(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        if matches!(self.peek(), Some(Token::Identifier(name)) if name == "not") {
            self.at += 1;
            let operand = self.negation(depth)?;
            return self.counted(Expr::Unary {
                operator: UnaryOp::Not,
                operand: Box::new(operand),
            });
        }
        self.comparison(depth)
    }

    /// Parse one comparison.
    fn comparison(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        let left = self.unary(depth)?;
        let operator = match self.peek() {
            Some(Token::Equal) => BinaryOp::Equal,
            Some(Token::NotEqual) => BinaryOp::NotEqual,
            Some(Token::Less) => BinaryOp::Less,
            Some(Token::LessEqual) => BinaryOp::LessEqual,
            Some(Token::Greater) => BinaryOp::Greater,
            Some(Token::GreaterEqual) => BinaryOp::GreaterEqual,
            _ => return Ok(left),
        };
        self.at += 1;
        let right = self.unary(depth)?;
        self.counted(Expr::Binary {
            operator,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    /// Parse one signed expression.
    fn unary(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        if self.take(&Token::Minus) {
            let operand = self.unary(depth)?;
            return self.counted(Expr::Unary {
                operator: UnaryOp::Negate,
                operand: Box::new(operand),
            });
        }
        self.postfix(depth)
    }

    /// Parse a primary expression and the column reads applied to it.
    fn postfix(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        let mut base = self.primary(depth)?;
        loop {
            if self.take(&Token::Dot) {
                let name = self.identifier()?;
                base = self.counted(Expr::Member {
                    base: Box::new(base),
                    name,
                })?;
                continue;
            }
            if self.take(&Token::LeftBracket) {
                let name = match self.peek() {
                    Some(Token::Text(name)) => name.clone(),
                    other => {
                        return Err(FluxFault::Invalid(format!(
                            "a column is read by its name, and the query carries {other:?}"
                        )))
                    }
                };
                self.at += 1;
                self.expect(&Token::RightBracket)?;
                base = self.counted(Expr::Member {
                    base: Box::new(base),
                    name,
                })?;
                continue;
            }
            return Ok(base);
        }
    }

    /// Parse a primary expression: a literal, a name, a call, a function literal or a
    /// parenthesised expression.
    fn primary(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let depth = deepened(depth)?;
        match self.peek().cloned() {
            Some(Token::Text(text)) => {
                self.at += 1;
                self.counted(Expr::Literal(Value::Text(text)))
            }
            Some(Token::Integer(number)) => {
                self.at += 1;
                self.counted(Expr::Literal(Value::Integer(number)))
            }
            Some(Token::Float(number)) => {
                self.at += 1;
                self.counted(Expr::Literal(Value::Float(number)))
            }
            Some(Token::Duration(nanos)) => {
                self.at += 1;
                self.counted(Expr::Literal(Value::Duration(nanos)))
            }
            Some(Token::Time(nanos)) => {
                self.at += 1;
                self.counted(Expr::Literal(Value::Time(nanos)))
            }
            Some(Token::LeftParen) => self.parenthesised(depth),
            Some(Token::Identifier(name)) => match name.as_str() {
                "true" | "false" => {
                    self.at += 1;
                    self.counted(Expr::Literal(Value::Boolean(name == "true")))
                }
                _ if self.peek_at(1) == Some(&Token::LeftParen) => {
                    let call = self.call(depth)?;
                    self.counted(Expr::Call(Box::new(call)))
                }
                _ => {
                    self.at += 1;
                    self.counted(Expr::Identifier(name))
                }
            },
            other => Err(FluxFault::Invalid(format!(
                "the query carries {other:?} where a value belongs"
            ))),
        }
    }

    /// Parse what an opening parenthesis begins: a function literal when an arrow follows
    /// its parameter list, and a parenthesised expression otherwise.
    fn parenthesised(&mut self, depth: usize) -> Result<Expr, FluxFault> {
        let literal = matches!(
            (self.peek_at(1), self.peek_at(2), self.peek_at(3)),
            (Some(Token::Identifier(_)), Some(Token::RightParen), Some(Token::Arrow))
        );
        if literal {
            self.expect(&Token::LeftParen)?;
            let parameter = self.identifier()?;
            self.expect(&Token::RightParen)?;
            self.expect(&Token::Arrow)?;
            let body = self.expression(depth)?;
            return self.counted(Expr::Function {
                parameter,
                body: Box::new(body),
            });
        }
        if self.peek_at(1) == Some(&Token::RightParen) || self.carries_arrow_ahead() {
            return Err(FluxFault::Unsupported(
                "a predicate this endpoint evaluates takes one record parameter, as in \
                 (r) => r._measurement == \"cpu\""
                    .to_string(),
            ));
        }
        self.expect(&Token::LeftParen)?;
        let inner = self.expression(depth)?;
        self.expect(&Token::RightParen)?;
        Ok(inner)
    }

    /// Whether the parenthesised run the parse stands on is a parameter list — a function
    /// literal of a shape other than the one record parameter a predicate takes.
    fn carries_arrow_ahead(&self) -> bool {
        let mut ahead = 1;
        while let Some(token) = self.peek_at(ahead) {
            match token {
                Token::RightParen => return self.peek_at(ahead + 1) == Some(&Token::Arrow),
                Token::Identifier(_) | Token::Comma => ahead += 1,
                _ => return false,
            }
        }
        false
    }
}

/// One level deeper, or the refusal a query nested past [`MAX_DEPTH`] gets.
fn deepened(depth: usize) -> Result<usize, FluxFault> {
    if depth >= MAX_DEPTH {
        return Err(FluxFault::Invalid(format!(
            "the query nests deeper than the {MAX_DEPTH} levels this endpoint reads"
        )));
    }
    Ok(depth + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pipeline `source` parses into, or a panic naming the case.
    fn parsed(case: &str, source: &str) -> Pipeline {
        parse(source)
            .unwrap_or_else(|fault| panic!("case {case:?}: {source:?} must parse, got {fault:?}"))
    }

    /// RULE: a read is a source call and one stage per pipe-forward, each with its named
    /// arguments in the order the query wrote them.
    #[test]
    fn a_pipeline_parses_into_its_source_and_its_stages() {
        let pipeline = parsed(
            "the read a client writes",
            "from(bucket: \"metrics\")\n  |> range(start: -5m, stop: now())\n  \
             |> filter(fn: (r) => r._measurement == \"cpu\")",
        );
        assert_eq!(
            pipeline.source.name, "from",
            "case \"the read a client writes\": expected the source to be from(), got {:?}",
            pipeline.source.name
        );
        let names: Vec<&str> = pipeline
            .stages
            .iter()
            .map(|stage| stage.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["range", "filter"],
            "case \"the read a client writes\": expected range then filter, got {names:?}"
        );
        assert_eq!(
            pipeline.source.argument("bucket"),
            Some(&Expr::Literal(Value::Text("metrics".to_string()))),
            "case \"the read a client writes\": expected the bucket argument, got {:?}",
            pipeline.source.argument("bucket")
        );
    }

    /// RULE: a predicate parses with `or` binding loosest, then `and`, then the
    /// comparisons — so the tree a query writes is the tree it means.
    #[test]
    fn a_predicate_parses_with_the_languages_precedence() {
        let pipeline = parsed(
            "a predicate over three terms",
            "from(bucket: \"b\") |> filter(fn: (r) => r.a == \"1\" and r.b == \"2\" or r.c == \"3\")",
        );
        let Some(Expr::Function { parameter, body }) =
            pipeline.stages[0].argument("fn").cloned()
        else {
            panic!("case \"a predicate over three terms\": expected a function literal");
        };
        assert_eq!(
            parameter, "r",
            "case \"a predicate over three terms\": expected the record parameter r"
        );
        let Expr::Binary { operator, left, .. } = *body else {
            panic!("case \"a predicate over three terms\": expected a logical join");
        };
        assert_eq!(
            operator,
            BinaryOp::Or,
            "case \"a predicate over three terms\": or must bind loosest, got {operator:?}"
        );
        let Expr::Binary { operator, .. } = *left else {
            panic!("case \"a predicate over three terms\": expected and under or");
        };
        assert_eq!(
            operator,
            BinaryOp::And,
            "case \"a predicate over three terms\": and must bind tighter than or, got \
             {operator:?}"
        );
    }

    /// RULE: `not` binds looser than a comparison, so it negates the comparison rather than
    /// the column read on its left.
    #[test]
    fn negation_binds_looser_than_a_comparison() {
        let pipeline = parsed(
            "a negated comparison",
            "from(bucket:\"b\") |> filter(fn: (r) => not r.a == \"1\")",
        );
        let Some(Expr::Function { body, .. }) = pipeline.stages[0].argument("fn").cloned() else {
            panic!("case \"a negated comparison\": expected a function literal");
        };
        let Expr::Unary { operator, operand } = *body else {
            panic!("case \"a negated comparison\": expected a negation, got {body:?}");
        };
        assert_eq!(
            operator,
            UnaryOp::Not,
            "case \"a negated comparison\": expected not, got {operator:?}"
        );
        assert!(
            matches!(
                *operand,
                Expr::Binary {
                    operator: BinaryOp::Equal,
                    ..
                }
            ),
            "case \"a negated comparison\": not must negate the comparison, got {operand:?}"
        );
    }

    /// RULE: a column is read by `.name` and by `["name"]` alike, and both parse to the
    /// same read of the same column.
    #[test]
    fn a_column_is_read_in_both_forms() {
        for (case, source) in [
            ("by its name", "from(bucket:\"b\") |> filter(fn: (r) => r.host == \"a\")"),
            (
                "by its name in brackets",
                "from(bucket:\"b\") |> filter(fn: (r) => r[\"host\"] == \"a\")",
            ),
        ] {
            let pipeline = parsed(case, source);
            let Some(Expr::Function { body, .. }) = pipeline.stages[0].argument("fn").cloned()
            else {
                panic!("case {case:?}: expected a function literal");
            };
            let Expr::Binary { left, .. } = *body else {
                panic!("case {case:?}: expected a comparison");
            };
            assert_eq!(
                *left,
                Expr::Member {
                    base: Box::new(Expr::Identifier("r".to_string())),
                    name: "host".to_string(),
                },
                "case {case:?}: expected the host column, got {left:?}"
            );
        }
    }

    /// RULE: text that is not one pipeline expression of this language is reported, and a
    /// construct the language has but this endpoint does not evaluate is told apart from it.
    #[test]
    fn text_that_is_not_one_pipeline_is_reported() {
        for (case, source, unsupported) in [
            ("nothing at all", "", false),
            ("a call with no parentheses", "from", false),
            ("an argument with no name", "from(\"metrics\")", false),
            ("a stage after a dangling pipe", "from(bucket:\"b\") |>", false),
            ("a second statement", "from(bucket:\"b\") from(bucket:\"c\")", false),
            ("an unclosed call", "from(bucket:\"b\"", false),
            ("an import", "import \"array\"", true),
            (
                "a predicate of two parameters",
                "from(bucket:\"b\") |> filter(fn: (r, s) => r.a == \"1\")",
                true,
            ),
        ] {
            let fault = parse(source)
                .expect_err(&format!("case {case:?}: {source:?} must not parse"));
            assert_eq!(
                fault.is_unsupported(),
                unsupported,
                "case {case:?}: expected unsupported={unsupported}, got {fault:?}"
            );
        }
    }

    /// RULE: a query that builds more expression nodes than this endpoint reads is refused,
    /// whether it nests them or chains them in a loop — so the tree a request can build, and
    /// so the depth of every later walk of it, is bounded by what the parse accepts.
    #[test]
    fn a_query_past_the_node_bound_is_refused() {
        for (case, source) in [
            (
                "terms chained by a logical operator",
                format!(
                    "from(bucket:\"b\") |> filter(fn: (r) => {})",
                    (0..MAX_EXPRESSION_NODES)
                        .map(|index| format!("r.a == \"{index}\""))
                        .collect::<Vec<String>>()
                        .join(" or ")
                ),
            ),
            (
                "columns chained by member reads",
                format!(
                    "from(bucket:\"b\") |> filter(fn: (r) => r{} == \"1\")",
                    ".a".repeat(MAX_EXPRESSION_NODES + 1)
                ),
            ),
        ] {
            let fault = parse(&source)
                .expect_err(&format!("case {case:?}: a query past the node bound is refused"));
            assert!(
                fault.message().contains(&MAX_EXPRESSION_NODES.to_string()),
                "case {case:?}: the refusal must name the bound, got {fault:?}"
            );
        }
        // A read of the shape a client writes stays well inside the bound.
        assert!(
            parse(
                "from(bucket:\"b\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r._field == \"value\")"
            )
            .is_ok(),
            "case \"a read a client writes\": must stay inside the node bound"
        );
    }

    /// RULE: a query nested deeper than this endpoint reads is refused rather than driving
    /// the parse down with it.
    #[test]
    fn a_query_nested_past_the_bound_is_refused() {
        let source = format!(
            "from(bucket:\"b\") |> filter(fn: (r) => {}r.a == \"1\"{})",
            "(".repeat(MAX_DEPTH + 4),
            ")".repeat(MAX_DEPTH + 4)
        );
        let fault = parse(&source).expect_err("a query past the depth bound must be refused");
        assert!(
            fault.message().contains(&MAX_DEPTH.to_string()),
            "case \"past the depth bound\": the refusal must name the bound, got {fault:?}"
        );
    }
}
