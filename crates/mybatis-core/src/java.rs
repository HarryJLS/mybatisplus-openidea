//! Bounded Java scanning for Mapper interfaces and iBATIS DAO call sites.
//! This is not a Java type checker.
use crate::{MAX_DOCUMENT_BYTES, text::Name};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub name: Name,
    pub qualified_name: String,
    pub methods: Vec<Name>,
    pub parents: Vec<String>,
}

/// A statically named iBATIS statement call and the DAO method that contains it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IbatisCall {
    pub method: Name,
    pub namespace: String,
    /// The statement id inside the quoted `namespace.id` string.
    pub statement: Name,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPublish {
    /// Event class name in `publishEvent(new EventClass(...))`.
    pub event: Name,
    pub qualified_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventListener {
    pub method: Name,
    /// Event type in the listener method's first parameter.
    pub event: Name,
    pub qualified_type: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpringEvents {
    pub publishes: Vec<EventPublish>,
    pub listeners: Vec<EventListener>,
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

fn class_extends_sqlmap(header: &[Token<'_>]) -> bool {
    let Some(extends) = header.iter().position(|token| token.value == "extends") else {
        return false;
    };
    header[extends + 1..].iter().any(|token| token.value == "SqlMapClientDaoSupport")
}

fn skip_annotation(tokens: &[Token<'_>], pairs: &[Option<usize>], index: &mut usize, end: usize) {
    *index += 1;
    if *index < end && identifier(tokens[*index].value) {
        *index += 1;
    }
    while *index + 1 < end && tokens[*index].value == "." && identifier(tokens[*index + 1].value) {
        *index += 2;
    }
    if *index < end && tokens[*index].value == "(" {
        *index = pairs[*index].unwrap() + 1;
    }
}

fn simple_statement_id(token: &Token<'_>) -> Option<(String, Name)> {
    if token.value.len() < 4 || !token.value.starts_with('"') || !token.value.ends_with('"') {
        return None;
    }
    let value = &token.value[1..token.value.len() - 1];
    // Escaped or dynamically composed ids cannot be anchored safely without
    // evaluating Java string semantics.
    if value.trim() != value || value.contains(['\\', '\r', '\n']) {
        return None;
    }
    let (namespace, statement) = value.rsplit_once('.')?;
    if namespace.is_empty() || statement.is_empty() {
        return None;
    }
    let start = token.start + 1 + value.len() - statement.len();
    Some((namespace.into(), Name { value: statement.into(), span: start..token.end - 1 }))
}

fn ibatis_statement_method(value: &str) -> bool {
    matches!(
        value,
        "insert" | "update" | "delete" | "queryForObject" | "queryForList" | "queryForMap" | "queryForPaginatedList"
    )
}

fn scan_ibatis_calls(
    tokens: &[Token<'_>],
    pairs: &[Option<usize>],
    method: &Name,
    start: usize,
    end: usize,
    out: &mut Vec<IbatisCall>,
    seen: &mut BTreeSet<(usize, usize, String)>,
) -> Result<(), String> {
    let mut i = start;
    while i < end {
        if i > start
            && tokens[i - 1].value == "."
            && identifier(tokens[i].value)
            && ibatis_statement_method(tokens[i].value)
            && i + 1 < end
            && tokens[i + 1].value == "("
        {
            let close = pairs[i + 1].unwrap();
            if i + 2 < close
                && let Some((namespace, statement)) = simple_statement_id(&tokens[i + 2])
            {
                let unique = (method.span.start, method.span.end, format!("{namespace}.{}", statement.value));
                if seen.insert(unique) {
                    out.push(IbatisCall { method: method.clone(), namespace, statement });
                    if out.len() > 4096 {
                        return Err("iBATIS statement 调用数量超过索引限制".into());
                    }
                }
            }
        }
        i += 1;
    }
    Ok(())
}

fn scan_sqlmap_class_methods(
    tokens: &[Token<'_>],
    pairs: &[Option<usize>],
    start: usize,
    end: usize,
    out: &mut Vec<IbatisCall>,
    seen: &mut BTreeSet<(usize, usize, String)>,
) -> Result<(), String> {
    let mut i = start;
    let mut member_start = start;
    let mut initializer = false;
    while i < end {
        match tokens[i].value {
            "@" => {
                skip_annotation(tokens, pairs, &mut i, end);
                continue;
            }
            "=" => {
                initializer = true;
                i += 1;
            }
            "(" if !initializer && i > member_start && identifier(tokens[i - 1].value) => {
                let params_end = pairs[i].unwrap();
                let mut next = params_end + 1;
                let mut body = None;
                while next < end {
                    match tokens[next].value {
                        ";" => {
                            next += 1;
                            break;
                        }
                        "{" => {
                            let close = pairs[next].unwrap();
                            body = Some((next + 1, close));
                            next = close + 1;
                            break;
                        }
                        "(" => next = pairs[next].unwrap() + 1,
                        _ => next += 1,
                    }
                }
                if let Some((body_start, body_end)) = body {
                    // Associate every static statement id with its outer DAO
                    // method, including calls inside SqlMapClientCallback blocks.
                    let method = name(&tokens[i - 1]);
                    scan_ibatis_calls(tokens, pairs, &method, body_start, body_end, out, seen)?;
                }
                i = next;
                member_start = i;
                initializer = false;
            }
            "(" => {
                i = pairs[i].unwrap() + 1;
            }
            "{" => {
                // Nested types and initializer blocks are not DAO methods.
                i = pairs[i].unwrap() + 1;
                member_start = i;
                initializer = false;
            }
            ";" => {
                i += 1;
                member_start = i;
                initializer = false;
            }
            _ => i += 1,
        }
    }
    Ok(())
}

#[derive(Default)]
struct TypeContext {
    package: String,
    imports: HashMap<String, String>,
}

fn type_context(tokens: &[Token<'_>]) -> TypeContext {
    let mut context = TypeContext::default();
    let mut i = 0;
    while i < tokens.len() {
        if !matches!(tokens[i].value, "package" | "import") {
            i += 1;
            continue;
        }
        let keyword = tokens[i].value;
        let Some(end) = tokens[i + 1..].iter().position(|token| token.value == ";").map(|n| i + 1 + n) else {
            break;
        };
        if keyword == "package" {
            if let Some(package) = dotted(&tokens[i + 1..end]) {
                context.package = package;
            }
        } else if let Some(import) = dotted(&tokens[i + 1..end]) {
            context.imports.insert(import.rsplit('.').next().unwrap().into(), import);
        }
        i = end + 1;
    }
    context
}

fn resolve_type(name: &Name, context: &TypeContext) -> Option<String> {
    if name.value.is_empty() {
        return None;
    }
    if let Some((first, rest)) = name.value.split_once('.') {
        if let Some(import) = context.imports.get(first) {
            return Some(format!("{import}.{rest}"));
        }
        if first.chars().next().is_some_and(char::is_lowercase) {
            return Some(name.value.clone());
        }
        return Some(if context.package.is_empty() {
            name.value.clone()
        } else {
            format!("{}.{}", context.package, name.value)
        });
    }
    Some(context.imports.get(&name.value).cloned().unwrap_or_else(|| {
        if context.package.is_empty() { name.value.clone() } else { format!("{}.{}", context.package, name.value) }
    }))
}

fn dotted_type(tokens: &[Token<'_>], start: usize, end: usize) -> Option<Name> {
    if start >= end || !identifier(tokens[start].value) {
        return None;
    }
    let mut last = start;
    let mut i = start + 1;
    while i + 1 < end && tokens[i].value == "." && identifier(tokens[i + 1].value) {
        last = i + 1;
        i += 2;
    }
    Some(Name {
        value: tokens[start..=last].iter().map(|token| token.value).collect(),
        span: tokens[start].start..tokens[last].end,
    })
}

fn event_listener_annotation(tokens: &[Token<'_>], index: usize, end: usize) -> bool {
    let mut i = index + 1;
    if i >= end || !identifier(tokens[i].value) {
        return false;
    }
    let mut last = tokens[i].value;
    i += 1;
    while i + 1 < end && tokens[i].value == "." && identifier(tokens[i + 1].value) {
        last = tokens[i + 1].value;
        i += 2;
    }
    matches!(last, "EventListener" | "TransactionalEventListener")
}

fn first_parameter_type(tokens: &[Token<'_>], pairs: &[Option<usize>], start: usize, end: usize) -> Option<Name> {
    let mut i = start;
    while i < end {
        match tokens[i].value {
            "@" => skip_annotation(tokens, pairs, &mut i, end),
            "final" => i += 1,
            value if identifier(value) => break,
            _ => i += 1,
        }
    }
    dotted_type(tokens, i, end)
}

fn scan_event_listener_methods(
    tokens: &[Token<'_>],
    pairs: &[Option<usize>],
    context: &TypeContext,
    start: usize,
    end: usize,
    out: &mut Vec<EventListener>,
    seen: &mut BTreeSet<(usize, usize, String)>,
) -> Result<(), String> {
    let mut i = start;
    let mut member_start = start;
    let mut initializer = false;
    let mut event_listener = false;
    while i < end {
        match tokens[i].value {
            "@" => {
                event_listener |= event_listener_annotation(tokens, i, end);
                skip_annotation(tokens, pairs, &mut i, end);
                continue;
            }
            "=" => {
                initializer = true;
                i += 1;
            }
            "(" if !initializer && i > member_start && identifier(tokens[i - 1].value) => {
                let params_end = pairs[i].unwrap();
                if event_listener
                    && let Some(event) = first_parameter_type(tokens, pairs, i + 1, params_end)
                    && let Some(qualified_type) = resolve_type(&event, context)
                {
                    let method = name(&tokens[i - 1]);
                    let unique = (method.span.start, event.span.start, qualified_type.clone());
                    if seen.insert(unique) {
                        out.push(EventListener { method, event, qualified_type });
                        if out.len() > 4096 {
                            return Err("Spring 事件监听方法数量超过索引限制".into());
                        }
                    }
                }
                let mut next = params_end + 1;
                while next < end {
                    match tokens[next].value {
                        ";" => {
                            next += 1;
                            break;
                        }
                        "{" => {
                            next = pairs[next].unwrap() + 1;
                            break;
                        }
                        "(" => next = pairs[next].unwrap() + 1,
                        _ => next += 1,
                    }
                }
                i = next;
                member_start = i;
                initializer = false;
                event_listener = false;
            }
            "(" => i = pairs[i].unwrap() + 1,
            "{" => {
                i = pairs[i].unwrap() + 1;
                member_start = i;
                initializer = false;
                event_listener = false;
            }
            ";" => {
                i += 1;
                member_start = i;
                initializer = false;
                event_listener = false;
            }
            _ => i += 1,
        }
    }
    Ok(())
}

/// Finds static Spring `publishEvent(new Event(...))` calls and methods
/// annotated with `@EventListener` / `@TransactionalEventListener`.
pub fn parse_spring_events(text: &str) -> Result<SpringEvents, String> {
    let tokens = lex(text)?;
    let pairs = pairs(&tokens)?;
    let context = type_context(&tokens);
    let mut events = SpringEvents::default();
    let mut publishes = BTreeSet::new();
    let mut listeners = BTreeSet::new();

    for i in 1..tokens.len().saturating_sub(1) {
        if tokens[i].value == "publishEvent"
            && tokens[i - 1].value == "."
            && tokens[i + 1].value == "("
            && i + 2 < pairs[i + 1].unwrap()
            && tokens[i + 2].value == "new"
            && let Some(event) = dotted_type(&tokens, i + 3, pairs[i + 1].unwrap())
            && let Some(qualified_type) = resolve_type(&event, &context)
        {
            let unique = (event.span.start, qualified_type.clone());
            if publishes.insert(unique) {
                events.publishes.push(EventPublish { event, qualified_type });
                if events.publishes.len() > 4096 {
                    return Err("Spring 事件发布点数量超过索引限制".into());
                }
            }
        }
    }

    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].value == "class" && (i == 0 || !matches!(tokens[i - 1].value, "." | "@")) {
            let mut body = None;
            let mut next = i + 2;
            while next < tokens.len() {
                match tokens[next].value {
                    "{" => {
                        body = Some((next, pairs[next].unwrap()));
                        break;
                    }
                    ";" => break,
                    "(" => next = pairs[next].unwrap() + 1,
                    _ => next += 1,
                }
            }
            if let Some((body_start, body_end)) = body {
                scan_event_listener_methods(
                    &tokens,
                    &pairs,
                    &context,
                    body_start + 1,
                    body_end,
                    &mut events.listeners,
                    &mut listeners,
                )?;
            }
        }
        i += 1;
    }
    Ok(events)
}

/// Finds namespaced iBATIS statement calls in classes that directly extend
/// Spring's `SqlMapClientDaoSupport`. Dynamic ids and variable indirection are
/// intentionally skipped because they cannot be resolved without type analysis.
pub fn parse_ibatis_calls(text: &str) -> Result<Vec<IbatisCall>, String> {
    let tokens = lex(text)?;
    let pairs = pairs(&tokens)?;
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let mut i = 0;
    while i < tokens.len() {
        if tokens[i].value == "class" && (i == 0 || !matches!(tokens[i - 1].value, "." | "@")) {
            if tokens.get(i + 1).is_none_or(|token| !identifier(token.value)) {
                i += 1;
                continue;
            }
            let mut body = None;
            let mut next = i + 2;
            while next < tokens.len() {
                match tokens[next].value {
                    "{" => {
                        body = Some((next, pairs[next].unwrap()));
                        break;
                    }
                    ";" => break,
                    "(" => next = pairs[next].unwrap() + 1,
                    _ => next += 1,
                }
            }
            let Some((body_start, body_end)) = body else {
                i += 1;
                continue;
            };
            if class_extends_sqlmap(&tokens[i + 2..body_start]) {
                scan_sqlmap_class_methods(&tokens, &pairs, body_start + 1, body_end, &mut out, &mut seen)?;
            }
            i = body_end + 1;
            continue;
        }
        if matches!(tokens[i].value, "{" | "(") {
            i = pairs[i].unwrap() + 1;
            continue;
        }
        i += 1;
    }
    Ok(out)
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

    #[test]
    fn ibatis_calls_are_attached_to_enclosing_dao_methods() {
        let text = r#"package demo;
        public class CrmContactPersonDAOImpl extends SqlMapClientDaoSupport implements CrmContactPersonDAO {
            public long insert(CrmContactPersonDO value) {
                return (Long) getSqlMapClientTemplate().insert("CrmContactPerson.insert", value);
            }
            public int delete(Long id) {
                Map<String, Object> params = new HashMap<String, Object>();
                return getSqlMapClientTemplate().update("CrmContactPerson.deleteByPrimaryKey", params);
            }
            public void batch(List<CrmContactPersonDO> values) {
                getSqlMapClientTemplate().execute(new SqlMapClientCallback<Object>() {
                    public Object doInSqlMapClient(SqlMapExecutor executor) {
                        return executor.update("CrmContactPerson.updateSelective", values);
                    }
                });
            }
        }"#;
        let calls = parse_ibatis_calls(text).unwrap();
        assert_eq!(
            calls
                .iter()
                .map(|c| (c.method.value.as_str(), c.namespace.as_str(), c.statement.value.as_str()))
                .collect::<Vec<_>>(),
            [
                ("insert", "CrmContactPerson", "insert"),
                ("delete", "CrmContactPerson", "deleteByPrimaryKey"),
                ("batch", "CrmContactPerson", "updateSelective"),
            ]
        );
        for call in &calls {
            assert_eq!(&text[call.method.span.clone()], call.method.value);
            assert_eq!(&text[call.statement.span.clone()], call.statement.value);
        }
    }

    #[test]
    fn ibatis_scan_ignores_non_dao_classes_and_dynamic_statement_ids() {
        let text = r#"class Service {
            void run() { helper.update("Orders.update", value); }
        }
        class DynamicDAO extends SqlMapClientDaoSupport {
            void update(String id) { getSqlMapClientTemplate().update(id, value); }
            void escaped() { getSqlMapClientTemplate().update("Orders.\u0075pdate", value); }
            void staticCall() { getSqlMapClientTemplate().queryForList("Orders.find", value); }
        }"#;
        let calls = parse_ibatis_calls(text).unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].method.value, "staticCall");
        assert_eq!(calls[0].statement.value, "find");
    }

    #[test]
    fn spring_event_publishers_and_listeners_resolve_imports_and_package() {
        let publisher = r#"package demo.publisher;
        import demo.event.RatingCompletedEvent;
        class RatingService {
            void run() {
                applicationEventPublisher.publishEvent(new RatingCompletedEvent(this, 1));
                applicationEventPublisher.publishEvent(event);
            }
        }"#;
        let events = parse_spring_events(publisher).unwrap();
        assert_eq!(events.publishes.len(), 1);
        assert_eq!(events.publishes[0].event.value, "RatingCompletedEvent");
        assert_eq!(events.publishes[0].qualified_type, "demo.event.RatingCompletedEvent");
        assert_eq!(&publisher[events.publishes[0].event.span.clone()], "RatingCompletedEvent");

        let listener_source = r#"package demo.event;
        import org.springframework.context.event.EventListener;
        import org.springframework.transaction.event.TransactionalEventListener;
        class RatingListener {
            @Async("eventExecutor")
            @EventListener
            public void onRatingCompleted(RatingCompletedEvent event) {}
            @TransactionalEventListener(phase = AFTER_COMMIT)
            public void onNotify(final MerchantRatingNotifyEvent event) {}
        }"#;
        let events = parse_spring_events(listener_source).unwrap();
        assert_eq!(
            events
                .listeners
                .iter()
                .map(|listener| (
                    listener.method.value.as_str(),
                    listener.event.value.as_str(),
                    listener.qualified_type.as_str()
                ))
                .collect::<Vec<_>>(),
            [
                ("onRatingCompleted", "RatingCompletedEvent", "demo.event.RatingCompletedEvent"),
                ("onNotify", "MerchantRatingNotifyEvent", "demo.event.MerchantRatingNotifyEvent"),
            ]
        );
        for event_listener in &events.listeners {
            assert_eq!(&listener_source[event_listener.method.span.clone()], event_listener.method.value);
            assert_eq!(&listener_source[event_listener.event.span.clone()], event_listener.event.value);
        }
    }
}
