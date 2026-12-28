//! Text that must never be touched automatically: addresses, code, commands,
//! secrets. Everything here is a cheap syntactic check on one chunk.

const TLDS: &[&str] = &[
    "com", "org", "net", "ru", "su", "рф", "io", "dev", "app", "ai", "me", "info", "biz", "ua", "by", "kz", "uk", "de", "fr",
    "eu", "us", "tv", "cc", "co", "gg", "ly", "to", "xyz", "online", "site", "store", "tech", "cloud", "edu", "gov", "local",
    "test", "md", "rs", "py", "js", "ts", "json", "toml", "yaml", "yml", "txt", "exe", "zip", "pdf", "png", "jpg", "html", "css",
    "sh", "cfg", "ini", "log", "docx", "xlsx",
];

const EXTENSIONS: &[&str] = &[
    "c", "h", "cpp", "hpp", "cc", "go", "rb", "java", "kt", "cs", "php", "lua", "sql", "xml", "svg", "iso", "deb", "rpm", "dll",
    "bat", "ps1", "mp3", "mp4", "avi", "mkv", "gif", "doc", "xls", "ppt", "csv", "tar", "gz", "rar", "so", "lib", "bin", "conf",
    "lock", "vue", "jsx", "tsx", "scss",
];

const COMMANDS: &[&str] = &[
    "git",
    "cargo",
    "rustc",
    "rustup",
    "npm",
    "npx",
    "pnpm",
    "yarn",
    "node",
    "deno",
    "bun",
    "python",
    "python3",
    "pip",
    "pip3",
    "docker",
    "podman",
    "kubectl",
    "helm",
    "terraform",
    "ansible",
    "ssh",
    "scp",
    "rsync",
    "curl",
    "wget",
    "sudo",
    "apt",
    "apt-get",
    "brew",
    "pacman",
    "dnf",
    "yum",
    "winget",
    "choco",
    "ls",
    "cd",
    "mkdir",
    "rm",
    "cp",
    "mv",
    "cat",
    "grep",
    "find",
    "chmod",
    "chown",
    "tar",
    "make",
    "cmake",
    "systemctl",
    "journalctl",
    "powershell",
    "cmd",
    "ping",
    "ipconfig",
    "ifconfig",
    "netstat",
    "echo",
    "export",
    "select",
    "insert",
    "delete",
    "update",
    "alter",
    "create",
    "drop",
    "vim",
    "nano",
    "code",
];

/// Does this chunk start a shell or SQL command line?
pub fn is_command(chunk: &str, next: Option<&str>) -> bool {
    // Ordinary English verbs count only when an argument that looks like one follows.
    const ALSO_WORDS: &[&str] = &[
        "find", "make", "cat", "echo", "export", "select", "insert", "delete", "update", "create", "drop", "alter", "code",
        "node", "helm",
    ];
    if !COMMANDS.contains(&chunk) {
        return false;
    }
    !ALSO_WORDS.contains(&chunk) || next.is_some_and(|n| n.starts_with(['-', '.', '/', '$', '*']) || n == "from" || n == "into")
}

/// Where the text is relative to quotation marks.
#[derive(Clone, Copy, Default, Debug)]
pub struct Quote {
    /// The mark that will close the quotation, and words left to wait for it.
    open: Option<(char, u8)>,
}

impl Quote {
    /// Is this chunk quoted, at least partly? `letter` tells whether a leading
    /// `"` stands for a letter.
    pub fn feed(&mut self, chunk: &str, letter: impl Fn() -> bool) -> bool {
        const LONGEST: u8 = 40;
        let body = chunk.trim_start_matches(['(', '[']);
        let (close, rest) = match self.open {
            Some((close, left)) => {
                self.open = (left > 0).then(|| (close, left - 1));
                (close, chunk)
            }
            None => {
                let Some(first) = body.chars().next() else { return false };
                let close = match first {
                    '"' | '`' => first,
                    '«' => '»',
                    '“' => '”',
                    '„' => '“',
                    _ => return false,
                };
                if first == '"' && letter() {
                    return false;
                }
                self.open = Some((close, LONGEST));
                (close, &body[first.len_utf8()..])
            }
        };
        if rest.contains(close) {
            self.open = None;
        }
        true
    }
}

pub fn is_protected(chunk: &str) -> bool {
    let bare = chunk.trim_start_matches(['<', '(', '"', '\'', '«']).trim_end_matches(['>', ')', '"', '\'', '»', ',', ';']);
    is_address(bare) || is_path_or_flag(chunk) || is_code(chunk) || is_secret(chunk)
}

