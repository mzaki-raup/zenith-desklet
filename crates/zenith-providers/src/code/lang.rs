//! The languages a Code Scroller colours (docs/specs/code-scroller.md §5):
//! which one a text is in, and what each part of a line is. It goes a line
//! at a time and is for the eye: it does not parse.

use zenith_core::loglevel::{self, Level};

/// What a part of a line is; `code` as the `spans` column writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Plain,
    Keyword,
    Type,
    Function,
    Text,
    Number,
    Comment,
    Level(Level),
}

impl Class {
    pub fn code(self) -> char {
        match self {
            Self::Plain => 'p',
            Self::Keyword => 'k',
            Self::Type => 't',
            Self::Function => 'f',
            Self::Text => 's',
            Self::Number => 'n',
            Self::Comment => 'c',
            Self::Level(Level::Trace | Level::Debug) => 'd',
            Self::Level(Level::Info) => 'i',
            Self::Level(Level::Warn) => 'w',
            Self::Level(Level::Error | Level::Fatal) => 'e',
        }
    }
}

/// What a line leaves open for the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Open {
    #[default]
    Nothing,
    Comment,
    /// The string that began with this one of its language's `quotes`.
    Quote(usize),
    /// Inside a tag's angle brackets, or a Markdown code block.
    Inside,
}

#[derive(Debug, PartialEq, Eq)]
struct Quote {
    open: &'static str,
    close: &'static str,
    /// It goes on over the end of a line.
    lines: bool,
    /// A backslash takes the next character with it.
    escape: bool,
}

const fn quote(open: &'static str, close: &'static str, lines: bool, escape: bool) -> Quote {
    Quote {
        open,
        close,
        lines,
        escape,
    }
}

const DOUBLE: Quote = quote("\"", "\"", false, true);
const SINGLE: Quote = quote("'", "'", false, true);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Words, strings, numbers and comments.
    Code,
    /// The same, and what stands before a `:` or `=` is a name.
    Keys,
    Markup,
    Markdown,
    Log,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Language {
    /// Its name in the settings.
    pub id: &'static str,
    /// The extensions and whole names of its files, in lower case.
    files: &'static [&'static str],
    how: How,
    /// Spaces between; for a language that ignores case, in lower case.
    keywords: &'static str,
    types: &'static str,
    any_case: bool,
    comment: &'static [&'static str],
    block: Option<(&'static str, &'static str)>,
    quotes: &'static [Quote],
    /// What its text is known by when its name says nothing.
    marks: &'static [&'static str],
}

const BASE: Language = Language {
    id: "",
    files: &[],
    how: How::Code,
    keywords: "",
    types: "",
    any_case: false,
    comment: &["//"],
    block: Some(("/*", "*/")),
    quotes: &[DOUBLE, SINGLE],
    marks: &[],
};

