use crate::MyBatisPlugin;
use mybatis_core::{
    MAX_DOCUMENT_BYTES,
    java::{Interface, parse_ibatis_calls, parse_interfaces, parse_spring_events},
    mapper::{Dialect, Kind, parse_mapper},
    text::{LineMap, Name},
};
use openidea_plugin::indexing::{Alias, Anchor, Document, DocumentIndexer, Edges};
use openidea_plugin::{Position, Range, host};
use std::collections::{BTreeMap, BTreeSet};

const FILE_ICON_SET: &str = "mapper-files";
const FILE_ICON_JAVA: &str = "mapper-java-file";
const FILE_ICON_XML: &str = "mapper-xml-file";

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

#[derive(Default)]
struct JavaFileState {
    interfaces: Vec<String>,
    ibatis_calls: bool,
}

/// Project-tree icons are not tied to document-indexer keys. Keep the current
/// mapper files here and publish one complete icon set whenever that set changes.
#[derive(Default)]
pub(crate) struct FileIconState {
    java: BTreeMap<String, JavaFileState>,
    xml: BTreeMap<String, String>,
    applied: BTreeMap<String, String>,
}

impl FileIconState {
    pub fn forget(&mut self, path: &str) {
        self.java.remove(path);
        self.xml.remove(path);
        self.sync();
    }

    pub fn observe_java(&mut self, path: &str, interfaces: &[Interface], ibatis_calls: bool) {
        let names = interfaces.iter().map(|interface| interface.qualified_name.clone()).collect::<Vec<_>>();
        if names.is_empty() && !ibatis_calls {
            self.java.remove(path);
        } else {
            self.java.insert(path.into(), JavaFileState { interfaces: names, ibatis_calls });
        }
        self.sync();
    }

    pub fn observe_xml(&mut self, path: &str, namespace: &str) {
        self.xml.insert(path.into(), namespace.into());
        self.sync();
    }

    fn sync(&mut self) {
        let namespaces = self.xml.values().map(String::as_str).collect::<BTreeSet<_>>();
        let mut icons = self.xml.keys().map(|path| (path.clone(), FILE_ICON_XML.into())).collect::<BTreeMap<_, _>>();
        for (path, state) in &self.java {
            let mapper_interface = state.interfaces.iter().any(|name| namespaces.contains(name.as_str()));
            if state.ibatis_calls || mapper_interface {
                icons.insert(path.clone(), FILE_ICON_JAVA.into());
            }
        }
        if icons == self.applied || icons.len() > 10_000 {
            return;
        }
        let items = icons.iter().map(|(path, icon)| (path.clone(), icon.clone())).collect::<Vec<_>>();
        // Navigation remains useful when icons cannot be published, so host
        // failures do not escape from the document indexer.
        if host::set_file_icons(FILE_ICON_SET, &items).is_ok() {
            self.applied = icons;
        }
    }
}

