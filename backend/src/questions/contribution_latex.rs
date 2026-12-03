use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
};

use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};

use crate::tex;

pub(crate) const MAX_MARKDOWN_BYTES: usize = 32 * 1024;
pub(crate) const IMAGE_PREFIX: &str = "contribution-image:";

pub(crate) fn convert(
    source: &str,
    images: &HashMap<String, String>,
) -> Result<String, &'static str> {
    if source.len() > MAX_MARKDOWN_BYTES
        || source
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("invalid_solution_body");
    }
    let parser = Parser::new_ext(
        source,
        Options::ENABLE_MATH
            | Options::ENABLE_TABLES
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_STRIKETHROUGH,
    );
    let mut out = String::new();
    let mut selected = HashSet::new();
    let mut image_depth = 0;
    let mut code_block = false;
    let mut in_table = false;
    let mut cell = 0;
    let mut link = None;
    let mut list_depth = 0;
    let mut ordered_depth = 0;
    for event in parser {
        if image_depth != 0 {
            match event {
                Event::Start(Tag::Image { .. }) => image_depth += 1,
                Event::End(TagEnd::Image) => image_depth -= 1,
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Image { dest_url, .. }) => {
                let key = dest_url
                    .strip_prefix(IMAGE_PREFIX)
                    .ok_or("invalid_contribution_image")?;
                let name = images.get(key).ok_or("invalid_contribution_image")?;
                selected.insert(key.to_owned());
                if in_table {
                    write!(
                        out,
                        r"\includegraphics[width=.3\linewidth]{{images/{name}}}"
                    )
                    .unwrap();
                } else {
                    writeln!(out, "\n\\begin{{center}}\\includegraphics[width=.8\\linewidth]{{images/{name}}}\\end{{center}}").unwrap();
                }
                image_depth = 1;
            }
            Event::Start(Tag::Strong) => out.push_str(r"\textbf{"),
            Event::Start(Tag::Emphasis | Tag::Strikethrough) => out.push_str(r"\emph{"),
            Event::End(TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough) => out.push('}'),
            Event::Start(Tag::Heading { .. }) => out.push_str("\n\\noindent\\textbf{"),
            Event::End(TagEnd::Heading(_)) => out.push_str("}\n\n"),
            Event::End(TagEnd::Paragraph) => out.push_str("\n\n"),
            Event::Start(Tag::List(start)) => {
                list_depth += 1;
                if list_depth > 4 {
                    return Err("invalid_solution_body");
                }
                if let Some(start) = start {
                    out.push_str("\n\\begin{enumerate}\n");
                    let counter = ["enumi", "enumii", "enumiii", "enumiv"][ordered_depth];
                    ordered_depth += 1;
                    if (2..=9999).contains(&start) {
                        writeln!(out, "\\setcounter{{{counter}}}{{{}}}", start - 1).unwrap();
                    }
                } else {
                    out.push_str("\n\\begin{itemize}\n");
                }
            }
            Event::End(TagEnd::List(ordered)) => {
                list_depth -= 1;
                ordered_depth -= usize::from(ordered);
                out.push_str(if ordered {
                    "\n\\end{enumerate}\n"
                } else {
                    "\n\\end{itemize}\n"
                });
            }
            Event::Start(Tag::Item) => out.push_str("\\item "),
            Event::End(TagEnd::Item) => out.push('\n'),
            Event::Start(Tag::BlockQuote(_)) => out.push_str("\n\\begin{quote}\n"),
            Event::End(TagEnd::BlockQuote(_)) => out.push_str("\n\\end{quote}\n"),
            Event::Start(Tag::Table(columns)) => {
                let columns: String = columns
                    .iter()
                    .map(|align| match align {
                        Alignment::Center => 'c',
                        Alignment::Right => 'r',
                        _ => 'l',
                    })
                    .collect();
                writeln!(out, "\n\\begin{{tabular}}{{{columns}}}").unwrap();
                in_table = true;
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => cell = 0,
            Event::Start(Tag::TableCell) => {
                if cell > 0 {
                    out.push_str(" & ");
                }
                cell += 1;
            }
            Event::End(TagEnd::TableHead) => out.push_str(" \\\\\n\\hline\n"),
            Event::End(TagEnd::TableRow) => out.push_str(" \\\\\n"),
            Event::End(TagEnd::Table) => {
                out.push_str("\\end{tabular}\n\n");
                in_table = false;
            }
            Event::Start(Tag::Link { dest_url, .. }) => link = Some(dest_url),
            Event::End(TagEnd::Link) => {
                if let Some(url) = link
                    .take()
                    .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
                {
                    write!(out, r" (\texttt{{{}}})", tex::escape_title(&url)).unwrap();
                }
            }
            Event::Start(Tag::CodeBlock(_)) => code_block = true,
            Event::End(TagEnd::CodeBlock) => {
                code_block = false;
                out.push('\n');
            }
            Event::Text(text) if code_block => {
                for line in text.lines() {
                    writeln!(
                        out,
                        "\\noindent\\texttt{{{}}}\\par",
                        tex::escape_title(line)
                    )
                    .unwrap();
                }
            }
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                out.push_str(&tex::escape_title(&text));
            }
            Event::Code(text) => write!(out, r"\texttt{{{}}}", tex::escape_title(&text)).unwrap(),
            Event::InlineMath(math) => append_formula(&mut out, &math, false)?,
            Event::DisplayMath(math) => append_formula(&mut out, &math, !in_table)?,
            Event::HardBreak => out.push_str(if in_table { " " } else { "\\newline\n" }),
            Event::SoftBreak => out.push(' '),
            Event::Rule => out.push_str("\n\\noindent\\rule{\\linewidth}{.4pt}\\par\n"),
            Event::TaskListMarker(done) => out.push_str(if done {
                r"\(\checkmark\) "
            } else {
                r"\(\square\) "
            }),
            _ => {}
        }
    }
    if selected.len() != images.len() {
        return Err("invalid_contribution_image");
    }
    super::latex_source(out.trim().to_owned(), 8000).ok_or("invalid_solution_body")
}