const LANGUAGES: &[Language] = &[
    Language {
        id: "rust",
        files: &["rs"],
        keywords: "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while",
        types: "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize",
        quotes: &[
            quote("r##\"", "\"##", true, false),
            quote("r#\"", "\"#", true, false),
            quote("\"", "\"", true, true),
            SINGLE,
        ],
        marks: &[
            "fn ",
            "let mut ",
            "impl ",
            "pub fn ",
            "use std::",
            "-> ",
            "::new(",
        ],
        ..BASE
    },
    Language {
        id: "c",
        files: &["c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx", "ino"],
        keywords: "alignas alignof auto break case catch class const constexpr continue default delete do else enum explicit extern false for friend goto if inline namespace new noexcept nullptr operator override private protected public register return sizeof static struct switch template this throw true try typedef typename union using virtual volatile while #define #elif #else #endif #if #ifdef #ifndef #include #pragma #undef",
        types: "bool char double float int int8_t int16_t int32_t int64_t long short signed size_t uint8_t uint16_t uint32_t uint64_t unsigned void wchar_t",
        marks: &[
            "#include <",
            "#include \"",
            "#define ",
            "std::",
            "int main(",
            "printf(",
        ],
        ..BASE
    },
    Language {
        id: "csharp",
        files: &["cs", "csx"],
        keywords: "abstract as async await base break case catch class const continue default delegate do else enum event explicit extern false finally fixed for foreach get goto if implicit in interface internal is lock namespace new null operator out override params private protected public readonly record ref return sealed set sizeof static struct switch this throw true try typeof using var virtual void volatile when where while yield",
        types: "bool byte char decimal double dynamic float int long object sbyte short string uint ulong ushort",
        quotes: &[quote("@\"", "\"", true, false), DOUBLE, SINGLE],
        marks: &[
            "using System",
            "namespace ",
            "Console.Write",
            "public class ",
            "{ get; set; }",
        ],
        ..BASE
    },
    Language {
        id: "java",
        files: &["java", "kt", "kts"],
        keywords: "abstract assert break case catch class const continue default do else enum extends false final finally for fun goto if implements import instanceof interface native new null override package private protected public return static super switch synchronized this throw throws transient true try val var void volatile when while",
        types: "boolean byte char double float int long short",
        quotes: &[quote("\"\"\"", "\"\"\"", true, true), DOUBLE, SINGLE],
        marks: &[
            "import java",
            "public static void main",
            "System.out.",
            "@Override",
            "package ",
        ],
        ..BASE
    },
    Language {
        id: "go",
        files: &["go"],
        keywords: "break case chan const continue default defer else fallthrough false for func go goto if import interface iota map nil package range return select struct switch true type var",
        types: "any bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr",
        quotes: &[quote("`", "`", true, false), DOUBLE, SINGLE],
        marks: &["package ", "func ", " := ", "import (", "fmt."],
        ..BASE
    },
    Language {
        id: "javascript",
        files: &["js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx"],
        keywords: "abstract as async await break case catch class const continue debugger declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface keyof let namespace new null of private protected public readonly return set static super switch this throw true try type typeof undefined var void while with yield",
        types: "any bigint boolean never number object string symbol unknown",
        quotes: &[quote("`", "`", true, true), DOUBLE, SINGLE],
        marks: &[
            "const ",
            "=> ",
            "function ",
            "console.log(",
            "require(",
            "export ",
            "document.",
        ],
        ..BASE
    },
    Language {
        id: "python",
        files: &["py", "pyw", "pyi"],
        keywords: "False None True and as assert async await break case class continue def del elif else except finally for from global if import in is lambda match nonlocal not or pass raise return self try while with yield",
        types: "bool bytes dict float frozenset int list object set str tuple",
        comment: &["#"],
        block: None,
        quotes: &[
            quote("\"\"\"", "\"\"\"", true, true),
            quote("'''", "'''", true, true),
            DOUBLE,
            SINGLE,
        ],
        marks: &["def ", "import ", "self.", "elif ", "__name__", "print("],
        ..BASE
    },
    Language {
        id: "powershell",
        files: &["ps1", "psm1", "psd1"],
        keywords: "begin break catch class continue data do dynamicparam else elseif end enum exit filter finally for foreach from function if in param process return switch throw trap try until using while -and -eq -ge -gt -is -le -like -lt -match -ne -not -or",
        any_case: true,
        comment: &["#"],
        block: Some(("<#", "#>")),
        quotes: &[
            quote("@\"", "\"@", true, false),
            quote("@'", "'@", true, false),
            quote("\"", "\"", true, false),
            quote("'", "'", true, false),
        ],
        marks: &[
            "Write-Host",
            "Get-",
            "Set-",
            "param(",
            "$_",
            "New-Object",
            "-Path ",
        ],
        ..BASE
    },
    Language {
        id: "shell",
        files: &[
            "sh",
            "bash",
            "zsh",
            "ksh",
            "bashrc",
            ".bashrc",
            ".profile",
            ".zshrc",
            "dockerfile",
        ],
        keywords: "case do done elif else esac exit export fi for function if in local readonly return select set shift source then trap unset until while",
        comment: &["#"],
        block: None,
        quotes: &[quote("\"", "\"", true, true), quote("'", "'", true, false)],
        marks: &["echo ", "fi\n", "then\n", "done\n", "$(", "export ", "\"$"],
        ..BASE
    },
    Language {
        id: "sql",
        files: &["sql"],
        keywords: "add all alter and as asc begin between by case check commit constraint create cross default delete desc distinct drop else end exists foreign from full group having if in index inner insert into is join key left like limit not null on or order outer primary references return returns right rollback select set table then top truncate union unique update values view when where with",
        types: "bigint bit blob boolean char date datetime decimal float int integer numeric real serial text time timestamp varchar",
        any_case: true,
        comment: &["--"],
        quotes: &[quote("'", "'", true, false), DOUBLE],
        marks: &[
            "SELECT ",
            "FROM ",
            "INSERT INTO",
            "CREATE TABLE",
            "WHERE ",
            "select ",
            "from ",
            "insert into",
            "create table",
        ],
        ..BASE
    },
    Language {
        id: "css",
        files: &["css", "scss", "less"],
        how: How::Keys,
        keywords: "@charset @font-face @import @keyframes @media @supports !important",
        comment: &[],
        marks: &["px;", "color:", "margin", "padding", "@media", "display:"],
        ..BASE
    },
    Language {
        id: "json",
        files: &["json", "jsonc", "json5", "webmanifest"],
        how: How::Keys,
        keywords: "false null true",
        ..BASE
    },
    Language {
        id: "toml",
        files: &["toml", "cargo.lock"],
        how: How::Keys,
        keywords: "false true",
        comment: &["#"],
        block: None,
        quotes: &[
            quote("\"\"\"", "\"\"\"", true, true),
            quote("'''", "'''", true, false),
            DOUBLE,
            quote("'", "'", false, false),
        ],
        ..BASE
    },
    Language {
        id: "yaml",
        files: &["yaml", "yml"],
        how: How::Keys,
        keywords: "false no null off on true yes",
        comment: &["#"],
        block: None,
        ..BASE
    },
    Language {
        id: "ini",
        files: &[
            "ini",
            "cfg",
            "conf",
            "inf",
            "properties",
            "env",
            ".env",
            ".editorconfig",
            ".gitconfig",
        ],
        how: How::Keys,
        keywords: "false no off on true yes",
        comment: &[";", "#"],
        block: None,
        quotes: &[DOUBLE],
        ..BASE
    },
    Language {
        id: "markup",
        files: &[
            "xml", "html", "htm", "xhtml", "svg", "xaml", "csproj", "vcxproj", "props", "targets",
            "config", "vue",
        ],
        how: How::Markup,
        comment: &[],
        block: Some(("<!--", "-->")),
        ..BASE
    },
    Language {
        id: "markdown",
        files: &["md", "markdown", "mdx"],
        how: How::Markdown,
        comment: &[],
        block: Some(("<!--", "-->")),
        quotes: &[],
        ..BASE
    },
    Language {
        id: "log",
        files: &["log"],
        how: How::Log,
        comment: &[],
        block: None,
        quotes: &[],
        ..BASE
    },
];

