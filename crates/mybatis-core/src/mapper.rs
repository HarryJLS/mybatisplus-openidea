//! Offline MyBatis / iBATIS XML parsing. External DTDs/entities are never resolved.
use crate::{MAX_DOCUMENT_BYTES, text::Name};
use roxmltree::{Document, Node, ParsingOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    MyBatis,
    Ibatis,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Statement,
    Fragment,
    ResultMap,
}

impl Kind {
    pub fn key(&self, namespace: &str, id: &str) -> String {
        match self {
            Self::Statement => format!("mybatis.xml#{namespace}#{id}"),
            Self::Fragment => format!("mybatis.fragment#{namespace}#{id}"),
            Self::ResultMap => format!("mybatis.result-map#{namespace}#{id}"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Definition {
    pub name: Name,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct Reference {
    pub name: Name,
    pub namespace: String,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct Mapper {
    pub dialect: Dialect,
    pub namespace: Name,
    pub definitions: Vec<Definition>,
    pub references: Vec<Reference>,
}

fn attribute(text: &str, node: Node<'_, '_>, key: &str) -> Option<Name> {
    let attr = node.attributes().find(|a| a.name() == key && a.namespace().is_none())?;
    let range = attr.range();
    let raw = text.get(range.clone())?;
    // Compute from the actual source: roxmltree's compact range_value stores
    // the spaces around '=' in a u8 and can misreport very widely spaced attributes.
    let equal = raw.find('=')?;
    let after = &raw[equal + 1..];
    let trimmed = after.trim_start();
    let start = range.start + equal + 1 + after.len() - trimmed.len() + 1;
    let end = range.end.checked_sub(1)?;
    if start > end || !matches!(trimmed.as_bytes().first(), Some(b'\'' | b'"')) {
        return None;
    }
    Some(Name { value: attr.value().into(), span: start..end })
}

fn reference(name: Name, local_namespace: &str, kind: Kind) -> Reference {
    let (namespace, value) = name
        .value
        .rsplit_once('.')
        .map(|(ns, id)| (ns.to_owned(), id.to_owned()))
        .unwrap_or_else(|| (local_namespace.into(), name.value.clone()));
    // A qualified reference's rename anchor covers only the final id.
    let prefix = name.value.len().saturating_sub(value.len());
    let span = (name.span.start + prefix)..name.span.end;
    Reference { name: Name { value, span }, namespace, kind }
}

pub fn parse_mapper(text: &str) -> Result<Option<Mapper>, String> {
    if text.len() > MAX_DOCUMENT_BYTES {
        return Err("XML 文档超过 2 MiB".into());
    }
    let doc = Document::parse_with_options(
        text,
        ParsingOptions { allow_dtd: true, nodes_limit: 50_000, entity_resolver: None },
    )
    .map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().namespace().is_some() {
        return Ok(None);
    }
    let dialect = match root.tag_name().name() {
        "mapper" => Dialect::MyBatis,
        "sqlMap" => Dialect::Ibatis,
        _ => return Ok(None),
    };
    let namespace =
        attribute(text, root, "namespace").filter(|n| !n.value.trim().is_empty()).ok_or("mapper 缺少 namespace")?;
    if namespace.value.len() > 1000 {
        return Err("namespace 长度超过索引限制".into());
    }
    let mut definitions = Vec::new();
    for node in root.children().filter(Node::is_element) {
        let kind = match (dialect, node.tag_name().name()) {
            (_, "select" | "insert" | "update" | "delete") => Kind::Statement,
            (Dialect::Ibatis, "statement" | "procedure") => Kind::Statement,
            (_, "sql") => Kind::Fragment,
            (_, "resultMap") => Kind::ResultMap,
            _ => continue,
        };
        if let Some(name) = attribute(text, node, "id").filter(|n| !n.value.trim().is_empty()) {
            definitions.push(Definition { name, kind });
            if definitions.len() > 4096 {
                return Err("XML 定义数量超过索引限制".into());
            }
        }
    }
    let mut references = Vec::new();
    for node in root.descendants().filter(Node::is_element) {
        if node.tag_name().name() == "include"
            && let Some(name) = attribute(text, node, "refid")
        {
            // Dynamic refids need property expansion and have no static target.
            if !name.value.is_empty()
                && !name.value.contains("${")
                && text.get(name.span.clone()) == Some(name.value.as_str())
            {
                references.push(reference(name, &namespace.value, Kind::Fragment));
            }
        }
        for key in ["resultMap", "extends"] {
            if key == "extends" && node.tag_name().name() != "resultMap" {
                continue;
            }
            if let Some(name) = attribute(text, node, key) {
                // Decode-free source ranges for comma-separated ids. Entity-encoded
                // reference values are intentionally skipped rather than misanchored.
                if text.get(name.span.clone()) != Some(name.value.as_str()) {
                    continue;
                }
                let mut offset = name.span.start;
                for part in name.value.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() && !trimmed.contains("${") {
                        let start = offset + part.len() - part.trim_start().len();
                        references.push(reference(
                            Name { value: trimmed.into(), span: start..start + trimmed.len() },
                            &namespace.value,
                            Kind::ResultMap,
                        ));
                        if references.len() > 4096 {
                            return Err("XML 引用数量超过索引限制".into());
                        }
                    }
                    offset += part.len() + 1;
                }
            }
        }
        if references.len() > 4096 {
            return Err("XML 引用数量超过索引限制".into());
        }
    }
    Ok(Some(Mapper { dialect, namespace, definitions, references }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_mapper_dtd_and_cdata_do_not_create_fake_statements() {
        let text = r#"<?xml version="1.0"?>
        <!DOCTYPE mapper PUBLIC "-//mybatis.org//DTD Mapper 3.0//EN" "https://mybatis.org/dtd/mybatis-3-mapper.dtd">
        <mapper namespace='demo.UserMapper'>
            <!-- <select id="fake"/> -->
            <sql id="columns">id, name</sql>
            <resultMap id="user" type="demo.User"/>
            <select id="find" resultMap="user"><include refid="columns"/> <![CDATA[select '<select id="fake"/>' ]]></select>
        </mapper>"#;
        let mapper = parse_mapper(text).unwrap().unwrap();
        assert_eq!(mapper.definitions.len(), 3);
        assert_eq!(mapper.references.len(), 2);
        for def in mapper.definitions {
            assert_eq!(&text[def.name.span], def.name.value);
        }
    }

    #[test]
    fn qualified_and_multiple_references_cover_only_the_target_name() {
        let text = r#"<mapper namespace="demo.UserMapper"><select id="find" resultMap="local, other.Mapper.remote"><include refid="other.Mapper.columns"/></select></mapper>"#;
        let mapper = parse_mapper(text).unwrap().unwrap();
        assert_eq!(
            mapper.references.iter().map(|r| r.name.value.as_str()).collect::<Vec<_>>(),
            ["local", "remote", "columns"]
        );
        for r in &mapper.references {
            assert_eq!(&text[r.name.span.clone()], r.name.value);
        }
        assert_eq!(mapper.references[2].namespace, "other.Mapper");
    }

    #[test]
    fn normal_xml_is_ignored_and_malformed_mapper_is_rejected() {
        assert!(parse_mapper("<beans/>").unwrap().is_none());
        assert!(parse_mapper("<mapper namespace='x'><select></mapper>").is_err());
        assert!(parse_mapper("<mapper/>").is_err());
    }

    #[test]
    fn external_entities_are_never_loaded() {
        let xml = "<!DOCTYPE mapper [<!ENTITY secret SYSTEM 'file:///etc/passwd'>]><mapper namespace='x'><select id='a'>&secret;</select></mapper>";
        assert!(parse_mapper(xml).is_err());
    }

    #[test]
    fn widely_spaced_attributes_still_have_correct_source_spans() {
        let xml = format!("<mapper namespace{}= 'demo.Mapper'><select id='find'/></mapper>", " ".repeat(300));
        let mapper = parse_mapper(&xml).unwrap().unwrap();
        assert_eq!(&xml[mapper.namespace.span], "demo.Mapper");
    }

    #[test]
    fn dynamic_and_entity_encoded_fragment_references_are_not_misanchored() {
        let xml = "<mapper namespace='x'><select id='find'><include refid='${fragment}'/><include refid='other.&#99;olumns'/></select></mapper>";
        let mapper = parse_mapper(xml).unwrap().unwrap();
        assert!(mapper.references.is_empty());
    }

    #[test]
    fn ibatis_sqlmap_supports_namespaced_statements_and_legacy_tags() {
        let xml = r#"<!DOCTYPE sqlMap PUBLIC "-//ibatis.apache.org//DTD SQL Map 2.0//EN" "http://ibatis.apache.org/dtd/sql-map-2.dtd">
        <sqlMap namespace="CrmContactPerson">
            <resultMap id="BaseResultMap" class="demo.CrmContactPersonDO"/>
            <sql id="columns">id, name</sql>
            <statement id="truncate">delete from t</statement>
            <procedure id="refresh">call refresh()</procedure>
            <insert id="insert">insert into t(id) values (#id#)</insert>
            <select id="find" resultMap="BaseResultMap"><include refid="columns"/></select>
        </sqlMap>"#;
        let mapper = parse_mapper(xml).unwrap().unwrap();
        assert_eq!(mapper.dialect, Dialect::Ibatis);
        assert_eq!(mapper.namespace.value, "CrmContactPerson");
        assert_eq!(
            mapper.definitions.iter().map(|d| d.name.value.as_str()).collect::<Vec<_>>(),
            ["BaseResultMap", "columns", "truncate", "refresh", "insert", "find"]
        );
        assert_eq!(
            mapper.references.iter().map(|r| r.name.value.as_str()).collect::<Vec<_>>(),
            ["BaseResultMap", "columns"]
        );
    }
}
