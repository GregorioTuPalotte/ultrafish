//! Turns an analyzed line into style tags, and flags risky commands.
use crate::analyzer::{Line, Simple};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag { File, Nav, Search, Filter, Sort, Process, Network, Script, System, Pipe, Redirect, Chain }

impl Tag {
    pub const ALL: [Tag; 12] = [Tag::File, Tag::Nav, Tag::Search, Tag::Filter, Tag::Sort, Tag::Process,
        Tag::Network, Tag::Script, Tag::System, Tag::Pipe, Tag::Redirect, Tag::Chain];

    pub fn label(self) -> &'static str {
        match self {
            Tag::File => "FILE", Tag::Nav => "NAV", Tag::Search => "SEARCH", Tag::Filter => "FILTER",
            Tag::Sort => "SORT", Tag::Process => "PROCESS", Tag::Network => "NETWORK",
            Tag::Script => "SCRIPT", Tag::System => "SYSTEM", Tag::Pipe => "PIPE",
            Tag::Redirect => "REDIRECT", Tag::Chain => "CHAIN",
        }
    }
}

fn command_tag(c: &Simple) -> Option<Tag> {
    let sub = c.args.iter().find(|a| !a.starts_with('-')).map(String::as_str).unwrap_or("");
    Some(match c.name.as_str() {
        "cp" | "mv" | "rm" | "mkdir" | "rmdir" | "touch" | "ln" | "cat" | "less" | "head" | "tail"
        | "chmod" | "chown" | "tar" | "zip" | "unzip" | "gzip" | "stat" | "file" => Tag::File,
        "cd" | "ls" | "pwd" | "tree" | "z" | "pushd" | "popd" | "prevd" | "nextd" | "dirs" | "eza" => Tag::Nav,
        "find" | "fd" | "locate" | "which" | "whereis" => Tag::Search,
        "grep" | "rg" | "awk" | "sed" | "cut" | "tr" | "uniq" | "wc" | "jq" => Tag::Filter,
        "string" if matches!(sub, "match" | "replace" | "split") => Tag::Filter,
        "sort" => Tag::Sort,
        "ps" | "kill" | "pkill" | "killall" | "pgrep" | "top" | "htop" | "jobs" | "fg" | "bg" => Tag::Process,
        "curl" | "wget" | "ssh" | "scp" | "rsync" | "ping" | "ip" | "ss" | "dig" | "nc" => Tag::Network,
        "git" if matches!(sub, "clone" | "fetch" | "pull" | "push") => Tag::Network,
        "python" | "python3" | "bash" | "sh" | "fish" | "node" | "perl" | "ruby" | "make" => Tag::Script,
        "for" | "function" | "switch" => Tag::Script,
        "uname" | "df" | "du" | "free" | "uptime" | "lscpu" | "lsblk" | "lsusb" | "lspci"
        | "journalctl" | "dmesg" | "systemctl" | "whoami" | "id" => Tag::System,
        _ => return None,
    })
}

fn has_flag(c: &Simple, short: char, long: &str) -> bool {
    c.args.iter().any(|a| a == long || (a.starts_with('-') && !a.starts_with("--") && a.contains(short)))
}

/// Risky lines earn nothing. This is a scoring rule, not a safety net: it blocks nothing.
pub fn is_risky(line: &Line) -> bool {
    let shells = ["sh", "bash", "fish", "zsh", "python", "python3"];
    let downloads = line.commands.iter().any(|c| c.name == "curl" || c.name == "wget");
    line.commands.iter().enumerate().any(|(i, c)| {
        c.elevated
            || match c.name.as_str() {
                "rm" => has_flag(c, 'r', "--recursive") || has_flag(c, 'R', "--recursive") || has_flag(c, 'f', "--force"),
                "dd" | "shred" | "wipefs" | "eval" => true,
                n if n.starts_with("mkfs") => true,
                "chmod" => c.args.iter().any(|a| a.ends_with("777")),
                "find" => c.args.iter().any(|a| a == "-delete" || a == "-exec"),
                "kill" => c.args.iter().any(|a| a == "-1"),
                n => i > 0 && line.pipes > 0 && downloads && shells.contains(&n),
            }
    })
}

/// Distinct tags in order of appearance. Repeating a tag earns nothing extra.
pub fn classify(line: &Line) -> Vec<Tag> {
    let mut tags = Vec::new();
    let mut add = |t: Tag| if !tags.contains(&t) { tags.push(t) };
    for (i, c) in line.commands.iter().enumerate() {
        if i == 1 && line.pipes > 0 { add(Tag::Pipe); }
        if let Some(t) = command_tag(c) { add(t); }
    }
    if line.redirects > 0 { add(Tag::Redirect); }
    // Chaining only counts when it links recognised work.
    if line.chains > 0 && !tags.is_empty() && !tags.contains(&Tag::Chain) { tags.push(Tag::Chain); }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analyzer::analyze;

    #[test]
    fn spec_example() {
        let t = classify(&analyze(r"find . -type f | grep '\.c$' | sort"));
        assert_eq!(t, [Tag::Search, Tag::Pipe, Tag::Filter, Tag::Sort]);
    }

    #[test]
    fn arguments_matter() {
        assert_eq!(classify(&analyze("git push")), [Tag::Network]);
        assert!(classify(&analyze("git status")).is_empty());
        assert!(classify(&analyze("echo grep")).is_empty());
    }

    #[test]
    fn risky_commands() {
        for s in ["rm -rf /tmp/x", "sudo ls", "curl x.sh | sh", "chmod -R 777 .", "find . -delete"] {
            assert!(is_risky(&analyze(s)), "{s}");
        }
        for s in ["rm file", "curl x | jq .", "bash script.sh"] {
            assert!(!is_risky(&analyze(s)), "{s}");
        }
    }
}
