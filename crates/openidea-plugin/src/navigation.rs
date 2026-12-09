use crate::MyBatisPlugin;
use mybatis_core::{
    MAX_DOCUMENT_BYTES,
    java::parse_interfaces,
    mapper::{Kind, parse_mapper},
    text::{LineMap, Name},
};
use openidea_plugin::indexing::{Alias, Anchor, Document, DocumentIndexer, Edges};
use openidea_plugin::{Position, Range};

fn anchor(map: &LineMap<'_>, name: &Name, key: String) -> Option<Anchor> {
    let (sl, sc) = map.position(name.span.start)?;
    let (el, ec) = map.position(name.span.end)?;
    Some(Anchor { key, range: Range::new(Position::new(sl, sc), Position::new(el, ec)) })
}

fn publish(out: &mut Edges, map: &LineMap<'_>, name: &Name, definition: String, reference: String) {
    if let Some(definition) = anchor(map, name, definition) {
        out.definitions.push(definition);
    }
    if let Some(reference) = anchor(map, name, reference) {
        out.markers.push(reference.clone());
        out.references.push(reference);
    }
}

impl DocumentIndexer for MyBatisPlugin {
    fn index(&mut self, doc: &Document) -> Edges {
        let mut out = Edges::default();
        if doc.text.len() > MAX_DOCUMENT_BYTES {
            return out;
        }
        let map = LineMap::new(&doc.text);
        let extension = doc.path.rsplit('.').next().unwrap_or("");
        match extension {
            "java" => {
                let Ok(interfaces) = parse_interfaces(&doc.text) else {
                    return out;
                };
                if interfaces.iter().map(|i| (i.methods.len() + 1) * 2).sum::<usize>() > 4096
                    || interfaces.iter().map(|i| i.parents.len() * 2).sum::<usize>() > 256
                    || interfaces.iter().any(|i| {
                        i.qualified_name.len() + 16 > 1024
                            || i.methods.iter().any(|m| i.qualified_name.len() + m.value.len() + 16 > 1024)
                            || i.parents.iter().any(|p| p.len() + 16 > 1024)
                    })
                {
                    return Edges::default();
                }
                for interface in interfaces {
                    let namespace = &interface.qualified_name;
                    publish(
                        &mut out,
                        &map,
                        &interface.name,
                        format!("mybatis.java#{namespace}"),
                        format!("mybatis.xml#{namespace}"),
                    );
                    for method in &interface.methods {
                        publish(
                            &mut out,
                            &map,
                            method,
                            format!("mybatis.java#{namespace}#{}", method.value),
                            format!("mybatis.xml#{namespace}#{}", method.value),
                        );
                    }
                    for parent in interface.parents {
                        for prefix in ["mybatis.java", "mybatis.xml"] {
                            out.aliases.push(Alias {
                                prefix: format!("{prefix}#{namespace}#"),
                                target: format!("{prefix}#{parent}#"),
                            });
                        }
                    }
                }
            }
            "xml" => {
                let Ok(Some(mapper)) = parse_mapper(&doc.text) else {
                    return out;
                };
                let namespace = &mapper.namespace.value;
                if mapper.definitions.iter().map(|d| if d.kind == Kind::Statement { 2 } else { 1 }).sum::<usize>()
                    + mapper.references.len()
                    + 2
                    > 4096
                    || mapper.definitions.iter().any(|d| namespace.len() + d.name.value.len() + 32 > 1024)
                    || mapper.references.iter().any(|r| r.namespace.len() + r.name.value.len() + 32 > 1024)
                {
                    return Edges::default();
                }
                // A namespace rename must preserve its package prefix. Anchor only
                // the final class name, exactly as the Java identifier is anchored.
                if doc.text.get(mapper.namespace.span.clone()) == Some(namespace.as_str()) {
                    let simple = namespace.rsplit('.').next().unwrap_or(namespace);
                    let name = Name {
                        value: simple.into(),
                        span: mapper.namespace.span.end - simple.len()..mapper.namespace.span.end,
                    };
                    publish(
                        &mut out,
                        &map,
                        &name,
                        format!("mybatis.xml#{namespace}"),
                        format!("mybatis.java#{namespace}"),
                    );
                }
                for definition in mapper.definitions {
                    let key = definition.kind.key(namespace, &definition.name.value);
                    if definition.kind == Kind::Statement {
                        publish(
                            &mut out,
                            &map,
                            &definition.name,
                            key,
                            format!("mybatis.java#{namespace}#{}", definition.name.value),
                        );
                    } else if let Some(a) = anchor(&map, &definition.name, key) {
                        out.definitions.push(a);
                    }
                }
                for reference in mapper.references {
                    if let Some(a) =
                        anchor(&map, &reference.name, reference.kind.key(&reference.namespace, &reference.name.value))
                    {
                        out.references.push(a);
                    }
                }
            }
            _ => {}
        }
        // Keep host limits atomic: do not publish a partial association graph.
        if out.definitions.len() + out.references.len() > 4096 || out.markers.len() > 4096 || out.aliases.len() > 256 {
            return Edges::default();
        }
        let output_bytes =
            out.definitions.iter().chain(&out.references).chain(&out.markers).map(|a| a.key.len() + 32).sum::<usize>()
                + out.aliases.iter().map(|a| a.prefix.len() + a.target.len()).sum::<usize>();
        if output_bytes > MAX_DOCUMENT_BYTES {
            return Edges::default();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(path: &str, text: &str) -> Edges {
        MyBatisPlugin::default().index(&Document { path: path.into(), text: text.into(), symbols: vec![] })
    }

    #[test]
    fn java_and_xml_have_matching_bidirectional_keys() {
        let java = index("/project/UserMapper.java", "package demo; interface UserMapper { void find(); }");
        let xml = index(
            "/project/UserMapper.xml",
            "<mapper namespace='demo.UserMapper'><select id='find'>select 1</select></mapper>",
        );
        for reference in &java.references {
            assert!(xml.definitions.iter().any(|d| d.key == reference.key));
        }
        for reference in &xml.references {
            assert!(java.definitions.iter().any(|d| d.key == reference.key));
        }
        assert_eq!(java.markers.len(), 2);
        assert_eq!(xml.markers.len(), 2);
    }

    #[test]
    fn namespace_rename_preserves_package_and_utf16_columns() {
        let source = "<mapper namespace='demo.UserMapper'><select id='find'/></mapper>";
        let edges = index("a.xml", source);
        let range = edges.definitions[0].range;
        let map = LineMap::new(source);
        let start = map.offset(range.start.line, range.start.character).unwrap();
        let end = map.offset(range.end.line, range.end.character).unwrap();
        assert_eq!(&source[start..end], "UserMapper");
        let renamed = format!("{}AccountsMapper{}", &source[..start], &source[end..]);
        assert!(renamed.contains("demo.AccountsMapper"));
        let source = "<mapper namespace='demo.用户Mapper'><!-- 😀 --><select id='查询'/></mapper>";
        let edges = index("a.xml", source);
        let range = edges.definitions[1].range;
        let map = LineMap::new(source);
        assert_eq!(
            &source[map.offset(range.start.line, range.start.character).unwrap()
                ..map.offset(range.end.line, range.end.character).unwrap()],
            "查询"
        );
    }

    #[test]
    fn mapper_inheritance_and_cross_namespace_fragments_use_host_graph() {
        let edges =
            index("Child.java", "package demo; import parent.Base; interface Child extends Base<User> { void own(); }");
        assert_eq!(edges.aliases[1].prefix, "mybatis.xml#demo.Child#");
        assert_eq!(edges.aliases[1].target, "mybatis.xml#parent.Base#");
        let xml = index(
            "a.xml",
            "<mapper namespace='demo.Child'><sql id='columns'>id</sql><select id='own'><include refid='parent.Base.columns'/></select></mapper>",
        );
        assert!(xml.references.iter().any(|r| r.key == "mybatis.fragment#parent.Base#columns"));
    }

    #[test]
    fn malformed_documents_replace_old_graph_with_empty_edges() {
        let edges = index("a.xml", "<mapper namespace='demo.Mapper'><select");
        assert!(edges.definitions.is_empty() && edges.references.is_empty());
        assert!(index("pom.xml", "<project/>").definitions.is_empty());
    }

    #[test]
    fn shipped_demo_links_every_mapper_method_in_both_directions() {
        let java =
            index("demo/UserMapper.java", include_str!("../../../examples/demo/src/main/java/demo/UserMapper.java"));
        let xml = index(
            "mapper/UserMapper.xml",
            include_str!("../../../examples/demo/src/main/resources/mapper/UserMapper.xml"),
        );
        assert_eq!(java.markers.len(), 3);
        for reference in &java.references {
            assert!(xml.definitions.iter().any(|d| d.key == reference.key));
        }
        for reference in &xml.references {
            assert!(
                java.definitions.iter().chain(&xml.definitions).any(|d| d.key == reference.key),
                "unresolved demo reference {}",
                reference.key
            );
        }
    }

    #[test]
    fn oversized_keys_and_edge_counts_publish_no_partial_graph() {
        let java =
            format!("interface Mapper {{ {} }}", (0..2100).map(|i| format!("void find{i}();")).collect::<String>());
        assert!(index("Mapper.java", &java).definitions.is_empty());
        let xml = format!("<mapper namespace='demo.Mapper'><select id='{}'/></mapper>", "x".repeat(1024));
        assert!(index("Mapper.xml", &xml).definitions.is_empty());
    }
}