fn is_address(s: &str) -> bool {
    if s.contains("://") || s.starts_with("www.") || s.starts_with("mailto:") {
        return true;
    }
    // @mention, #hashtag
    if let Some(rest) = s.strip_prefix(['@', '#']) {
        if rest.chars().count() > 1 && rest.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return true;
        }
    }
    let host = s.split(['/', ':', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("").trim_end_matches(['.', ',', '!', ')']);
    let Some((name, tld)) = host.rsplit_once('.') else { return false };
    let label = |l: &str| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if name.is_empty() || !name.split('.').all(label) {
        return false;
    }
    if name.len() >= 3 && name.is_ascii() && EXTENSIONS.contains(&tld) {
        return true;
    }
    let ip = tld.chars().all(|c| c.is_ascii_digit()) && !tld.is_empty();
    TLDS.contains(&tld.to_lowercase().as_str()) || ip || (s.contains('@') && label(tld))
}

fn is_path_or_flag(s: &str) -> bool {
    let c: Vec<char> = s.chars().collect();
    let alnum = |i: usize| c.get(i).is_some_and(|c| c.is_ascii_alphanumeric());
    let alpha = |i: usize| c.get(i).is_some_and(|c| c.is_ascii_alphabetic());
    (alpha(0) && c.get(1) == Some(&':') && matches!(c.get(2), Some('\\' | '/')))
        || (s.starts_with("\\\\") && alnum(2))
        || s.starts_with("~/")
        || s.starts_with("./")
        || s.starts_with("../")
        || (c.first() == Some(&'/') && alpha(1) && alnum(2))
        || (s.starts_with("--") && alpha(2))
        || (c.len() == 2 && c[0] == '-' && alpha(1))
        || (matches!(c.first(), Some('$' | '%'))
            && c.len() > 3
            && c[1..c.len() - 1].iter().all(|c| c.is_ascii_uppercase() || *c == '_'))
        || (1..c.len()).filter(|&i| matches!(c[i], '/' | '\\') && alnum(i - 1) && alnum(i + 1)).count() >= 2
}

fn is_code(s: &str) -> bool {
    if s.starts_with("__")
        || ["(c)", "(C)", "(r)", "(tm)", "C++", "c++", "C#", "c#", "F#", "&&", "||"].contains(&s.trim_end_matches([',', '.']))
    {
        return true;
    }
    const MARKS: &[&str] = &["::", "->", "=>", "==", "!=", "&&", "+=", "-=", "();", "</", "/>", "${", "{{", "```", "/*"];
    // `...` typed in the wrong layout is `///`, so only inner slashes count.
    if MARKS.iter().any(|m| s.contains(m)) || s.trim_end_matches('/').contains("//") || s == "//" {
        return true;
    }
    let c: Vec<char> = s.chars().collect();
    let word = |c: char| c.is_ascii_alphanumeric();
    // snake_case, call(), key=value, array[0]
    let inner = (1..c.len().saturating_sub(1)).any(|i| c[i] == '_' && word(c[i - 1]) && word(c[i + 1]));
    let call = s.find('(').is_some_and(|i| i > 1 && s.ends_with([')', ';', '(']) && s[..i].chars().all(word));
    let assign = s.find('=').is_some_and(|i| i > 0 && s[..i].chars().all(|c| word(c) || c == '-' || c == '_'));
    let index = s.find('[').is_some_and(|i| {
        i > 0 && s[i + 1..].find(']').is_some_and(|j| j > 0 && s[i + 1..i + 1 + j].bytes().all(|b| b.is_ascii_digit()))
    });
    inner || call || assign || index
}

/// Hashes, tokens and strong passwords.
fn is_secret(s: &str) -> bool {
    let n = s.chars().count();
    let digits = s.chars().filter(|c| c.is_ascii_digit()).count();
    if n >= 6 && digits > 0 && s.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return true;
    }
    if n >= 24 && digits > 0 && s.is_ascii() {
        return true;
    }
    looks_random(s)
}

/// Eight or more ASCII characters mixing at least three character classes.
pub fn looks_random(s: &str) -> bool {
    let body = s.trim_end_matches(['.', ',', '!', '?', ':', ';', ')']);
    let has = |f: fn(char) -> bool| body.chars().any(f) as u8;
    body.is_ascii()
        && body.len() >= 8
        && has(|c| c.is_ascii_lowercase())
            + has(|c| c.is_ascii_uppercase())
            + has(|c| c.is_ascii_digit())
            + has(|c| c.is_ascii_punctuation() && c != '\'' && c != '-')
            >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protects_technical_text() {
        for s in [
            "https://ya.ru/x?y=1",
            "www.site.com",
            "ghbdtn.com",
            "user@mail.ru",
            "a.b@corp.example",
            "@durov",
            "#rust",
            "C:\\Users\\me",
            "/etc/hosts",
            "~/src",
            "./run.sh",
            "--help",
            "-v",
            "$HOME",
            "C++",
            "__init__",
            "main.c",
            "std::fmt",
            "my_var",
            "foo()",
            "x=1",
            "a[0]",
            "Cargo.toml",
            "192.168.0.1",
            "d41d8cd98f00b204",
            "Tr0ub4dor&3",
            "src/bin/main",
            "=>",
        ] {
            assert!(is_protected(s) || s == "=>" && is_code(s), "{s}");
        }
    }

    #[test]
    fn leaves_words_alone() {
        for s in [
            "ghbdtn",
            "ghbdtn?",
            "k.,k.",
            "4e",
            "npuBeT",
            "9eJ|a?",
            "}|{enya",
            "bI",
            "privet!",
            "vj;tn",
            "'nj",
            "lj;lm",
            "и/или",
            "ghbdtn/",
            "/\\eto",
            "[jhjij",
            "|/|ropb",
            "gj[eq",
        ] {
            assert!(!is_protected(s), "{s}");
        }
    }

    #[test]
    fn commands() {
        assert!(is_command("git", None));
        assert!(is_command("find", Some("./src")));
        assert!(!is_command("find", Some("me")));
        assert!(!is_command("privet", None));
    }
}
