//! Permission policy and the controller's gate contract.
//!
//! Rules are last-match-wins with the lattice `deny > ask > allow`. The server
//! supplies a gate that can block on a user reply; tests use `AllowAll`.

use crate::tools::ToolCall;

/// One rule effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Allow,
    Ask,
    Deny,
}

/// One ordered rule. `*` wildcards are supported in both action and resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub action: String,
    pub resource: String,
    pub effect: Effect,
}

impl Rule {
    /// Shorthand constructor.
    pub fn new(action: &str, resource: &str, effect: Effect) -> Self {
        Self {
            action: action.to_owned(),
            resource: resource.to_owned(),
            effect,
        }
    }
}

/// Ordered rules; the last match wins.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    rules: Vec<Rule>,
}

impl Policy {
    /// Builds a policy from rules in evaluation order.
    pub fn new(rules: Vec<Rule>) -> Self {
        Self { rules }
    }

    /// Default `build` policy: broad allow, destructive actions ask.
    pub fn build() -> Self {
        Self::new(vec![
            Rule::new("*", "*", Effect::Allow),
            Rule::new("terminal.run", "*", Effect::Ask),
            Rule::new("terminal.send", "*", Effect::Ask),
            Rule::new("terminal.close", "*", Effect::Ask),
            Rule::new("blueprint.deleteSchema", "*", Effect::Ask),
            Rule::new("blueprint.deleteDraft", "*", Effect::Ask),
        ])
    }

    /// Full access: allow mutations and standard shell commands, but keep explicit deny rules.
    pub fn full() -> Self {
        Self::new(vec![
            Rule::new("*", "*", Effect::Allow),
            Rule::new("terminal.run", "rm -rf *", Effect::Deny),
            Rule::new("terminal.run", "sudo *", Effect::Deny),
        ])
    }

    /// Default `plan` policy: read/inspect allowed, mutations denied.
    pub fn plan() -> Self {
        Self::new(vec![
            Rule::new("*", "*", Effect::Deny),
            Rule::new("workspace.read_file", "*", Effect::Allow),
            Rule::new("workspace.list_dir", "*", Effect::Allow),
            Rule::new("workspace.search_file", "*", Effect::Allow),
            Rule::new("workspace.delete_temp_file", "*", Effect::Allow),
            Rule::new("workspace.searchFunctions", "*", Effect::Allow),
            Rule::new("workspace.getFunction", "*", Effect::Allow),
            Rule::new("workspace.traceSymbol", "*", Effect::Allow),
            Rule::new("workspace.setFocus", "*", Effect::Allow),
            Rule::new("workspace.clearFocus", "*", Effect::Allow),
            Rule::new("workspace.checkBlueprint", "*", Effect::Allow),
            Rule::new("workspace.invokeFn", "*", Effect::Allow),
            Rule::new("flow.run", "*", Effect::Allow),
            Rule::new("blueprint.listSchemas", "*", Effect::Allow),
            Rule::new("goal.list", "*", Effect::Allow),
            Rule::new("goal.get", "*", Effect::Allow),
            Rule::new("concept.list", "*", Effect::Allow),
            Rule::new("concept.get", "*", Effect::Allow),
            Rule::new("plan.list", "*", Effect::Allow),
            Rule::new("plan.get", "*", Effect::Allow),
            Rule::new("tools.discover", "*", Effect::Allow),
            Rule::new("clock.get", "*", Effect::Allow),
            Rule::new("api.listWorkbench", "*", Effect::Allow),
            Rule::new("todo_write", "*", Effect::Allow),
            Rule::new("task", "*", Effect::Allow),
            Rule::new("terminal.read", "*", Effect::Allow),
            Rule::new("terminal.open", "*", Effect::Allow),
            Rule::new("ui.*", "*", Effect::Allow),
            Rule::new("app.*", "*", Effect::Allow),
        ])
    }

    /// Evaluates one action/resource; no match is `Ask`, never a silent allow.
    pub fn evaluate(&self, action: &str, resource: &str) -> Effect {
        self.rules
            .iter()
            .rev()
            .find(|rule| wildcard(&rule.action, action) && wildcard(&rule.resource, resource))
            .map(|rule| rule.effect)
            .unwrap_or(Effect::Ask)
    }

    /// Adds an allow rule for a tool, used by "always".
    pub fn remember_allow(&mut self, action: &str) {
        self.rules.push(Rule::new(action, "*", Effect::Allow));
    }
}

