//! Local Rust v1 scores over unexpanded syntax, per function or closure.
//! Cyclomatic starts at 1. Add one per if, conditional loop, `?`, let-else,
//! short-circuit operator, match guard and match arm after the first.
//! Cognitive starts at 0. Add 1 + nesting for if, loops and match; add a
//! flat 1 for else, else-if, let-else, guards, labelled jumps and each run
//! of the same short-circuit operator. Parentheses begin a new run.
//! Macro token trees and calls (including recursion) are opaque.

use syn::visit::{self, Visit};
use syn::{BinOp, Expr};

#[derive(Default)]
pub(super) struct Score {
    decisions: u64,
    cognitive: u64,
    depth: u64,
}

impl Score {
    pub(super) fn value(&self, id: &str) -> u64 {
        if id == "rust-cyclomatic-complexity" {
            self.decisions + 1
        } else {
            self.cognitive
        }
    }

    fn branch(&mut self, expr: &syn::ExprIf, chained: bool) {
        self.decisions += 1;
        self.cognitive += if chained { 1 } else { 1 + self.depth };
        self.visit_expr(&expr.cond);
        self.depth += 1;
        self.visit_block(&expr.then_branch);
        self.depth -= 1;
        if let Some((_, other)) = &expr.else_branch {
            if let Expr::If(next) = other.as_ref() {
                self.branch(next, true);
            } else {
                self.cognitive += 1;
                self.depth += 1;
                self.visit_expr(other);
                self.depth -= 1;
            }
        }
    }
}

impl<'a> Visit<'a> for Score {
    // Functions visits nested definitions separately, each with a fresh score.
    fn visit_item(&mut self, _: &'a syn::Item) {}
    fn visit_expr_closure(&mut self, _: &'a syn::ExprClosure) {}

    fn visit_local(&mut self, local: &'a syn::Local) {
        if local.init.as_ref().is_some_and(|i| i.diverge.is_some()) {
            self.decisions += 1;
            self.cognitive += 1;
        }
        visit::visit_local(self, local);
    }

    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::If(e) => return self.branch(e, false),
            Expr::While(_) | Expr::ForLoop(_) | Expr::Loop(_) | Expr::Match(_) => {
                self.cognitive += 1 + self.depth;
                match expr {
                    Expr::Match(e) => {
                        let guards = e.arms.iter().filter(|arm| arm.guard.is_some()).count() as u64;
                        self.decisions += e.arms.len().saturating_sub(1) as u64 + guards;
                        self.cognitive += guards;
                    }
                    Expr::Loop(_) => {}
                    _ => self.decisions += 1,
                }
                self.depth += 1;
                visit::visit_expr(self, expr);
                self.depth -= 1;
                return;
            }
            Expr::Binary(e) if matches!(e.op, BinOp::And(_) | BinOp::Or(_)) => {
                self.decisions += 1;
                // Rust parses a chain left-associatively.
                let continues = matches!(&*e.left, Expr::Binary(left)
                    if matches!((&left.op, &e.op), (BinOp::And(_), BinOp::And(_)) | (BinOp::Or(_), BinOp::Or(_))));
                self.cognitive += u64::from(!continues);
            }
            Expr::Try(_) => self.decisions += 1,
            Expr::Break(e) if e.label.is_some() => self.cognitive += 1,
            Expr::Continue(e) if e.label.is_some() => self.cognitive += 1,
            _ => {}
        }
        visit::visit_expr(self, expr);
    }
}