/// The first line of a script names what runs it.
const RUNNERS: &[(&str, &str)] = &[
    ("python", "python"),
    ("node", "javascript"),
    ("deno", "javascript"),
    ("bun", "javascript"),
    ("pwsh", "powershell"),
    ("bash", "shell"),
    ("zsh", "shell"),
    ("sh", "shell"),
];

impl Language {
    /// The language the settings call `id`; `None` for plain text.
    pub fn by_id(id: &str) -> Option<&'static Self> {
        LANGUAGES.iter().find(|language| language.id == id)
    }

    /// The language a file of this name is in.
    pub fn of_file(name: &str) -> Option<&'static Self> {
        let name = name.to_ascii_lowercase();
        let extension = name.rsplit_once('.').map(|(_, e)| e);
        LANGUAGES.iter().find(|language| {
            let mut files = language.files.iter();
            files.any(|file| *file == name || Some(*file) == extension)
        })
    }

    /// The language a text that starts with `head` is in, if one is clear.
    pub fn of_text(head: &str) -> Option<&'static Self> {
        let start = head.trim_start_matches('\u{feff}').trim_start();
        if let Some(first) = start.strip_prefix("#!").and_then(|s| s.lines().next()) {
            let words = first.split(['/', ' ']);
            return words.rev().find_map(|word| {
                let runner = RUNNERS.iter().find(|(name, _)| word.starts_with(name));
                runner.and_then(|(_, id)| Self::by_id(id))
            });
        }
        let lower = start.get(..15).unwrap_or(start).to_ascii_lowercase();
        if ["<?xml", "<!doctype", "<html", "<svg"]
            .iter()
            .any(|tag| lower.starts_with(tag))
        {
            return Self::by_id("markup");
        }
        if start.starts_with(['{', '[']) && (start.contains("\":") || start.contains("\" :")) {
            return Self::by_id("json");
        }
        let lines = || head.lines().filter(|l| !l.trim().is_empty());
        let count = lines().count();
        let mostly = |is: &dyn Fn(&str) -> bool| {
            count >= 2 && lines().filter(|l| is(l)).count() * 3 >= count * 2
        };
        // A log: a time first and a level's word.
        if mostly(&|line| {
            line.trim_start_matches('[')
                .starts_with(|c: char| c.is_ascii_digit())
                && loglevel::find(line, None).is_some()
        }) {
            return Self::by_id("log");
        }
        let mut best = (0, None);
        let mut second = 0;
        for language in LANGUAGES {
            let found = |mark: &&&str| head.contains(**mark);
            let score = language.marks.iter().filter(found).count();
            if score > best.0 {
                second = best.0;
                best = (score, Some(language));
            } else {
                second = second.max(score);
            }
        }
        if best.0 >= 2 && best.0 > second {
            return best.1;
        }
        if mostly(&|l| l.starts_with(['[', '#', ';']) || l.contains(" = "))
            && lines().any(|l| l.starts_with('['))
        {
            return Self::by_id("toml");
        }
        let headed = |l: &str| l.starts_with("# ") || l.starts_with("## ");
        if lines().any(headed) && lines().any(|l| l.starts_with("```") || l.starts_with("- ")) {
            return Self::by_id("markdown");
        }
        None
    }

    fn holds(&self, list: &str, word: &str) -> bool {
        list.split(' ').any(|known| {
            known == word || (self.any_case && !word.is_empty() && known.eq_ignore_ascii_case(word))
        })
    }

    /// What each part of `line` is, by its length in bytes; `open` is what
    /// the line before left open.
    pub fn read(&self, line: &str, open: &mut Open) -> Vec<(usize, Class)> {
        match self.how {
            How::Log => log(line),
            How::Markdown => markdown(line, open),
            _ => self.code(line, open),
        }
    }

    fn code(&self, line: &str, open: &mut Open) -> Vec<(usize, Class)> {
        let mut out = Parts::default();
        let mut at = 0;
        // Whether only spaces, or a key's own characters, came before.
        let mut leading = true;
        while at < line.len() {
            let rest = &line[at..];
            match *open {
                Open::Comment => {
                    let end = self
                        .block
                        .and_then(|(_, close)| rest.find(close).map(|i| i + close.len()));
                    if end.is_some() {
                        *open = Open::Nothing;
                    }
                    at += out.push(end.unwrap_or(rest.len()), Class::Comment);
                    continue;
                }
                Open::Quote(n) => {
                    let end = self.quotes.get(n).and_then(|q| closing(rest, q));
                    if end.is_some() {
                        *open = Open::Nothing;
                    }
                    at += out.push(end.unwrap_or(rest.len()), Class::Text);
                    continue;
                }
                Open::Nothing | Open::Inside => {}
            }
            if let Some((start, _)) = self.block
                && rest.starts_with(start)
            {
                *open = Open::Comment;
                at += out.push(start.len(), Class::Comment);
                continue;
            }
            // `#` starts a comment only at a word's start (`$#`, `a#b`).
            let apart = line[..at]
                .chars()
                .next_back()
                .is_none_or(char::is_whitespace);
            if self
                .comment
                .iter()
                .any(|c| rest.starts_with(c) && (apart || c.len() > 1))
            {
                out.push(rest.len(), Class::Comment);
                break;
            }
            if self.how == How::Markup {
                at += markup(rest, open, &mut out);
                continue;
            }
            if let Some(n) = self.quotes.iter().position(|q| rest.starts_with(q.open)) {
                let q = &self.quotes[n];
                let inside = &rest[q.open.len()..];
                let end = closing(inside, q).map(|i| q.open.len() + i);
                // A Rust lifetime, or an apostrophe, is no string.
                if q.open == "'"
                    && self.id == "rust"
                    && !end
                        .is_some_and(|e| rest[..e].chars().count() <= 4 || inside.starts_with('\\'))
                {
                    at += out.push(1, Class::Plain);
                    continue;
                }
                let len = end.unwrap_or(rest.len());
                if end.is_none() && q.lines {
                    *open = Open::Quote(n);
                }
                let class = if self.how == How::Keys && is_key(&rest[len..], self.id) {
                    Class::Function
                } else {
                    Class::Text
                };
                at += out.push(len, class);
                leading = false;
                continue;
            }
            let Some(c) = rest.chars().next() else {
                break;
            };
            if self.how == How::Keys && leading && c == '[' && matches!(self.id, "toml" | "ini") {
                let len = rest.rfind(']').map_or(rest.len(), |i| i + 1);
                at += out.push(len, Class::Type);
                leading = false;
                continue;
            }
            if c.is_ascii_digit() {
                let len = run(rest, |c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
                // `0..5` is two numbers.
                let len = rest[..len].find("..").unwrap_or(len);
                at += out.push(len, Class::Number);
                leading = false;
                continue;
            }
            let starts_word = |c: char| c.is_alphabetic() || c == '_';
            let marked = matches!(c, '#' | '@' | '-' | '!')
                && rest[1..].starts_with(starts_word)
                && self.holds(self.keywords, &rest[..1 + run(&rest[1..], in_word)]);
            if starts_word(c) || marked {
                let extra = usize::from(marked);
                let dashes = matches!(self.how, How::Keys) || self.id == "powershell";
                let len = extra
                    + run(&rest[extra..], |c| {
                        in_word(c) || (dashes && matches!(c, '-'))
                    });
                let word = &rest[..len];
                let after = &rest[len..];
                let class = if self.how == How::Keys && is_key(after, self.id) {
                    Class::Function
                } else if self.holds(self.keywords, word) {
                    Class::Keyword
                } else if self.holds(self.types, word) {
                    Class::Type
                } else if after.starts_with('(')
                    || (self.id == "rust" && after.starts_with("!("))
                    || (self.id == "powershell" && word.contains('-'))
                {
                    Class::Function
                } else if self.how == How::Code
                    && !self.any_case
                    && word.starts_with(char::is_uppercase)
                    && word.contains(char::is_lowercase)
                {
                    Class::Type
                } else {
                    Class::Plain
                };
                at += out.push(len, class);
                leading = false;
                continue;
            }
            leading &= c.is_whitespace();
            at += out.push(c.len_utf8(), Class::Plain);
        }
        // A string or comment that ends with its line.
        if let Open::Quote(n) = *open
            && !self.quotes.get(n).is_some_and(|q| q.lines)
        {
            *open = Open::Nothing;
        }
        out.0
    }
}

