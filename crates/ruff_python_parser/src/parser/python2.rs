//! duckproof: Python 2's statements and forms that Python 3 does not have, parsed into the AST of
//! the Python 3 code that does the same.
//!
//! - `print x, y` and `print >>f, x` are calls of `print`, with `file=f`.
//! - `exec code in g, l` is `exec(code, g, l)`.
//! - `` `x` `` is `repr(x)`.
//! - `raise E, V` is `raise E(V)`, and `raise E, V, T` is `raise E(V).with_traceback(T)`.
//! - `except E, e:` is `except E as e:`; a target that is not a name is assigned from one at
//!   the start of the handler.
//! - A tuple parameter, `def f(a, (b, c)):`, is a parameter named `(b, c)`, a name no code can
//!   write (Python 2 names it `.1`), unpacked at the start of the body: `(b, c) = <(b, c)>`. A
//!   lambda's body is an expression, so `lambda (k, v): body` is
//!   `lambda <(k, v)>: (lambda k, v: body)(*<(k, v)>)`.
//!
//! The lexer does the rest: backticks are `Question` tokens, `<>` is `!=`, `0777` and `10L` are
//! integers, `ur""` is a raw string, and `async`, `await` and `nonlocal` are names.

use ruff_python_ast::name::Name;
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::{self as ast, AtomicNodeIndex, Expr, ExprContext, Stmt};
use ruff_text_size::{Ranged, TextRange, TextSize};
use thin_vec::{ThinVec, thin_vec};

use crate::ParseErrorType;
use crate::parser::expression::{EXPR_SET, ExpressionContext};
use crate::parser::{Parser, helpers};

/// A tuple parameter waiting to be unpacked at the start of its function's body.
#[derive(Debug)]
pub(super) struct Unpacking {
    /// The parameter's name, `.0`.
    name: Name,
    /// What it is unpacked into, `(b, c)`.
    target: Expr,
}

