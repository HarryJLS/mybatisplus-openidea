use crate::MyBatisPlugin;
use mybatis_core::{
    MAX_DOCUMENT_BYTES,
    text_engine::{logs_to_sql, parse_ddl},
};
use openidea_plugin::views::{Body, Button, Field, FieldValue, View, ViewEvent, Viewport, Views};
use openidea_plugin::{ContentTab, Error, Invocation, host};

#[derive(Default)]
pub struct ToolState {
    input: String,
    output: String,
    mode: String,
    status: String,
}

fn convert(mode: &str, input: &str) -> Result<String, Error> {
    if input.len() > MAX_DOCUMENT_BYTES {
        return Err(Error::Invalid("输入超过 2 MiB".into()));
    }
    if input.trim().is_empty() {
        return Err(Error::Invalid("请先输入日志或 DDL".into()));
    }
    match mode {
        "DDL 解析" => parse_ddl(input)
            .map_err(Error::Invalid)
            .and_then(|t| serde_json::to_string_pretty(&t).map_err(|e| Error::Failed(e.to_string()))),
        "日志转 SQL" => logs_to_sql(input).map_err(Error::Invalid),
        _ => Err(Error::Invalid("未知工具类型".into())),
    }
}

fn editor_input(ctx: &Invocation) -> Result<String, Error> {
    let editor = ctx.editor().ok_or("请先打开包含日志或 DDL 的文件")?;
    let doc = editor.document()?;
    let selections = editor.selections()?;
    let selected = selections
        .iter()
        .filter(|r| r.start != r.end)
        .map(|r| doc.text_in(*r).ok_or_else(|| Error::Invalid("选区已失效".into())))
        .collect::<Result<Vec<_>, _>>()?;
    let input = if selected.is_empty() { doc.text } else { selected.join("\n") };
    if input.len() > MAX_DOCUMENT_BYTES {
        return Err(Error::Invalid("输入超过 2 MiB，请选择较小片段".into()));
    }
    Ok(input)
}

impl ToolState {
    fn selected_mode(&self) -> &str {
        if self.mode.is_empty() { "日志转 SQL" } else { &self.mode }
    }

    pub fn run(&mut self, id: &str, ctx: &Invocation, arg: Option<&str>) -> Result<Option<String>, Error> {
        let mode = match id {
            "logs-to-sql" => "日志转 SQL",
            "parse-ddl" => "DDL 解析",
            _ => return Err(Error::NotFound(id.into())),
        };
        let input = match arg {
            Some(text) => text.to_owned(),
            None => editor_input(ctx)?,
        };
        let output = convert(mode, &input)?;
        host::open_content_tab(&ContentTab {
            key: format!("{id}:{}", ctx.editor().map(|e| e.path()).unwrap_or_default()),
            title: format!("MyBatis：{mode}"),
            language: Some(if id == "parse-ddl" { "json" } else { "sql" }.into()),
            content: output.clone(),
            read_only: true,
            ..Default::default()
        })?;
        self.input = input;
        self.output = output.clone();
        self.mode = mode.into();
        self.status = "转换成功；结果仅用于预览".into();
        host::refresh_view("tools");
        Ok(Some(output))
    }
}

impl Views for MyBatisPlugin {
    fn render(&mut self, view: &str, _: Option<Viewport>, _: &Invocation) -> Result<View, Error> {
        if view != "tools" {
            return Err(Error::NotFound(view.into()));
        }
        Ok(View::new(Body::Form(vec![
            Field::new(
                "mode",
                "工具",
                FieldValue::Choice(vec!["日志转 SQL".into(), "DDL 解析".into()], self.tools.selected_mode().into()),
            ),
            Field::new("input", "日志 / CREATE TABLE DDL", FieldValue::Multiline(self.tools.input.clone())),
            Field::new("output", "结果", FieldValue::readonly_text(&self.tools.output, true)),
        ]))
        .button(Button::new("load-editor", "读取当前选区 / 文件").icon("file"))
        .button(Button::new("convert", "转换").icon("run"))
        .button(Button::new("clear", "清空").icon("remove"))
        .status(if self.tools.status.is_empty() {
            "日志还原与 DDL 解析在插件内运行"
        } else {
            &self.tools.status
        }))
    }

