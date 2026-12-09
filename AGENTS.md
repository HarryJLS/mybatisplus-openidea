# MyBatis Assistant for OpenIDEA

这是独立 Rust / WASI 插件项目。原 IDEA 项目在 `../mybatisplus`，除非用户明确要求，不修改它。

- `mybatis-core` 只处理数据和文本，不依赖 OpenIDEA、JNI、JVM 或网络。
- `openidea-plugin` 负责 SDK 适配。编辑路径不扫描全项目、不启动进程；跨文件导航由宿主文档索引管理。
- `vendor/openidea-plugin` 固定官方 v0.1.59 / WIT 1.22.0。升级时同时更新来源记录、清单与校验工具；不随意修改上游代码。
- 范围用源文件字节偏移表示，交给宿主前转换成 UTF-16。重命名锚点仅覆盖名称，尤其不能把 XML namespace 的包名前缀一起替换。
- XML 不解析外部 DTD/实体。输入、token、XML 节点、索引输出均有上限；错误和超限不得发布部分关联或保留旧转换结果。
- SQL/DDL 工具只预览。后续代码生成先预览，不覆盖已有文件。动态 SQL/OGNL 未实现时不得声称完整兼容。
- 每次功能变更更新 README 版本记录，使用 Asia/Shanghai 的日期；尚未提交写“未提交”。同步清单和 Cargo 版本。
- 验证：`cargo fmt --all --check`、`cargo clippy --locked --workspace --all-targets -- -D warnings`、`python3 scripts/build.py --test`。完整宿主/Java LSP/GUI 未验证时如实说明。