impl Parser<'_> {
    /// Parses `print ...` or `exec ...` as Python 2's statement, if it is one: the current token
    /// is the name, and the next one cannot follow the name of a function in Python 3 code (a
    /// call, an attribute, an assignment) but can start an expression, or ends the statement.
    pub(super) fn try_parse_python2_print_or_exec(&mut self) -> Option<Stmt> {
        if !self.options.python2 || !self.at(TokenKind::Identifier) {
            return None;
        }
        let text = self.current_token_text();
        let is_print = text == "print" && !self.python2_print_function;
        let is_exec = text == "exec";
        if !is_print && !is_exec {
            return None;
        }
        let (next, after) = self.peek2();
        let statement = match next {
            TokenKind::Newline | TokenKind::Semi | TokenKind::EndOfFile => is_print,
            TokenKind::RightShift => is_print,
            // duckproof: `print (yield)` is a statement; `print(yield)` would not be valid.
            TokenKind::Lpar => is_print && after == TokenKind::Yield,
            TokenKind::Dot | TokenKind::Equal => false,
            kind if kind.as_augmented_assign_operator().is_some() => false,
            // duckproof: `print type(x)`, `print match.group(0)`: soft keywords are names.
            kind => {
                EXPR_SET.contains(kind) || kind == TokenKind::Question || kind.is_soft_keyword()
            }
        };
        if !statement {
            return None;
        }
        let start = self.node_start();
        let name_range = self.current_token_range();
        let name = self.intern_name(if is_print { "print" } else { "exec" });
        self.bump(TokenKind::Identifier);
        let func = Expr::Name(ast::ExprName {
            id: name,
            ctx: ExprContext::Load,
            range: name_range,
            node_index: AtomicNodeIndex::NONE,
        });

        let mut args = ThinVec::new();
        let mut keywords = ThinVec::new();
        if is_print {
            if self.at(TokenKind::RightShift) {
                let keyword_start = self.node_start();
                self.bump(TokenKind::RightShift);
                let file = self.parse_conditional_expression_or_higher().expr;
                keywords.push(ast::Keyword {
                    arg: Some(ast::Identifier {
                        id: self.intern_name("file"),
                        range: TextRange::empty(keyword_start),
                        node_index: AtomicNodeIndex::NONE,
                    }),
                    value: file,
                    range: self.node_range(keyword_start),
                    node_index: AtomicNodeIndex::NONE,
                });
                if !self.eat(TokenKind::Comma) {
                    return Some(self.python2_call_statement(func, args, keywords, start));
                }
            }
            while self.at_expr() {
                args.push(self.parse_conditional_expression_or_higher().expr);
                if !self.eat(TokenKind::Comma) {
                    break;
                }
            }
        } else {
            args.push(
                self.parse_conditional_expression_or_higher_impl(
                    ExpressionContext::default().with_in_excluded(),
                )
                .expr,
            );
            if self.eat(TokenKind::In) {
                args.push(self.parse_conditional_expression_or_higher().expr);
                if self.eat(TokenKind::Comma) {
                    args.push(self.parse_conditional_expression_or_higher().expr);
                }
            }
        }
        Some(self.python2_call_statement(func, args, keywords, start))
    }

    fn python2_call_statement(
        &mut self,
        func: Expr,
        args: ThinVec<Expr>,
        keywords: ThinVec<ast::Keyword>,
        start: TextSize,
    ) -> Stmt {
        let range = self.node_range(start);
        Stmt::Expr(ast::StmtExpr {
            value: Box::new(call(func, args, keywords, range)),
            range,
            node_index: AtomicNodeIndex::NONE,
        })
    }

    /// Notes `from __future__ import print_function`, after which `print` is a name, and
    /// `unicode_literals`, after which a string without a prefix is `unicode`.
    pub(super) fn note_python2_future_import(&mut self, import: &ast::StmtImportFrom) {
        if import.level != 0
            || !import
                .module
                .as_ref()
                .is_some_and(|module| module.as_str() == "__future__")
        {
            return;
        }
        for alias in &import.names {
            match alias.name.as_str() {
                "print_function" => self.python2_print_function = true,
                "unicode_literals" => self.python2_unicode_literals = true,
                _ => {}
            }
        }
    }

    /// Parses `` `x` ``, at the first backtick, as `repr(x)`.
    pub(super) fn parse_python2_backticks(&mut self) -> Expr {
        let start = self.node_start();
        let opening = self.current_token_range();
        self.bump(TokenKind::Question);
        let value = self
            .parse_expression_list(ExpressionContext::default())
            .expr;
        self.expect(TokenKind::Question);
        let func = Expr::Name(ast::ExprName {
            id: self.intern_name("repr"),
            ctx: ExprContext::Load,
            range: opening,
            node_index: AtomicNodeIndex::NONE,
        });
        call(
            func,
            thin_vec![value],
            ThinVec::new(),
            self.node_range(start),
        )
    }

    /// After `raise E`, at a comma: parses `, V` and `, T`, and gives `E(V)` or
    /// `E(V).with_traceback(T)`. A tuple `V` gives its items as the arguments, as Python 2 does.
    pub(super) fn parse_python2_raise_arguments(&mut self, exc: Expr, start: TextSize) -> Expr {
        self.bump(TokenKind::Comma);
        let value = self.parse_conditional_expression_or_higher().expr;
        // duckproof: what `E(V)` is made with depends on `V`: no arguments for `None`, the items
        // of a tuple, and `V` itself when it is already an `E`. Unless `V` is written as one
        // of those, or as a value that is none of them, which is not known: `(E, V)[0]`,
        // which evaluates both and raises `E`, made with arguments that are not checked.
        let args = match value {
            Expr::NoneLiteral(_) => ThinVec::new(),
            Expr::Tuple(tuple) => tuple.elts.into_iter().collect(),
            value @ (Expr::StringLiteral(_)
            | Expr::BytesLiteral(_)
            | Expr::NumberLiteral(_)
            | Expr::FString(_)
            | Expr::BinOp(_)
            | Expr::List(_)
            | Expr::Dict(_)) => thin_vec![value],
            value => {
                let mut items = vec![exc, value];
                if self.eat(TokenKind::Comma) {
                    items.push(self.parse_conditional_expression_or_higher().expr);
                }
                return self.python2_first_of(items, start);
            }
        };
        let raised = call(exc, args, ThinVec::new(), self.node_range(start));
        if !self.eat(TokenKind::Comma) {
            return raised;
        }
        let traceback = self.parse_conditional_expression_or_higher().expr;
        let method = Expr::Attribute(ast::ExprAttribute {
            value: Box::new(raised),
            attr: ast::Identifier {
                id: self.intern_name("with_traceback"),
                range: TextRange::empty(traceback.start()),
                node_index: AtomicNodeIndex::NONE,
            },
            ctx: ExprContext::Load,
            range: self.node_range(start),
            node_index: AtomicNodeIndex::NONE,
        });
        call(
            method,
            thin_vec![traceback],
            ThinVec::new(),
            self.node_range(start),
        )
    }

    /// `(items...)[0]`: each item evaluated, and the first given.
    fn python2_first_of(&mut self, items: Vec<Expr>, start: TextSize) -> Expr {
        let range = self.node_range(start);
        Expr::Subscript(ast::ExprSubscript {
            value: Box::new(Expr::Tuple(ast::ExprTuple {
                elts: items,
                ctx: ExprContext::Load,
                parenthesized: true,
                range,
                node_index: AtomicNodeIndex::NONE,
            })),
            slice: Box::new(Expr::NumberLiteral(ast::ExprNumberLiteral {
                value: ast::Number::Int(ast::Int::ZERO),
                range: TextRange::empty(range.end()),
                node_index: AtomicNodeIndex::NONE,
            })),
            ctx: ExprContext::Load,
            range,
            node_index: AtomicNodeIndex::NONE,
        })
    }

    /// After `except E`, at a comma: parses the target of `except E, target:`. A name is the
    /// handler's name; anything else is assigned from a made-up name, by the statement
    /// returned, to go at the start of the handler.
    pub(super) fn parse_python2_except_target(&mut self) -> (ast::Identifier, Option<Stmt>) {
        self.bump(TokenKind::Comma);
        let mut target = self.parse_conditional_expression_or_higher().expr;
        if let Expr::Name(name) = target {
            return (
                ast::Identifier {
                    id: name.id,
                    range: name.range,
                    node_index: AtomicNodeIndex::NONE,
                },
                None,
            );
        }
        helpers::set_expr_ctx(&mut target, ExprContext::Store);
        let name = self.python2_made_up_name();
        let range = target.range();
        let assign = assign(target, name.clone(), range);
        (
            ast::Identifier {
                id: name,
                range,
                node_index: AtomicNodeIndex::NONE,
            },
            Some(assign),
        )
    }

    /// A name for something Python 2 code leaves unnamed (the exception of `except E, x.y:`),
    /// that no code can name: `.0`, `.1`.
    fn python2_made_up_name(&mut self) -> Name {
        let name = format!(".{}", self.python2_made_up_names);
        self.python2_made_up_names += 1;
        self.intern_name(&name)
    }

    /// Parses a tuple parameter, `(b, c)` or `(b, c)=default`, at the opening parenthesis. A
    /// parenthesized name, `(b)`, is just the name.
    pub(super) fn parse_python2_tuple_parameter(
        &mut self,
        start: TextSize,
    ) -> ast::ParameterWithDefault {
        let mut target = self.parse_conditional_expression_or_higher().expr;
        let identifier = if let Expr::Name(name) = &target {
            ast::Identifier {
                id: name.id.clone(),
                range: name.range,
                node_index: AtomicNodeIndex::NONE,
            }
        } else {
            if !is_tuple_of_names(&target) {
                self.add_error(
                    ParseErrorType::OtherError(
                        "A tuple parameter can hold only names and tuples".to_string(),
                    ),
                    &target,
                );
            }
            helpers::set_expr_ctx(&mut target, ExprContext::Store);
            let name = self.intern_name(&tuple_parameter_name(&target));
            let range = target.range();
            self.python2_unpackings.push(Unpacking {
                name: name.clone(),
                target,
            });
            ast::Identifier {
                id: name,
                range,
                node_index: AtomicNodeIndex::NONE,
            }
        };
        let parameter = ast::Parameter {
            range: self.node_range(start),
            name: identifier,
            annotation: None,
            node_index: AtomicNodeIndex::NONE,
        };
        let default = self
            .eat(TokenKind::Equal)
            .then(|| Box::new(self.parse_conditional_expression_or_higher().expr));
        ast::ParameterWithDefault {
            range: self.node_range(start),
            parameter,
            default,
            node_index: AtomicNodeIndex::NONE,
        }
    }

    /// How many tuple parameters are waiting to be unpacked: taken before a function's
    /// parameters are parsed, to take its own with [`Parser::take_python2_unpackings`].
    pub(super) fn python2_unpackings_mark(&self) -> usize {
        self.python2_unpackings.len()
    }

    pub(super) fn take_python2_unpackings(&mut self, mark: usize) -> Vec<Unpacking> {
        self.python2_unpackings.split_off(mark)
    }

    /// Puts the unpacking of a function's tuple parameters at the start of its body, after its
    /// docstring.
    pub(super) fn unpack_python2_parameters(body: &mut ast::Suite, unpackings: Vec<Unpacking>) {
        if unpackings.is_empty() {
            return;
        }
        let at = usize::from(body.first().is_some_and(
            |stmt| matches!(stmt, Stmt::Expr(expr) if expr.value.is_string_literal_expr()),
        ));
        for (index, unpacking) in unpackings.into_iter().enumerate() {
            let range = unpacking.target.range();
            body.insert(at + index, assign(unpacking.target, unpacking.name, range));
        }
    }

    /// A lambda's body, with its tuple parameters unpacked: `(lambda k, v: body)(*.0)`.
    pub(super) fn unpack_python2_lambda_parameters(
        &mut self,
        mut body: Expr,
        unpackings: Vec<Unpacking>,
    ) -> Expr {
        for unpacking in unpackings.into_iter().rev() {
            body = self.unpack_into_lambda(body, unpacking.name, unpacking.target);
        }
        body
    }

    fn unpack_into_lambda(&mut self, body: Expr, name: Name, target: Expr) -> Expr {
        let range = target.range();
        let Expr::Tuple(tuple) = target else {
            return body;
        };
        let mut args = ThinVec::new();
        let mut nested = Vec::new();
        for element in tuple.elts {
            let identifier = match element {
                Expr::Name(name) => ast::Identifier {
                    id: name.id,
                    range: name.range,
                    node_index: AtomicNodeIndex::NONE,
                },
                element => {
                    let name = self.intern_name(&tuple_parameter_name(&element));
                    let range = element.range();
                    nested.push((name.clone(), element));
                    ast::Identifier {
                        id: name,
                        range,
                        node_index: AtomicNodeIndex::NONE,
                    }
                }
            };
            let range = identifier.range;
            args.push(ast::ParameterWithDefault {
                parameter: ast::Parameter {
                    name: identifier,
                    annotation: None,
                    range,
                    node_index: AtomicNodeIndex::NONE,
                },
                default: None,
                range,
                node_index: AtomicNodeIndex::NONE,
            });
        }
        let mut body = body;
        for (name, element) in nested.into_iter().rev() {
            body = self.unpack_into_lambda(body, name, element);
        }
        let lambda = Expr::Lambda(ast::ExprLambda {
            parameters: Some(Box::new(ast::Parameters {
                args,
                range,
                ..ast::Parameters::default()
            })),
            body: Box::new(body),
            range,
            node_index: AtomicNodeIndex::NONE,
        });
        let packed = Expr::Starred(ast::ExprStarred {
            value: Box::new(name_expr(name, range, ExprContext::Load)),
            ctx: ExprContext::Load,
            range,
            node_index: AtomicNodeIndex::NONE,
        });
        call(lambda, thin_vec![packed], ThinVec::new(), range)
    }
}

