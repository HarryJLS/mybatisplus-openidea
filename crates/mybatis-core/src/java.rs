//! A bounded lexer for top-level Java interface declarations and method names.
//! This is not a Java type checker. Bodies, literals and comments are skipped.
use crate::{MAX_DOCUMENT_BYTES, text::Name};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub name: Name,
    pub qualified_name: String,
    pub methods: Vec<Name>,
    pub parents: Vec<String>,
}

#[derive(Clone)]
struct Token<'a> {
    value: &'a str,
    start: usize,
    end: usize,
}

fn identifier(value: &str) -> bool {
    value.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
}

fn lex(text: &str) -> Result<Vec<Token<'_>>, String> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err("Java 文档超过 2 MiB".into());
    }
    let mut out = Vec::new();
    let mut offset = 0;
    while offset < text.len() {
        let rest = &text[offset..];
        let ch = rest.chars().next().unwrap();
        if ch.is_whitespace() {
            offset += ch.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            offset += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").ok_or("Java 注释尚未闭合")?;
            offset += end + 2;
            continue;
        }
        let start = offset;
        if rest.starts_with("\"\"\"") {
            offset += 3;
            loop {
                if offset >= text.len() {
                    return Err("Java 文本块尚未闭合".into());
                }
                if text[offset..].starts_with("\"\"\"") {
                    offset += 3;
                    break;
                }
                if text.as_bytes()[offset] == b'\\' {
                    offset += 1;
                    if offset < text.len() {
                        offset += text[offset..].chars().next().unwrap().len_utf8();
                    }
                } else {
                    offset += text[offset..].chars().next().unwrap().len_utf8();
                }
            }
        } else if ch == '"' || ch == '\'' {
            offset += 1;
            loop {
                if offset >= text.len() {
                    return Err("Java 字符串尚未闭合".into());
                }
                let next = text[offset..].chars().next().unwrap();
                offset += next.len_utf8();
                if next == ch {
                    break;
                }
                if next == '\\' && offset < text.len() {
                    offset += text[offset..].chars().next().unwrap().len_utf8();
                }
            }
        } else if ch.is_alphanumeric() || ch == '_' || ch == '$' {
            offset += ch.len_utf8();
            while offset < text.len() {
                let next = text[offset..].chars().next().unwrap();
                if !next.is_alphanumeric() && next != '_' && next != '$' {
                    break;
                }
                offset += next.len_utf8();
            }
        } else {
            offset += ch.len_utf8();
        }
        out.push(Token { value: &text[start..offset], start, end: offset });
        if out.len() > 200_000 {
            return Err("Java 文档 token 数量超过限制".into());
        }
    }
    Ok(out)
}

