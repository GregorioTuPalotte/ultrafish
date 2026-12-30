//! Tokenizes a Fish command line into simple commands and operators.
//! Deliberately small: command substitutions stay inside their word.

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Simple {
    pub name: String,
    pub args: Vec<String>,
    /// Run through sudo/doas.
    pub elevated: bool,
}

#[derive(Debug, Default)]
pub struct Line {
    pub commands: Vec<Simple>,
    pub pipes: usize,
    pub redirects: usize,
    pub chains: usize,
}

enum Tok { Word(String), Pipe, Chain, Redirect }

fn lex(s: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut depth = 0u32;
    let mut it = s.chars().peekable();
    macro_rules! end {
        () => {
            if in_word {
                out.push(Tok::Word(std::mem::take(&mut word)));
                #[allow(unused_assignments)]
                { in_word = false; }
            }
        };
    }
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                if let Some(n) = it.next() {
                    if n != '\n' { word.push(n); in_word = true; }
                }
            }
            '\'' | '"' => {
                in_word = true;
                while let Some(n) = it.next() {
                    if n == c { break; }
                    if n == '\\' {
                        if let Some(m) = it.next() { word.push(m); }
                    } else {
                        word.push(n);
                    }
                }
            }
            '(' => { depth += 1; word.push(c); in_word = true; }
            ')' => { depth = depth.saturating_sub(1); word.push(c); in_word = true; }
            _ if depth > 0 => word.push(c),
            '#' if !in_word => {
                for n in it.by_ref() {
                    if n == '\n' { out.push(Tok::Chain); break; }
                }
            }
            ' ' | '\t' => end!(),
            ';' | '\n' => { end!(); out.push(Tok::Chain); }
            '|' => {
                end!();
                if it.next_if_eq(&'|').is_some() { out.push(Tok::Chain) } else { out.push(Tok::Pipe) }
            }
            '&' => {
                if it.next_if_eq(&'&').is_some() {
                    end!();
                    out.push(Tok::Chain);
                } else if it.next_if_eq(&'>').is_some() {
                    end!();
                    it.next_if_eq(&'>');
                    if it.next_if_eq(&'|').is_some() { out.push(Tok::Pipe) } else { out.push(Tok::Redirect) }
                } else if it.next_if_eq(&'|').is_some() {
                    end!();
                    out.push(Tok::Pipe);
                } else {
                    end!(); // background job
                }
            }
            '>' | '<' => {
                // "2>" : the fd number belongs to the operator.
                if in_word && word.chars().all(|d| d.is_ascii_digit()) {
                    word.clear();
                    in_word = false;
                }
                end!();
                it.next_if_eq(&'>');
                it.next_if_eq(&'?');
                if it.next_if_eq(&'|').is_some() {
                    out.push(Tok::Pipe);
                } else if it.next_if_eq(&'&').is_some() {
                    while it.next_if(|d| d.is_ascii_digit() || *d == '-').is_some() {}
                } else {
                    out.push(Tok::Redirect);
                }
            }
            _ => { word.push(c); in_word = true; }
        }
    }
    end!();
    out
}

fn is_assignment(w: &str) -> bool {
    w.split_once('=').is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

fn build(words: &mut Vec<String>) -> Option<Simple> {
    let mut elevated = false;
    let mut i = 0;
    while i < words.len() {
        let w = words[i].as_str();
        let base = w.rsplit('/').next().unwrap_or(w);
        if matches!(base, "sudo" | "doas") {
            elevated = true;
        } else if !(matches!(base, "env" | "command" | "builtin" | "exec" | "time" | "nice" | "nohup"
                        | "and" | "or" | "not" | "begin" | "if" | "while" | "else")
                    || is_assignment(w)
                    || (i > 0 && w.starts_with('-')))
        {
            break;
        }
        i += 1;
    }
    let mut rest = words.split_off(i.min(words.len()));
    words.clear();
    if rest.is_empty() {
        return None;
    }
    let first = rest.remove(0);
    let name = first.rsplit('/').next().unwrap_or(&first).to_string();
    Some(Simple { name, args: rest, elevated })
}

pub fn analyze(s: &str) -> Line {
    let mut line = Line::default();
    let mut words = Vec::new();
    let mut skip_target = false;
    let mut pending_chain = false;
    for t in lex(s) {
        match t {
            Tok::Word(w) => {
                if skip_target {
                    skip_target = false;
                } else {
                    if pending_chain {
                        line.chains += 1;
                        pending_chain = false;
                    }
                    words.push(w);
                }
            }
            Tok::Redirect => { line.redirects += 1; skip_target = true; }
            Tok::Pipe => { line.pipes += 1; line.commands.extend(build(&mut words)); }
            Tok::Chain => {
                line.commands.extend(build(&mut words));
                pending_chain = !line.commands.is_empty();
            }
        }
    }
    line.commands.extend(build(&mut words));
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_with_quotes() {
        let l = analyze(r#"find . -type f | grep '\.c$' | sort"#);
        assert_eq!(l.pipes, 2);
        assert_eq!(l.commands.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["find", "grep", "sort"]);
    }

    #[test]
    fn operators_inside_quotes_are_text() {
        let l = analyze("echo 'a | b && c > d' # | x");
        assert_eq!((l.pipes, l.chains, l.redirects, l.commands.len()), (0, 0, 0, 1));
    }

    #[test]
    fn redirects_chains_and_prefixes() {
        let l = analyze("sudo -E env A=1 /usr/bin/ls 2>/dev/null >>out; and echo hi;");
        assert_eq!((l.redirects, l.chains), (2, 1));
        assert!(l.commands[0].elevated);
        assert_eq!(l.commands[0].name, "ls");
        assert_eq!(analyze("ls 2>&1 | wc").redirects, 0);
    }
}