fn wildcard(pattern: &str, value: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if !pattern.contains('*') {
        return pattern == value;
    }
    let parts: Vec<&str> = pattern.split('*').collect();
    let mut rest = value;
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if index == 0 {
            if !rest.starts_with(part) {
                return false;
            }
            rest = &rest[part.len()..];
        } else if index == parts.len() - 1 {
            return rest.ends_with(part);
        } else if let Some(found) = rest.find(part) {
            rest = &rest[found + part.len()..];
        } else {
            return false;
        }
    }
    pattern.ends_with('*') || rest.is_empty()
}

/// True when a shell command contains a segment that is destructive by nature.
///
/// The command is split on shell separators and every segment is classified, so
/// `rm -fr /`, `sh -c 'rm -rf /'` and `echo x && rm -rf /` are all caught, unlike
/// the old prefix rule. Command substitutions are inspected too. This is a
/// guard beside the permission gate and the sandbox, never a replacement for
/// either: interpreters and obfuscation can still hide a command.
pub fn destructive_shell(command: &str) -> bool {
    if command
        .split(|ch| matches!(ch, ';' | '|' | '&' | '\n'))
        .any(|segment| segment_destructive(segment.trim()))
    {
        return true;
    }
    // `$(...)` and backticks run a second command inside one segment.
    command_substitutions(command)
        .iter()
        .any(|inner| destructive_shell(inner))
}

/// Extracts `$(...)` payloads (balanced, one level) and backtick payloads.
fn command_substitutions(command: &str) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    let mut found = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '$' && chars.get(index + 1) == Some(&'(') {
            let start = index + 2;
            let mut depth = 1;
            let mut end = start;
            while end < chars.len() && depth > 0 {
                match chars[end] {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                end += 1;
            }
            if depth == 0 {
                found.push(chars[start..end - 1].iter().collect());
            }
            index = end;
        } else if chars[index] == '`' {
            let start = index + 1;
            match chars[start..].iter().position(|ch| *ch == '`') {
                Some(offset) => {
                    found.push(chars[start..start + offset].iter().collect());
                    index = start + offset + 1;
                }
                None => index += 1,
            }
        } else {
            index += 1;
        }
    }
    found
}

/// Classifies one command segment; an inline shell script recurses once.
fn segment_destructive(segment: &str) -> bool {
    let mut tokens: Vec<&str> = segment.split_whitespace().collect();
    // Skip environment assignments: `FOO=bar rm ...`.
    while tokens.first().is_some_and(|token| token.contains('=')) {
        tokens.remove(0);
    }
    let Some((program, args)) = tokens.split_first() else {
        return false;
    };
    let program = program.trim_matches(|ch| matches!(ch, '\'' | '"'));
    // `/usr/bin/sudo` and `sudo` are the same command.
    let name = program.rsplit('/').next().unwrap_or(program);
    match name {
        "sudo" | "doas" | "mkfs" | "shutdown" | "reboot" | "halt" | "poweroff" => true,
        "dd" => args
            .iter()
            .any(|arg| arg.starts_with("of=") || arg.starts_with("if=/dev/")),
        "rm" => rm_is_destructive(args),
        // These wrappers run the command that follows.
        "env" | "xargs" | "eval" => segment_destructive(&args.join(" ")),
        "sh" | "bash" | "zsh" | "dash" => match args
            .iter()
            .position(|arg| arg.starts_with('-') && arg.trim_start_matches('-').contains('c'))
        {
            Some(index) => {
                let payload = args[index + 1..].join(" ");
                destructive_shell(payload.trim_matches(|ch| matches!(ch, '\'' | '"')))
            }
            None => false,
        },
        _ => false,
    }
}

/// True when an `rm` invocation is recursive and targets something outside a
/// relative project path (absolute, home, variable, parent segment or root glob).
fn rm_is_destructive(args: &[&str]) -> bool {
    let mut recursive = false;
    let mut targets: Vec<&str> = Vec::new();
    for arg in args {
        if arg.starts_with('-') && arg.len() > 1 {
            let flags = arg.trim_start_matches('-');
            if flags.contains('r') || flags.contains('R') {
                recursive = true;
            }
        } else if !arg.is_empty() {
            targets.push(arg);
        }
    }
    if !recursive {
        return false;
    }
    targets.iter().any(|target| {
        let target = target.trim_matches(|ch| matches!(ch, '\'' | '"'));
        target.starts_with('/')
            || target.starts_with('~')
            || target.starts_with('$')
            || target.contains("..")
            || target.contains('*')
            || target == "."
    })
}

/// The user's answer to a suspended permission request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionReply {
    Once,
    Always,
    /// Rejection, optionally carrying model-facing feedback.
    Reject(Option<String>),
}

/// Controller-facing gate. `ask` blocks until the server resolves the request.
pub trait PermissionGate {
    /// Evaluates the policy without asking.
    fn check(&self, call: &ToolCall) -> Effect;

