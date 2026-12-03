use std::sync::LazyLock;

use regex::Regex;

use crate::questions::contribution_latex::allowed_command;

static ENVIRONMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*\{([a-zA-Z*]+)\}").unwrap());
static GRAPHIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\[\s*width\s*=\s*((?:[0-9]{1,2}(?:\.[0-9]{1,3})?|\.[0-9]{1,3})(?:\\(?:line|text)width|cm|mm|pt)|\\(?:line|text)width)\s*\]\s*)?\{images/([A-Za-z0-9][A-Za-z0-9._-]{0,99}\.(?:png|jpeg|jpg))\}").unwrap()
});

pub(super) fn rewrite(
    source: &str,
    mut image: impl FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    let mut rest = source;
    let mut out = String::new();
    let mut environment = Vec::new();
    let mut depth = 0usize;
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        match ch {
            '%' => rest = &rest[rest.find('\n').unwrap_or(rest.len())..],
            '\\' => {
                let end = rest
                    .find(|ch: char| !ch.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                let (command, next) = rest.split_at(end);
                rest = next;
                match command {
                    "begin" | "end" => {
                        let groups = ENVIRONMENT
                            .captures(rest)
                            .ok_or("invalid_tex_environment")?;
                        let name = groups.get(1).unwrap().as_str();
                        if !matches!(
                            name,
                            "center"
                                | "quote"
                                | "itemize"
                                | "enumerate"
                                | "tabular"
                                | "array"
                                | "equation"
                                | "equation*"
                                | "align"
                                | "align*"
                                | "gather"
                                | "gather*"
                                | "aligned"
                                | "gathered"
                                | "cases"
                                | "matrix"
                                | "pmatrix"
                                | "bmatrix"
                                | "Bmatrix"
                                | "vmatrix"
                                | "Vmatrix"
                                | "smallmatrix"
                        ) {
                            return Err(format!("unsupported_tex_environment {name}"));
                        }
                        if command == "begin" {
                            if environment.len() >= 12 {
                                return Err("invalid_tex_environment".into());
                            }
                            environment.push((name, depth));
                        } else if environment.pop() != Some((name, depth)) {
                            return Err("invalid_tex_environment".into());
                        }
                        out.push_str(&format!("\\{command}{{{name}}}"));
                        rest = &rest[groups.get(0).unwrap().end()..];
                    }
                    "includegraphics" => {
                        let groups = GRAPHIC.captures(rest).ok_or("invalid_image_reference")?;
                        let name = image(groups.get(2).unwrap().as_str())?;
                        out.push_str(r"\includegraphics");
                        if let Some(width) = groups.get(1) {
                            out.push_str(&format!("[width={}]", width.as_str()));
                        }
                        out.push_str(&format!("{{images/{name}}}"));
                        rest = &rest[groups.get(0).unwrap().end()..];
                    }
                    "" => {
                        let next = rest.chars().next().ok_or("invalid_tex")?;
                        if !matches!(
                            next,
                            '(' | ')'
                                | '['
                                | ']'
                                | '\\'
                                | '%'
                                | '$'
                                | '#'
                                | '{'
                                | '}'
                                | '&'
                                | '_'
                                | ','
                                | ';'
                                | ':'
                                | '!'
                                | ' '
                                | '|'
                                | '/'
                        ) {
                            return Err("unsupported_tex_command".into());
                        }
                        out.push('\\');
                        out.push(next);
                        rest = &rest[next.len_utf8()..];
                    }
                    name if allowed_command(name)
                        || matches!(
                            name,
                            "par"
                                | "noindent"
                                | "medskip"
                                | "smallskip"
                                | "bigskip"
                                | "newline"
                                | "linebreak"
                                | "item"
                                | "centering"
                                | "emph"
                                | "texttt"
                                | "textbackslash"
                                | "textasciitilde"
                                | "textasciicircum"
                                | "hline"
                        ) =>
                    {
                        out.push('\\');
                        out.push_str(name);
                    }
                    name => return Err(format!("unsupported_tex_command \\{name}")),
                }
            }
            '{' => {
                depth += 1;
                if depth > 32 {
                    return Err("invalid_tex".into());
                }
                out.push(ch);
            }
            '}' => {
                depth = depth.checked_sub(1).ok_or("invalid_tex")?;
                out.push(ch);
            }
            '#' => return Err("invalid_tex".into()),
            c if c.is_control() && !matches!(c, '\r' | '\n' | '\t') => {
                return Err("invalid_tex".into());
            }
            c => out.push(c),
        }
    }
    if depth != 0 || !environment.is_empty() || out.contains("^^") {
        return Err("invalid_tex".into());
    }
    Ok(out.trim().to_owned())
}