impl DocumentIndexer for MyBatisPlugin {
    fn index(&mut self, doc: &Document) -> Edges {
        let mut out = Edges::default();
        self.file_icons.forget(&doc.path);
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
                let Ok(calls) = parse_ibatis_calls(&doc.text) else {
                    return out;
                };
                let Ok(spring_events) = parse_spring_events(&doc.text) else {
                    return out;
                };
                if interfaces.iter().map(|i| (i.methods.len() + 1) * 2).sum::<usize>()
                    + calls.len().saturating_mul(3)
                    + spring_events.publishes.len().saturating_mul(3)
                    + spring_events.listeners.len().saturating_mul(3)
                    > 4096
                    || interfaces.iter().map(|i| i.parents.len() * 2).sum::<usize>() > 256
                    || interfaces.iter().any(|i| {
                        i.qualified_name.len() + 16 > 1024
                            || i.methods.iter().any(|m| i.qualified_name.len() + m.value.len() + 16 > 1024)
                            || i.parents.iter().any(|p| p.len() + 16 > 1024)
                    })
                    || calls.iter().any(|call| {
                        call.namespace.len() + call.statement.value.len() + 32 > 1024
                            || call.namespace.is_empty()
                            || call.statement.value.is_empty()
                    })
                    || spring_events.publishes.iter().any(|event| event.qualified_type.len() + 32 > 1024)
                    || spring_events.listeners.iter().any(|event| event.qualified_type.len() + 32 > 1024)
                {
                    return Edges::default();
                }
                self.file_icons.observe_java(&doc.path, &interfaces, !calls.is_empty());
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
                for call in calls {
                    let java_key = format!("mybatis.java#{}#{}", call.namespace, call.statement.value);
                    let xml_key = format!("mybatis.xml#{}#{}", call.namespace, call.statement.value);
                    // Keep the DAO method as the reverse-navigation target, but
                    // place the gutter marker on the actual statement call line.
                    if let Some(definition) = anchor(&map, &call.method, java_key) {
                        out.definitions.push(definition);
                    }
                    if let Some(reference) = anchor(&map, &call.method, xml_key.clone()) {
                        out.references.push(reference);
                    }
                    if let Some(statement) = anchor(&map, &call.statement, xml_key) {
                        out.markers.push(statement.clone());
                        out.references.push(statement);
                    }
                }
                for event in spring_events.publishes {
                    let publisher_key = format!("spring.event.publisher#{}", event.qualified_type);
                    let listener_key = format!("spring.event.listener#{}", event.qualified_type);
                    if let Some(definition) = anchor(&map, &event.event, publisher_key) {
                        out.definitions.push(definition);
                    }
                    if let Some(reference) = anchor(&map, &event.event, listener_key) {
                        out.markers.push(reference.clone());
                        out.references.push(reference);
                    }
                }
                for listener in spring_events.listeners {
                    let publisher_key = format!("spring.event.publisher#{}", listener.qualified_type);
                    let listener_key = format!("spring.event.listener#{}", listener.qualified_type);
                    if let Some(definition) = anchor(&map, &listener.method, listener_key) {
                        out.definitions.push(definition);
                    }
                    if let Some(reference) = anchor(&map, &listener.method, publisher_key.clone()) {
                        out.markers.push(reference.clone());
                        out.references.push(reference);
                    }
                    if let Some(event) = anchor(&map, &listener.event, publisher_key) {
                        out.references.push(event);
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
                self.file_icons.observe_xml(&doc.path, namespace);
                // MyBatis namespaces name a Java interface. iBATIS namespaces are
                // arbitrary statement prefixes and have no direct Java type target.
                if mapper.dialect == Dialect::MyBatis
                    && doc.text.get(mapper.namespace.span.clone()) == Some(namespace.as_str())
                {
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
    use openidea_plugin::mock::MockHost;

    fn index(path: &str, text: &str) -> Edges {
        let _host = MockHost::install().with_capabilities(&["project.read"]);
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
    fn ibatis_dao_calls_and_sqlmap_statements_are_bidirectionally_linked() {
        let java_source = r#"package demo;
        class CrmContactPersonDAOImpl extends SqlMapClientDaoSupport implements CrmContactPersonDAO {
            public long insert(CrmContactPersonDO value) {
                return (Long) getSqlMapClientTemplate().insert("CrmContactPerson.insert", value);
            }
            public int deleteByPrimaryKey(Long id, String modifier) {
                return getSqlMapClientTemplate().update("CrmContactPerson.deleteByPrimaryKey", id);
            }
        }"#;
        let xml_source = r#"<!DOCTYPE sqlMap PUBLIC "-//ibatis.apache.org//DTD SQL Map 2.0//EN" "http://ibatis.apache.org/dtd/sql-map-2.dtd">
        <sqlMap namespace="CrmContactPerson">
            <insert id="insert">insert into t(id) values (#id#)</insert>
            <update id="deleteByPrimaryKey">update t set is_deleted = 'Y' where id = #id#</update>
        </sqlMap>"#;
        let java = index("/project/CrmContactPersonDAOImpl.java", java_source);
        let xml = index("/project/sqlmap_CrmContactPerson.xml", xml_source);

        assert_eq!(java.markers.len(), 2);
        assert_eq!(xml.markers.len(), 2);
        for definition in &xml.definitions {
            assert!(java.references.iter().any(|reference| reference.key == definition.key));
        }
        for reference in &xml.references {
            assert!(java.definitions.iter().any(|definition| definition.key == reference.key));
        }

        let marker =
            java.markers.iter().find(|marker| marker.key == "mybatis.xml#CrmContactPerson#deleteByPrimaryKey").unwrap();
        let map = LineMap::new(java_source);
        let start = map.offset(marker.range.start.line, marker.range.start.character).unwrap();
        let end = map.offset(marker.range.end.line, marker.range.end.character).unwrap();
        assert_eq!(&java_source[start..end], "deleteByPrimaryKey");
        assert!(
            java_source
                .lines()
                .nth(marker.range.start.line as usize)
                .unwrap()
                .contains("getSqlMapClientTemplate().update")
        );
    }

    #[test]
    fn mapper_files_publish_blue_java_and_red_xml_tree_icons() {
        let host = MockHost::install().with_capabilities(&["project.read"]);
        let mut plugin = MyBatisPlugin::default();
        let java_path = "/project/CrmContactPersonDAOImpl.java";
        let xml_path = "/project/sqlmap_CrmContactPerson.xml";
        plugin.index(&Document {
            path: java_path.into(),
            text: r#"class CrmContactPersonDAOImpl extends SqlMapClientDaoSupport {
                void insert(Object value) { getSqlMapClientTemplate().insert("CrmContactPerson.insert", value); }
            }"#
            .into(),
            symbols: vec![],
        });
        plugin.index(&Document {
            path: xml_path.into(),
            text:
                r#"<sqlMap namespace="CrmContactPerson"><insert id="insert">insert into t values (1)</insert></sqlMap>"#
                    .into(),
            symbols: vec![],
        });

        let icons = host.file_icons();
        assert_eq!(icons[&(FILE_ICON_SET.into(), java_path.into())].0, FILE_ICON_JAVA);
        assert_eq!(icons[&(FILE_ICON_SET.into(), xml_path.into())].0, FILE_ICON_XML);

        plugin.index(&Document { path: java_path.into(), text: "class PlainService {}".into(), symbols: vec![] });
        let icons = host.file_icons();
        assert!(!icons.contains_key(&(FILE_ICON_SET.into(), java_path.into())));
        assert_eq!(icons[&(FILE_ICON_SET.into(), xml_path.into())].0, FILE_ICON_XML);
    }

    #[test]
    fn spring_event_publishers_and_listeners_have_bidirectional_edges() {
        let publisher = index(
            "/project/RatingService.java",
            r#"package demo;
            import demo.event.RatingCompletedEvent;
            class RatingService {
                void run() { applicationEventPublisher.publishEvent(new RatingCompletedEvent(this, 1)); }
            }"#,
        );
        let listener = index(
            "/project/RatingCompletedListener.java",
            r#"package demo.event;
            import org.springframework.context.event.EventListener;
            class RatingCompletedListener {
                @EventListener public void onRatingCompleted(RatingCompletedEvent event) {}
            }"#,
        );
        let event = "demo.event.RatingCompletedEvent";
        let publisher_key = format!("spring.event.publisher#{event}");
        let listener_key = format!("spring.event.listener#{event}");
        assert!(publisher.definitions.iter().any(|anchor| anchor.key == publisher_key));
        assert!(publisher.references.iter().any(|anchor| anchor.key == listener_key));
        assert!(publisher.markers.iter().any(|anchor| anchor.key == listener_key));
        assert!(listener.definitions.iter().any(|anchor| anchor.key == listener_key));
        assert!(listener.references.iter().any(|anchor| anchor.key == publisher_key));
        assert!(listener.markers.iter().any(|anchor| anchor.key == publisher_key));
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