    /// True when an approval prompt can reach a human and be answered.
    ///
    /// Defaults to true for in-process/test gates; a server gate with no
    /// attached UI stream overrides this so the dispatcher fails closed before
    /// persisting an unanswerable prompt.
    fn can_prompt(&self) -> bool {
        true
    }

    /// Suspends until the user answers.
    fn ask(&mut self, call: &ToolCall) -> PermissionReply;

    /// Persists an "always" allow rule.
    fn remember(&mut self, call: &ToolCall);
}

/// Test/default gate that allows everything.
#[derive(Default)]
pub struct AllowAll;

impl PermissionGate for AllowAll {
    fn check(&self, _call: &ToolCall) -> Effect {
        Effect::Allow
    }

    fn ask(&mut self, _call: &ToolCall) -> PermissionReply {
        PermissionReply::Once
    }

    fn remember(&mut self, _call: &ToolCall) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_match_wins_and_deny_asks_are_explicit() {
        let policy = Policy::new(vec![
            Rule::new("*", "*", Effect::Allow),
            Rule::new("terminal.run", "*", Effect::Ask),
            Rule::new("terminal.run", "git status*", Effect::Allow),
            Rule::new("terminal.run", "rm *", Effect::Deny),
        ]);
        assert_eq!(policy.evaluate("workspace.read_file", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("terminal.run", "*"), Effect::Ask);
        assert_eq!(policy.evaluate("terminal.run", "git status"), Effect::Allow);
        assert_eq!(policy.evaluate("terminal.run", "rm -rf /"), Effect::Deny);
        assert_eq!(Policy::default().evaluate("anything", "*"), Effect::Ask);
    }

    #[test]
    fn plan_mode_allows_reads_and_denies_mutations() {
        let policy = Policy::plan();
        assert_eq!(policy.evaluate("workspace.read_file", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("workspace.search_file", "*"), Effect::Allow);
        assert_eq!(
            policy.evaluate("workspace.delete_temp_file", "*"),
            Effect::Allow
        );
        assert_eq!(
            policy.evaluate("workspace.searchFunctions", "*"),
            Effect::Allow
        );
        assert_eq!(policy.evaluate("workspace.getFunction", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("blueprint.listSchemas", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("tools.discover", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("api.listWorkbench", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("api.upsertScenario", "*"), Effect::Deny);
        assert_eq!(policy.evaluate("todo_write", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("ui.switchView", "*"), Effect::Allow);
        assert_eq!(policy.evaluate("blueprint.upsertSchema", "*"), Effect::Deny);
        assert_eq!(policy.evaluate("terminal.run", "*"), Effect::Deny);
        // A rescan writes store/graph state, so plan must not allow it.
        assert_eq!(policy.evaluate("workspace.scanProject", "*"), Effect::Deny);
        let mut build = Policy::build();
        build.remember_allow("terminal.run");
        assert_eq!(build.evaluate("terminal.run", "*"), Effect::Allow);
    }

    #[test]
    fn destructive_shell_segments_are_caught() {
        assert!(destructive_shell("rm -rf /"));
        assert!(destructive_shell("rm -fr /"));
        assert!(destructive_shell("sh -c 'rm -rf /'"));
        assert!(destructive_shell("echo x && rm -rf /"));
        assert!(destructive_shell("sudo apt install x"));
        assert!(destructive_shell("dd if=/dev/zero of=/dev/sda"));
        assert!(destructive_shell("rm -rf *"));
        // Obfuscation the first guard version missed.
        assert!(destructive_shell("bash -lc 'rm -rf /'"));
        assert!(destructive_shell("env FOO=1 rm -rf /"));
        assert!(destructive_shell("echo $(rm -rf /)"));
        assert!(destructive_shell("rm -rf sub/../../etc"));
        assert!(destructive_shell("xargs rm -rf /"));
        // Normal cleanup stays allowed: relative target, no root glob.
        assert!(!destructive_shell("rm -rf node_modules"));
        assert!(!destructive_shell("git status"));
        assert!(!destructive_shell("cargo test -p fnscope-agent"));
        assert!(!destructive_shell("rm -f build.log"));
    }

    #[test]
    fn glob_matching_handles_prefix_suffix_and_middle() {
        assert!(wildcard("ui.*", "ui.switchView"));
        assert!(wildcard("*Schema", "blueprint.deleteSchema"));
        assert!(wildcard("a*b*c", "axbyc"));
        assert!(!wildcard("a*b*c", "axby"));
        assert!(!wildcard("terminal.run", "terminal.send"));
    }
}