fn append_formula(out: &mut String, math: &str, display: bool) -> Result<(), &'static str> {
    validate_formula(math)?;
    let math = math.split_whitespace().collect::<Vec<_>>().join(" ");
    if display {
        write!(out, "\n\\[\n{}\n\\]\n", math.trim()).unwrap();
    } else {
        write!(out, r"\({}\)", math.trim()).unwrap();
    }
    Ok(())
}

fn validate_formula(math: &str) -> Result<(), &'static str> {
    let invalid = "invalid_solution_formula";
    if math.trim().is_empty() || math.chars().count() > 1200 || math.contains("^^") {
        return Err(invalid);
    }
    let mut depth = 0usize;
    let mut environments = Vec::new();
    let mut rest = math;
    while let Some(ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        match ch {
            '\\' => {
                let end = rest
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(rest.len());
                let command = &rest[..end];
                rest = &rest[end..];
                if command == "begin" || command == "end" {
                    let (name, next) = rest
                        .trim_start()
                        .strip_prefix('{')
                        .and_then(|group| group.split_once('}'))
                        .ok_or(invalid)?;
                    if !matches!(
                        name,
                        "matrix"
                            | "pmatrix"
                            | "bmatrix"
                            | "Bmatrix"
                            | "vmatrix"
                            | "Vmatrix"
                            | "smallmatrix"
                            | "aligned"
                            | "gathered"
                            | "cases"
                    ) {
                        return Err(invalid);
                    }
                    if command == "begin" {
                        if environments.len() == 8 {
                            return Err(invalid);
                        }
                        environments.push((name, depth));
                    } else if environments.pop() != Some((name, depth)) {
                        return Err(invalid);
                    }
                    rest = next;
                } else if command.is_empty() {
                    let symbol = rest.chars().next().ok_or(invalid)?;
                    if !matches!(
                        symbol,
                        '{' | '}' | '|' | ',' | ';' | ':' | '!' | ' ' | '%' | '_' | '#' | '$' | '&'
                    ) && !(symbol == '\\' && !environments.is_empty())
                    {
                        return Err(invalid);
                    }
                    rest = &rest[symbol.len_utf8()..];
                } else if !allowed_command(command) {
                    return Err(invalid);
                }
            }
            '{' => {
                depth += 1;
                if depth > 32 {
                    return Err(invalid);
                }
            }
            '}' => depth = depth.checked_sub(1).ok_or(invalid)?,
            '#' | '%' | '$' => return Err(invalid),
            '&' if environments.is_empty() => return Err(invalid),
            c if c.is_control() && !matches!(c, '\r' | '\n' | '\t') => return Err(invalid),
            _ => {}
        }
    }
    if depth == 0 && environments.is_empty() {
        Ok(())
    } else {
        Err(invalid)
    }
}