fn pairs(tokens: &[Token<'_>]) -> Result<Vec<Option<usize>>, String> {
    let mut out = vec![None; tokens.len()];
    let mut stack = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        match token.value {
            "{" | "(" | "[" => stack.push(i),
            "}" | ")" | "]" => {
                let start = stack.pop().ok_or("Java 括号不匹配")?;
                let expected = match token.value {
                    "}" => "{",
                    ")" => "(",
                    _ => "[",
                };
                if tokens[start].value != expected {
                    return Err("Java 括号不匹配".into());
                }
                out[start] = Some(i);
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("Java 括号尚未闭合".into());
    }
    Ok(out)
}

fn name(token: &Token<'_>) -> Name {
    Name { value: token.value.into(), span: token.start..token.end }
}

fn dotted(tokens: &[Token<'_>]) -> Option<String> {
    if tokens.is_empty() {
        return None;
    }
    for (i, token) in tokens.iter().enumerate() {
        if (i % 2 == 0 && !identifier(token.value)) || (i % 2 == 1 && token.value != ".") {
            return None;
        }
    }
    (tokens.len() % 2 == 1).then(|| tokens.iter().map(|t| t.value).collect())
}

fn methods(tokens: &[Token<'_>], pairs: &[Option<usize>], start: usize, end: usize) -> Vec<Name> {
    let mut names = Vec::new();
    let mut i = start;
    let mut member_start = start;
    let mut initializer = false;
    let mut found = false;
    while i < end {
        match tokens[i].value {
            "@" => {
                i += 1;
                if i < end && identifier(tokens[i].value) {
                    i += 1;
                }
                while i + 1 < end && tokens[i].value == "." && identifier(tokens[i + 1].value) {
                    i += 2;
                }
                if i < end && tokens[i].value == "(" {
                    i = pairs[i].unwrap() + 1;
                }
                continue;
            }
            "=" => initializer = true,
            "(" => {
                if !initializer && !found && i > member_start + 1 && identifier(tokens[i - 1].value) {
                    names.push(name(&tokens[i - 1]));
                    found = true;
                }
                i = pairs[i].unwrap() + 1;
                continue;
            }
            "{" => {
                i = pairs[i].unwrap() + 1;
                if !initializer {
                    member_start = i;
                    found = false;
                }
                continue;
            }
            ";" => {
                member_start = i + 1;
                initializer = false;
                found = false;
            }
            _ => {}
        }
        i += 1;
    }
    names
}

fn parents(header: &[Token<'_>], package: &str, imports: &HashMap<String, String>) -> Vec<String> {
    let mut angle = 0;
    let extends = header.iter().position(|t| {
        match t.value {
            "<" => angle += 1,
            ">" => angle -= 1,
            _ => {}
        }
        t.value == "extends" && angle == 0
    });
    let Some(extends) = extends else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut base = Vec::new();
    angle = 0;
    for token in header[extends + 1..].iter().chain(std::iter::once(&Token { value: ",", start: 0, end: 0 })) {
        match token.value {
            "<" => angle += 1,
            ">" => angle -= 1,
            "," if angle == 0 => {
                if let Some(base_name) = dotted(&base) {
                    let qualified = if base_name.contains('.') {
                        base_name.clone()
                    } else if let Some(import) = imports.get(&base_name) {
                        import.clone()
                    } else if package.is_empty() {
                        base_name.clone()
                    } else {
                        format!("{package}.{base_name}")
                    };
                    out.push(qualified);
                }
                base.clear();
            }
            _ if angle == 0 => base.push(token.clone()),
            _ => {}
        }
    }
    out
}

pub fn parse_interfaces(text: &str) -> Result<Vec<Interface>, String> {
    let tokens = lex(text)?;
    let pairs = pairs(&tokens)?;
    let mut package = String::new();
    let mut imports = HashMap::new();
    let mut out = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i].value {
            "package" | "import" => {
                let Some(end) = tokens[i..].iter().position(|t| t.value == ";").map(|n| i + n) else {
                    break;
                };
                if let Some(value) = dotted(&tokens[i + 1..end]) {
                    if tokens[i].value == "package" {
                        package = value;
                    } else {
                        imports.insert(value.rsplit('.').next().unwrap().into(), value);
                    }
                }
                i = end + 1;
                continue;
            }
            "interface" if i == 0 || tokens[i - 1].value != "@" => {
                let Some(type_name) = tokens.get(i + 1).filter(|t| identifier(t.value)) else {
                    i += 1;
                    continue;
                };
                let Some(body) = tokens[i + 2..].iter().position(|t| t.value == "{").map(|n| n + i + 2) else {
                    break;
                };
                let end = pairs[body].unwrap();
                let qualified_name =
                    if package.is_empty() { type_name.value.into() } else { format!("{package}.{}", type_name.value) };
                out.push(Interface {
                    name: name(type_name),
                    qualified_name,
                    methods: methods(&tokens, &pairs, body + 1, end),
                    parents: parents(&tokens[i + 2..body], &package, &imports),
                });
                i = end + 1;
                continue;
            }
            "{" | "(" => {
                i = pairs[i].unwrap() + 1;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapper_methods_ignore_annotation_arguments_comments_and_bodies() {
        let text = r#"package demo;
        // interface Wrong { void ghost(); }
        @Mapper public interface UserMapper {
            @Select({"select 'fake()'", "select 2"})
            java.util.List<User> find(@Param("id") long id);
            default String label() { return "interface Wrong { void ghost(); }"; }
            String X = helper("fake");
            class Nested { void hidden() {} }
            <T> T load(long id);
        }"#;
        let interfaces = parse_interfaces(text).unwrap();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].qualified_name, "demo.UserMapper");
        assert_eq!(
            interfaces[0].methods.iter().map(|m| m.value.as_str()).collect::<Vec<_>>(),
            ["find", "label", "load"]
        );
        for method in &interfaces[0].methods {
            assert_eq!(&text[method.span.clone()], method.value);
        }
    }

    #[test]
    fn inheritance_resolves_explicit_imports_and_skips_type_parameter_bounds() {
        let parsed = parse_interfaces("package demo; import base.BaseMapper; public interface Users<T extends Entity> extends BaseMapper<T>, Local<String> { T find(); }").unwrap();
        assert_eq!(parsed[0].parents, ["base.BaseMapper", "demo.Local"]);
    }

    #[test]
    fn annotation_types_classes_and_nested_interfaces_are_not_mappers() {
        let parsed = parse_interfaces("@interface Tag { String value(); } class Outer { interface Inner { void hidden(); } } interface Visible { void show(); }").unwrap();
        assert_eq!(parsed.iter().map(|i| i.name.value.as_str()).collect::<Vec<_>>(), ["Visible"]);
    }

    #[test]
    fn overloads_retain_every_source_anchor() {
        let parsed = parse_interfaces("interface 用户Mapper { void 查询(); void 查询(long id); }").unwrap();
        assert_eq!(parsed[0].methods.len(), 2);
    }

    #[test]
    fn annotations_without_arguments_do_not_consume_return_types_or_method_names() {
        let parsed =
            parse_interfaces("interface A { @Nullable User find(); @org.example.Nullable <T> T load(); }").unwrap();
        assert_eq!(parsed[0].methods.iter().map(|m| m.value.as_str()).collect::<Vec<_>>(), ["find", "load"]);
    }

    #[test]
    fn unclosed_input_and_oversized_documents_fail_without_partial_edges() {
        assert!(parse_interfaces("interface A { void a();").is_err());
        assert!(parse_interfaces(&" ".repeat(MAX_DOCUMENT_BYTES + 1)).is_err());
    }
}