/// Whether what follows a word says it is a key.
fn is_key(after: &str, id: &str) -> bool {
    let after = after.trim_start();
    match id {
        "toml" => after.starts_with('=') || after.starts_with('.'),
        "ini" => after.starts_with('=') || after.starts_with(':'),
        "css" => after.starts_with(':') && !after.starts_with("::") && after.contains(';'),
        "yaml" => after == ":" || after.starts_with(": "),
        _ => after.starts_with(':'),
    }
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How many bytes of `text` from its start are such characters.
fn run(text: &str, is: impl Fn(char) -> bool) -> usize {
    text.find(|c| !is(c)).unwrap_or(text.len())
}

/// Where the string whose inside is `text` ends, its closing quote too.
fn closing(text: &str, quote: &Quote) -> Option<usize> {
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if rest.starts_with(quote.close) {
            return Some(at + quote.close.len());
        }
        let mut chars = rest.chars();
        let c = chars.next()?;
        at += c.len_utf8();
        if quote.escape && c == '\\' {
            at += chars.next().map_or(0, char::len_utf8);
        }
    }
    None
}

/// Parts one after another, the same ones joined.
#[derive(Default)]
struct Parts(Vec<(usize, Class)>);

impl Parts {
    fn push(&mut self, len: usize, class: Class) -> usize {
        match self.0.last_mut() {
            Some((last, was)) if *was == class => *last += len,
            _ if len > 0 => self.0.push((len, class)),
            _ => {}
        }
        len
    }
}

