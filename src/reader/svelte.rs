use crate::analysis::AnalysisContext;
use crate::model::FunctionInfo;
use crate::reader::ReaderSpec;
use crate::token::Token;

pub static SPEC: ReaderSpec = ReaderSpec {
    extensions: &["svelte"],
    language_names: &["svelte"],
    conditions: &["if", "for", "while", "catch", "&&", "||", "??", "case", "?"],
    tokenize: super::markup::tokenize_svelte,
    analyze,
};

pub fn analyze(
    _filename: &str,
    tokens: Vec<Token>,
    context: &mut AnalysisContext,
) -> Result<(), String> {
    let mut module = context.global_pseudo_function.clone();
    let mut component = FunctionInfo::new(
        "(component)",
        context.fileinfo.filename.clone(),
        0,
    );
    component.nloc = 0;
    component.token_count = 0;
    component.end_line = 0;
    let mut owner_module = false;
    set_owner(context, &component);
    let mut script: Option<(Vec<Token>, bool, i64)> = None;
    let mut markup = Vec::new();
    let mut line = 1_i64;

    for token in tokens {
        let token_line = line;
        line += token.newline_count();
        if component.start_line == 0
            && !owner_module
            && token.is_code()
            && !token.text.trim().is_empty()
            && !token.text.starts_with("<script")
            && token.text != "</script>"
        {
            set_component_start(context, &mut component, token_line);
        }
        if token.text.starts_with("<script") {
            if !markup.is_empty() {
                super::javascript::analyze("markup", std::mem::take(&mut markup), context)?;
            }
            if let Some((pending, _, _)) = script.take() {
                super::javascript::analyze("script", pending, context)?;
            }
            if owner_module {
                sync_owner(context, &mut module);
            } else {
                sync_owner(context, &mut component);
            }
            let module_script = super::markup::is_module_script(&token.text);
            switch_owner(
                context,
                module_script,
                &mut module,
                &mut component,
                &mut owner_module,
            );
            emit_tag_newlines(context, token.newline_count());
            script = Some((Vec::new(), module_script, context.current_line));
            continue;
        }
        if token.text == "</script>" {
            if let Some((script_tokens, module_script, script_start)) = script.take() {
                let first_line = first_code_line(&script_tokens, script_start);
                if !module_script && component.start_line == 0 {
                    set_component_start(context, &mut component, first_line.unwrap_or(0));
                }
                super::javascript::analyze("script", script_tokens, context)?;
                context.record_implied_semicolon();
                if module_script {
                    sync_owner(context, &mut module);
                } else {
                    sync_owner(context, &mut component);
                }
                switch_owner(
                    context,
                    false,
                    &mut module,
                    &mut component,
                    &mut owner_module,
                );
            }
            emit_tag_newlines(context, token.newline_count());
            continue;
        }
        if let Some((script_tokens, _, _)) = script.as_mut() {
            script_tokens.push(token);
            continue;
        }

        markup.push(token);
    }

    if let Some((script_tokens, module_script, script_start)) = script.take() {
        let first_line = first_code_line(&script_tokens, script_start);
        if !module_script && component.start_line == 0 {
            set_component_start(context, &mut component, first_line.unwrap_or(0));
        }
        super::javascript::analyze("script", script_tokens, context)?;
        if module_script {
            sync_owner(context, &mut module);
        } else {
            sync_owner(context, &mut component);
        }
        owner_module = module_script;
    }

    if !markup.is_empty() {
        if owner_module {
            switch_owner(
                context,
                false,
                &mut module,
                &mut component,
                &mut owner_module,
            );
        }
        super::javascript::analyze("markup", std::mem::take(&mut markup), context)?;
    }

    if owner_module {
        finish_open_function(context, &mut module);
    } else {
        finish_open_function(context, &mut component);
    }
    sync_owner(context, &mut module);
    sync_owner(context, &mut component);
    if component.start_line != 0 && component.end_line < component.start_line {
        component.end_line = component.start_line;
    }
    if component.start_line != 0 && !context.forgive_global {
        context.fileinfo.function_list.push(component);
    }
    set_owner(context, &module);
    context.stacked_functions.clear();
    context.nesting_stack.clear();
    Ok(())
}

fn set_owner(context: &mut AnalysisContext, owner: &FunctionInfo) {
    context.current_function = owner.clone();
    context.global_pseudo_function = owner.clone();
}

fn set_component_start(
    context: &mut AnalysisContext,
    component: &mut FunctionInfo,
    line: i64,
) {
    if line == 0 || component.start_line != 0 {
        return;
    }
    component.start_line = line;
    if context.current_function.name == "(component)" {
        context.current_function.start_line = line;
    }
    if context.global_pseudo_function.name == "(component)" {
        context.global_pseudo_function.start_line = line;
    }
    if let Some(enclosing) = context
        .stacked_functions
        .iter_mut()
        .rev()
        .find(|function| function.name == "(component)")
    {
        enclosing.start_line = line;
    }
}

fn sync_owner(context: &AnalysisContext, owner: &mut FunctionInfo) {
    if context.current_function.name == owner.name {
        *owner = context.current_function.clone();
    } else if let Some(enclosing) = context
        .stacked_functions
        .iter()
        .rev()
        .find(|function| function.name == owner.name)
    {
        *owner = enclosing.clone();
    }
}

fn switch_owner(
    context: &mut AnalysisContext,
    next_module: bool,
    module: &mut FunctionInfo,
    component: &mut FunctionInfo,
    owner_module: &mut bool,
) {
    if *owner_module {
        finish_open_function(context, module);
    } else {
        finish_open_function(context, component);
    }
    let next = if next_module {
        module.clone()
    } else {
        component.clone()
    };
    set_owner(context, &next);
    *owner_module = next_module;
}

fn finish_open_function(context: &mut AnalysisContext, owner: &mut FunctionInfo) {
    if context.current_function.name == "*global*"
        || context.current_function.name == "(component)"
    {
        sync_owner(context, owner);
        return;
    }
    let end_line = context.current_function.end_line;
    context.end_of_function();
    while context.current_function.name != owner.name
        && !matches!(
            context.current_function.name.as_str(),
            "*global*" | "(component)"
        )
    {
        context.forgive = true;
        context.end_of_function();
    }
    sync_owner(context, owner);
    if context.current_function.name == owner.name {
        owner.end_line = owner.end_line.max(end_line);
        context.current_function.end_line = owner.end_line;
    }
}

fn first_code_line(tokens: &[Token], start_line: i64) -> Option<i64> {
    let mut line = start_line;
    for token in tokens {
        if token.is_code() && !token.text.trim().is_empty() {
            return Some(line);
        }
        line += token.newline_count();
    }
    None
}

fn emit_tag_newlines(context: &mut AnalysisContext, count: i64) {
    for _ in 0..count {
        let _ = context.process_token(Token::newline());
    }
}
