use crate::domain::context::AnalysisContext;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArmPhase {
    Subject,
    Pattern,
    Body,
}

#[derive(Clone, Copy)]
struct ArmScope {
    depth: usize,
    phase: ArmPhase,
    counts_arm: bool,
}

impl ArmScope {
    fn arm_token(&mut self, token: &str) -> bool {
        if self.phase == ArmPhase::Subject {
            return false;
        }
        if token == "|" {
            self.phase = ArmPhase::Pattern;
            return false;
        }
        if self.phase != ArmPhase::Pattern {
            return false;
        }
        let counts = self.counts_arm;
        self.counts_arm = true;
        self.phase = ArmPhase::Body;
        counts
    }
}

/// Shared `match` / `try` / `function` arm counter for ML-family readers (OCaml, F#).
#[derive(Default)]
pub(crate) struct ArmTracker {
    scopes: Vec<ArmScope>,
}

impl ArmTracker {
    pub(crate) fn new() -> Self {
        Self { scopes: Vec::new() }
    }

    pub(crate) fn adds_decision(&mut self, token: &str, depth: usize) -> bool {
        match token {
            "match" | "try" => {
                self.scopes.push(ArmScope {
                    depth,
                    phase: ArmPhase::Subject,
                    counts_arm: token == "try",
                });
                false
            }
            "function" => {
                self.scopes.push(ArmScope {
                    depth,
                    phase: ArmPhase::Pattern,
                    counts_arm: false,
                });
                false
            }
            "with" => {
                self.start_arms(depth);
                false
            }
            "->" | "|" => {
                if let Some(scope) = self.scopes.last_mut() {
                    if scope.depth == depth {
                        return scope.arm_token(token);
                    }
                }
                false
            }
            _ => false,
        }
    }

    pub(crate) fn in_pattern(&self, depth: usize) -> bool {
        self.scopes
            .last()
            .is_some_and(|scope| scope.depth == depth && scope.phase == ArmPhase::Pattern)
    }

    pub(crate) fn close_to(&mut self, depth: usize) {
        while self.scopes.last().is_some_and(|scope| scope.depth > depth) {
            self.scopes.pop();
        }
    }

    fn start_arms(&mut self, depth: usize) {
        for index in (0..self.scopes.len()).rev() {
            let scope = &mut self.scopes[index];
            if scope.depth != depth {
                return;
            }
            if scope.phase == ArmPhase::Subject {
                scope.phase = ArmPhase::Pattern;
                self.scopes.truncate(index + 1);
                return;
            }
        }
    }
}

/// Folds a candidate binding that turned out to be a value (not a function) back into its enclosing function.
pub(crate) fn fold_into_enclosing_function(context: &mut AnalysisContext) {
    let enclosing = context
        .stacked_functions
        .pop()
        .unwrap_or_else(|| context.global_pseudo_function.clone());
    let dropped = std::mem::replace(&mut context.current_function, enclosing);
    context.current_function.nloc += dropped.nloc;
    context.current_function.token_count += dropped.token_count;
}