/// One part of a tag or of the text between tags; how long it is.
fn markup(rest: &str, open: &mut Open, out: &mut Parts) -> usize {
    if *open != Open::Inside {
        if !rest.starts_with('<') {
            return out.push(rest.find('<').unwrap_or(rest.len()), Class::Plain);
        }
        *open = Open::Inside;
        let mark = run(rest, |c| matches!(c, '<' | '/' | '?' | '!'));
        let name = run(&rest[mark..], |c| {
            in_word(c) || matches!(c, '-' | ':' | '.')
        });
        return out.push(mark, Class::Plain) + out.push(name, Class::Keyword);
    }
    match rest.chars().next() {
        Some('>') => {
            *open = Open::Nothing;
            out.push(1, Class::Plain)
        }
        Some(c @ ('"' | '\'')) => {
            let len = rest[1..].find(c).map_or(rest.len(), |i| i + 2);
            out.push(len, Class::Text)
        }
        Some(c) if in_word(c) => {
            let len = run(rest, |c| in_word(c) || matches!(c, '-' | ':' | '.'));
            out.push(len, Class::Function)
        }
        Some(c) => out.push(c.len_utf8(), Class::Plain),
        None => 0,
    }
}

fn markdown(line: &str, open: &mut Open) -> Vec<(usize, Class)> {
    let mut out = Parts::default();
    let text = line.trim_start();
    if text.starts_with("```") || text.starts_with("~~~") {
        *open = match *open {
            Open::Inside => Open::Nothing,
            _ => Open::Inside,
        };
        out.push(line.len(), Class::Comment);
    } else if *open == Open::Inside {
        out.push(line.len(), Class::Text);
    } else if text.starts_with('#') {
        out.push(line.len(), Class::Keyword);
    } else if text.starts_with('>') {
        out.push(line.len(), Class::Comment);
    } else {
        let digits = run(text, |c| c.is_ascii_digit());
        let mark = if text.starts_with("- ") || text.starts_with("* ") || text.starts_with("+ ") {
            1
        } else if digits > 0 && text[digits..].starts_with(". ") {
            digits + 1
        } else {
            0
        };
        out.push(line.len() - text.len(), Class::Plain);
        out.push(mark, Class::Number);
        // Every second piece between backticks is code.
        let mut rest = &text[mark..];
        while let Some(start) = rest.find('`') {
            let Some(len) = rest[start + 1..].find('`') else {
                break;
            };
            out.push(start, Class::Plain);
            out.push(len + 2, Class::Text);
            rest = &rest[start + len + 2..];
        }
        out.push(rest.len(), Class::Plain);
    }
    out.0
}