    fn handle(&mut self, view: &str, event: ViewEvent, ctx: &Invocation) -> Result<(), Error> {
        if view != "tools" {
            return Err(Error::NotFound(view.into()));
        }
        match event {
            ViewEvent::Field(key, value) => match (key.as_str(), value) {
                ("input", text) => {
                    if text.len() > MAX_DOCUMENT_BYTES {
                        return Err(Error::Invalid("输入超过 2 MiB".into()));
                    }
                    self.tools.input = text;
                    self.tools.output.clear();
                    self.tools.status.clear();
                }
                ("mode", mode) => {
                    self.tools.mode = mode;
                    self.tools.output.clear();
                    self.tools.status.clear();
                }
                _ => return Ok(()),
            },
            ViewEvent::Button(button) => match button.as_str() {
                "load-editor" => {
                    self.tools.input = editor_input(ctx)?;
                    self.tools.output.clear();
                    self.tools.status.clear();
                }
                "clear" => self.tools = ToolState::default(),
                "convert" => match convert(self.tools.selected_mode(), &self.tools.input) {
                    Ok(output) => {
                        self.tools.output = output;
                        self.tools.status = "转换成功；结果仅用于预览".into();
                    }
                    Err(error) => {
                        self.tools.output.clear();
                        self.tools.status = format!("转换失败：{error}");
                        host::refresh_view(view);
                        return Err(error);
                    }
                },
                _ => return Ok(()),
            },
            _ => return Ok(()),
        }
        host::refresh_view(view);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openidea_plugin::Plugin;
    use openidea_plugin::mock::MockHost;

    #[test]
    fn log_command_reads_selection_and_leaves_source_unchanged() {
        let host = MockHost::install().with_capabilities(&["editor.read"]);
        let source = "ignored\nPreparing: select ?\nParameters: 7(Long)\nignored";
        host.open_editor("/project/app.log", "text", source, &[(1, 0, 2, 19)]);
        let output = MyBatisPlugin::default().run_command("logs-to-sql", &host.invocation(), None).unwrap();
        assert_eq!(output.as_deref(), Some("select 7;"));
        assert_eq!(host.editor_text(), source);
        assert_eq!(host.refreshed_views(), ["tools"]);
    }

    #[test]
    fn ddl_command_returns_structured_schema_without_java_or_process() {
        let host = MockHost::install().with_capabilities(&[]);
        let result = MyBatisPlugin::default()
            .run_command(
                "parse-ddl",
                &host.invocation(),
                Some("create table users (id bigint primary key, name varchar(20))"),
            )
            .unwrap()
            .unwrap();
        let schema: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(schema["name"], "users");
        assert_eq!(schema["columns"][0]["primaryKey"], true);
    }

    #[test]
    fn malformed_logs_and_missing_permission_fail_cleanly() {
        let host = MockHost::install().with_capabilities(&[]);
        host.open_editor("/p/a.log", "text", "Preparing: select ?\nParameters: 1(Integer)", &[]);
        let mut plugin = MyBatisPlugin::default();
        assert_eq!(
            plugin.run_command("logs-to-sql", &host.invocation(), None).unwrap_err(),
            Error::Denied("editor.read".into())
        );
        assert!(
            plugin
                .run_command("logs-to-sql", &host.invocation(), Some("Preparing: select ?, ?\nParameters: 1(Integer)"))
                .is_err()
        );
        assert!(plugin.tools.output.is_empty());
    }

    #[test]
    fn form_conversion_clears_previous_result_on_error() {
        let host = MockHost::install();
        let mut plugin = MyBatisPlugin::default();
        plugin
            .handle(
                "tools",
                ViewEvent::Field("input".into(), "Preparing: select 1\nParameters:".into()),
                &host.invocation(),
            )
            .unwrap();
        plugin.handle("tools", ViewEvent::Button("convert".into()), &host.invocation()).unwrap();
        assert_eq!(plugin.tools.output, "select 1;");
        plugin.handle("tools", ViewEvent::Field("input".into(), "bad".into()), &host.invocation()).unwrap();
        assert!(plugin.handle("tools", ViewEvent::Button("convert".into()), &host.invocation()).is_err());
        assert!(plugin.tools.output.is_empty());
    }
}