pub(crate) fn allowed_command(name: &str) -> bool {
    matches!(
        name,
        "frac"
            | "dfrac"
            | "tfrac"
            | "binom"
            | "dbinom"
            | "tbinom"
            | "sqrt"
            | "sum"
            | "prod"
            | "coprod"
            | "int"
            | "iint"
            | "iiint"
            | "oint"
            | "lim"
            | "limsup"
            | "liminf"
            | "log"
            | "ln"
            | "exp"
            | "sin"
            | "cos"
            | "tan"
            | "cot"
            | "sec"
            | "csc"
            | "arcsin"
            | "arccos"
            | "arctan"
            | "sinh"
            | "cosh"
            | "tanh"
            | "max"
            | "min"
            | "sup"
            | "inf"
            | "det"
            | "dim"
            | "gcd"
            | "ker"
            | "arg"
            | "cdot"
            | "times"
            | "div"
            | "pm"
            | "mp"
            | "ast"
            | "star"
            | "circ"
            | "bullet"
            | "le"
            | "leq"
            | "leqslant"
            | "ge"
            | "geq"
            | "geqslant"
            | "ne"
            | "neq"
            | "approx"
            | "equiv"
            | "sim"
            | "simeq"
            | "cong"
            | "propto"
            | "ll"
            | "gg"
            | "in"
            | "notin"
            | "ni"
            | "subset"
            | "subseteq"
            | "supset"
            | "supseteq"
            | "cup"
            | "cap"
            | "bigcup"
            | "bigcap"
            | "setminus"
            | "emptyset"
            | "varnothing"
            | "forall"
            | "exists"
            | "nexists"
            | "neg"
            | "land"
            | "lor"
            | "wedge"
            | "vee"
            | "implies"
            | "iff"
            | "therefore"
            | "because"
            | "to"
            | "gets"
            | "mapsto"
            | "leftarrow"
            | "rightarrow"
            | "leftrightarrow"
            | "Leftarrow"
            | "Rightarrow"
            | "Leftrightarrow"
            | "longrightarrow"
            | "longleftrightarrow"
            | "uparrow"
            | "downarrow"
            | "longmapsto"
            | "hookrightarrow"
            | "alpha"
            | "beta"
            | "gamma"
            | "delta"
            | "epsilon"
            | "varepsilon"
            | "zeta"
            | "eta"
            | "theta"
            | "vartheta"
            | "iota"
            | "kappa"
            | "lambda"
            | "mu"
            | "nu"
            | "xi"
            | "pi"
            | "varpi"
            | "rho"
            | "varrho"
            | "sigma"
            | "varsigma"
            | "tau"
            | "upsilon"
            | "phi"
            | "varphi"
            | "chi"
            | "psi"
            | "omega"
            | "Gamma"
            | "Delta"
            | "Theta"
            | "Lambda"
            | "Xi"
            | "Pi"
            | "Sigma"
            | "Upsilon"
            | "Phi"
            | "Psi"
            | "Omega"
            | "infty"
            | "partial"
            | "nabla"
            | "ell"
            | "hbar"
            | "Re"
            | "Im"
            | "aleph"
            | "prime"
            | "ldots"
            | "cdots"
            | "vdots"
            | "ddots"
            | "dots"
            | "left"
            | "right"
            | "middle"
            | "big"
            | "Big"
            | "bigl"
            | "bigr"
            | "Bigl"
            | "Bigr"
            | "lvert"
            | "rvert"
            | "lVert"
            | "rVert"
            | "vert"
            | "Vert"
            | "langle"
            | "rangle"
            | "lfloor"
            | "rfloor"
            | "lceil"
            | "rceil"
            | "quad"
            | "qquad"
            | "enspace"
            | "overline"
            | "underline"
            | "overbrace"
            | "underbrace"
            | "overrightarrow"
            | "hat"
            | "widehat"
            | "tilde"
            | "widetilde"
            | "bar"
            | "vec"
            | "dot"
            | "ddot"
            | "overset"
            | "underset"
            | "substack"
            | "boxed"
            | "limits"
            | "nolimits"
            | "displaystyle"
            | "textstyle"
            | "scriptstyle"
            | "text"
            | "mathrm"
            | "mathit"
            | "mathbf"
            | "mathsf"
            | "mathtt"
            | "mathbb"
            | "mathcal"
            | "mathfrak"
            | "mathnormal"
            | "boldsymbol"
            | "operatorname"
            | "textbf"
            | "textit"
            | "perp"
            | "parallel"
            | "mid"
            | "nmid"
            | "angle"
            | "triangle"
            | "square"
            | "checkmark"
            | "mod"
            | "bmod"
            | "pmod"
            | "ce"
            | "pu"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_formatted_text_math_and_managed_images() {
        let images = HashMap::from([("one".to_string(), "test.png".to_string())]);
        let source = r"**因为** $A=\frac{1}{2}$，含有 2%。

$$
\begin{pmatrix}1 & 2 \\ 3 & 4\end{pmatrix}
$$

![示意图](contribution-image:one)";
        let tex = convert(source, &images).unwrap();
        assert!(tex.contains(r"\textbf{因为} \("));
        assert!(tex.contains(r"\frac{1}{2}") && tex.contains(r"2\%"));
        assert!(tex.contains(r"\[") && tex.contains(r"\begin{pmatrix}"));
        assert!(tex.contains(r"\includegraphics[width=.8\linewidth]{images/test.png}"));
    }

    #[test]
    fn checks_formula_commands_and_requires_all_images_to_match() {
        assert!(validate_formula(r"\unknown{1}").is_err());
        assert!(validate_formula("x^^41").is_err());
        assert!(validate_formula(r"\frac{1}{2").is_err());
        assert!(validate_formula(r"\begin{matrix}1\end{cases}").is_err());
        assert_eq!(
            convert("![图](https://example.test/a.png)", &HashMap::new()).unwrap_err(),
            "invalid_contribution_image"
        );
        let tex = convert(r"正文 \unknown{1}，比例 5% & 10%。", &HashMap::new()).unwrap();
        assert!(tex.contains(r"\textbackslash{}unknown\{1\}") && tex.contains(r"5\% \& 10\%"));
    }
}