/// The time a log's line starts with, and the word of its level.
fn log(line: &str) -> Vec<(usize, Class)> {
    let mut out = Parts::default();
    let time = run(line, |c| c.is_ascii_digit() || " -:.,/TZ+[]".contains(c));
    let time = line[..time].trim_end_matches([' ', '[']).len();
    let time = if line[..time].contains(':') { time } else { 0 };
    match loglevel::find(&line[time..], None) {
        Some((word, level)) => {
            out.push(time, Class::Comment);
            out.push(word.start, Class::Plain);
            out.push(word.len(), Class::Level(level));
            out.push(line.len() - time - word.end, Class::Plain);
        }
        None => {
            out.push(time, Class::Comment);
            out.push(line.len() - time, Class::Plain);
        }
    }
    out.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `line`'s parts as `text/letter`, plain ones left out.
    fn parts(id: &str, line: &str, open: &mut Open) -> String {
        let spans = Language::by_id(id).unwrap().read(line, open);
        assert_eq!(
            spans.iter().map(|(len, _)| len).sum::<usize>(),
            line.len(),
            "{line}"
        );
        let mut at = 0;
        let mut out = Vec::new();
        for (len, class) in spans {
            let text = &line[at..at + len];
            at += len;
            if class != Class::Plain {
                out.push(format!("{text}/{}", class.code()));
            }
        }
        out.join(" ")
    }

    #[test]
    fn a_line_of_each_language_has_its_parts() {
        for (id, line, want) in [
            (
                "rust",
                "let n: u32 = max(0x1F, 'a'); // \"x\"",
                "let/k u32/t max/f 0x1F/n 'a'/s // \"x\"/c",
            ),
            ("rust", "fn f<'a>(v: &'a Vec) {}", "fn/k Vec/t"),
            (
                "rust",
                "for i in 0..5 { println!(\"é\\\"\") }",
                "for/k in/k 0/n 5/n println/f \"é\\\"\"/s",
            ),
            ("c", "#include <a.h> int x;", "#include/k int/t"),
            ("python", "def go(a): # b", "def/k go/f # b/c"),
            ("sql", "SELECT a FROM t -- x", "SELECT/k FROM/k -- x/c"),
            ("shell", "echo \"$#\" # n", "\"$#\"/s # n/c"),
            ("powershell", "Get-Item $a -eq 1", "Get-Item/f -eq/k 1/n"),
            (
                "json",
                "{\"a\": \"b\", \"c\": true}",
                "\"a\"/f \"b\"/s \"c\"/f true/k",
            ),
            ("toml", "[a.b]", "[a.b]/t"),
            ("toml", "key-1 = 'x' # y", "key-1/f 'x'/s # y/c"),
            ("yaml", "  name: http://x", "name/f"),
            ("css", "  color: 1px;", "color/f 1px/n"),
            ("markup", "<a href=\"x\">t</a>", "a/k href/f \"x\"/s a/k"),
            ("markdown", "- run `it` now", "-/n `it`/s"),
            (
                "log",
                "2026-12-27 10:00:00 [WARN] slow",
                "2026-12-27 10:00:00/c WARN/w",
            ),
        ] {
            assert_eq!(parts(id, line, &mut Open::Nothing), want, "{id}: {line}");
        }
    }

    #[test]
    fn a_comment_and_a_string_go_on_over_lines() {
        let mut open = Open::Nothing;
        assert_eq!(parts("rust", "a /* b", &mut open), "/* b/c");
        assert_eq!(parts("rust", "c */ let", &mut open), "c *//c let/k");
        assert_eq!(parts("python", "x = '''a", &mut open), "'''a/s");
        assert_eq!(parts("python", "", &mut open), "");
        assert_eq!(parts("python", "b''' + 1", &mut open), "b'''/s 1/n");
        // One that can't, does not.
        assert_eq!(parts("python", "x = 'a", &mut open), "'a/s");
        assert_eq!(open, Open::Nothing);
        parts("markdown", "```rust", &mut open);
        assert_eq!(
            parts("markdown", "# not a title", &mut open),
            "# not a title/s"
        );
    }

    #[test]
    fn a_language_is_known_by_its_file_or_by_its_text() {
        let file = |name| Language::of_file(name).map(|l| l.id);
        assert_eq!(file("Main.RS"), Some("rust"));
        assert_eq!(file("Dockerfile"), Some("shell"));
        assert_eq!(file(".env"), Some("ini"));
        assert_eq!((file("notes.txt"), file("README")), (None, None));
        for (text, want) in [
            ("#!/usr/bin/env python3\nx", Some("python")),
            ("#!/bin/bash -e\nx", Some("shell")),
            ("<?xml version=\"1.0\"?>", Some("markup")),
            ("{\n  \"a\": 1\n}", Some("json")),
            ("use std::fs;\nfn main() {\n let mut a = 1;", Some("rust")),
            ("import os\ndef a(self):\n  self.x = 1", Some("python")),
            (
                "package main\nimport (\nfunc main() { a := 1; fmt.Print() }",
                Some("go"),
            ),
            ("#include <a.h>\nint main() { printf(\"\"); }", Some("c")),
            (
                "using System;\nnamespace A { public class B {} }",
                Some("csharp"),
            ),
            ("SELECT a\nFROM b\nWHERE c", Some("sql")),
            ("const a = () => 1;\nconsole.log(a)", Some("javascript")),
            ("10:00 INFO a\n10:01 WARN b", Some("log")),
            ("[a]\nb = 1\nc = 2", Some("toml")),
            ("# Title\n\n- one", Some("markdown")),
            ("Dear all,\n\nThe meeting is at ten, from my room.", None),
            ("", None),
        ] {
            assert_eq!(Language::of_text(text).map(|l| l.id), want, "{text}");
        }
    }

    #[test]
    fn any_text_is_read_without_losing_a_byte() {
        // Every language over the same awkward lines, whatever is open.
        let lines = [
            "é'\"`\"\"\"'''\\",
            "\\",
            "<",
            "<a",
            "/*",
            "'\\",
            "\"\\",
            "#",
            "@",
            "-é",
            "[",
            "`a",
            "0..",
            "r#\"",
            "日本 // 語",
            "<!--",
            "\t x\u{301} = ",
            "```",
        ];
        for language in LANGUAGES {
            let mut open = Open::Nothing;
            for line in lines.iter().chain(&lines) {
                let spans = language.read(line, &mut open);
                let mut at = 0;
                for (len, _) in spans {
                    at += len;
                    assert!(line.is_char_boundary(at), "{} {line}", language.id);
                }
                assert_eq!(at, line.len(), "{} {line}", language.id);
            }
        }
    }
}