/// The name of a tuple parameter: the tuple, written out, `(b, (c, d))`.
fn tuple_parameter_name(expr: &Expr) -> String {
    match expr {
        Expr::Name(name) => name.id.to_string(),
        Expr::Tuple(tuple) => {
            let elements: Vec<String> = tuple.elts.iter().map(tuple_parameter_name).collect();
            if elements.len() == 1 {
                format!("({},)", elements[0])
            } else {
                format!("({})", elements.join(", "))
            }
        }
        _ => "(...)".to_string(),
    }
}

/// Whether `expr` is a tuple of names and tuples of them, as a tuple parameter is.
fn is_tuple_of_names(expr: &Expr) -> bool {
    match expr {
        Expr::Name(_) => true,
        Expr::Tuple(tuple) => tuple.elts.iter().all(is_tuple_of_names),
        _ => false,
    }
}

fn name_expr(id: Name, range: TextRange, ctx: ExprContext) -> Expr {
    Expr::Name(ast::ExprName {
        id,
        ctx,
        range,
        node_index: AtomicNodeIndex::NONE,
    })
}

/// `func(args, keywords)`, spanning `range`.
fn call(
    func: Expr,
    args: ThinVec<Expr>,
    keywords: ThinVec<ast::Keyword>,
    range: TextRange,
) -> Expr {
    Expr::Call(ast::ExprCall {
        func: Box::new(func),
        arguments: ast::Arguments {
            args,
            keywords,
            range,
            node_index: AtomicNodeIndex::NONE,
        },
        range_start: range.start(),
        node_index: AtomicNodeIndex::NONE,
    })
}

/// `target = name`.
fn assign(target: Expr, name: Name, range: TextRange) -> Stmt {
    Stmt::Assign(ast::StmtAssign {
        targets: vec![target],
        value: Box::new(name_expr(name, range, ExprContext::Load)),
        range,
        node_index: AtomicNodeIndex::NONE,
    })
}
