# MyBatis Assistant for OpenIDEA

用 Rust 实现的 OpenIDEA 插件，当前版本 **0.1.0**（已发布）。独立于原 IDEA 插件；插件逻辑、工具面板和文本引擎均为 Rust，编译为 `wasm32-wasip2` 组件，无 Java/JNI 或 JavaScript 运行依赖。

正式下载：[v0.1.0 Release](https://github.com/HarryJLS/mybatisplus-openidea/releases/tag/v0.1.0) · [ZIP 安装包（推荐）](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.zip) · [ZIP SHA256](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.zip.sha256) · [.oiplugin 格式](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.oiplugin)。

## 当前功能

- Java 顶层 Mapper 接口 ↔ XML namespace，接口方法 ↔ `select/insert/update/delete` 双向导航和鱼形行号槽图标。
- `<include refid>` ↔ SQL 片段；`resultMap` / resultMap `extends` ↔ 定义。支持静态跨 namespace 引用及逗号分隔的 resultMap 引用。
- 向宿主发布定义、引用、继承别名，供查找用法与重命名使用。namespace 的类名锚点保留包名前缀；重命名 Java 标识符依赖宿主 Java 语言服务并由宿主预览。
- MyBatis 日志转 SQL：选择日志片段或读取当前文件，在只读 SQL 标签页预览，支持中文、字符串转义、NULL、多组日志以及参数数量/线程歧义检查。
- CREATE TABLE DDL 解析：在只读 JSON 标签页显示表名、字段、SQL 类型、主键等结构，为后续 CRUD 生成提供数据模型。
- Rust 工具窗口：输入日志 / DDL，切换工具、读取当前选区 / 文件、转换和清空。转换失败会清除旧结果。

SQL 工具仅还原和展示文本，不执行 SQL。DDL 解析不是数据库连接或 SQL 语法完整校验。

## 兼容范围与限制

- 固定 OpenIDEA `v0.1.59` 的官方 Rust SDK，commit `a3e38ce19db4029b4548306f6d311660d5ba2e4c`；WIT API `1.22.0`，清单声明 `engines.openidea = "^1.22"`。这里的 API 版本与应用 `0.1.59` 版本不同。
- 文档索引需要可信项目及 `project.read`。工具读取选区 / 文件需要 `editor.read`。插件无需网络、进程、数据库或文件写入权限。
- Java 使用有界词法解析，支持顶层接口、方法、显式导入及同包的直接父接口。跳过注释、字符串、注解参数与方法体。**尚未支持**完整 Java 类型推断、嵌套接口、Unicode 转义标识符、通配符导入的继承解析、Kotlin 和 Spring 扫描。
- MyBatis XML 采用离线解析，允许常见 DOCTYPE 声明，但没有外部实体解析器。完整有效文档才发布索引；不完整文档会暂时移除对应关联，补全后由宿主重新索引。
- 动态 `${...}` refid 和实体编码的片段引用暂不发布静态关联。SQL 参数补全、映射诊断、CRUD/方法名 SQL 生成、动态 SQL/OGNL 求值、数据库执行与 iBATIS 尚未实现。
- 文档和工具输入限制为 2 MiB。索引发布遵守宿主条目限制；超限时不发布部分结果。索引图的项目规模限制由宿主管理。
- 查询和图标使用宿主增量索引，无补全时全项目扫描、轮询或外部常驻进程。

## 构建与安装

需要 Rust **1.95 或更高**和 Python **3.11 或更高**。初次构建需要下载 Cargo 依赖及 WASI 目标；SDK 已随源码固定。

```sh
python3 scripts/build.py --test
```

输出：

```text
dist/plugin.wasm
dist/dev.mybatis.assistant-0.1.0.oiplugin
dist/dev.mybatis.assistant-0.1.0.oiplugin.sha256
dist/dev.mybatis.assistant-0.1.0.zip
dist/dev.mybatis.assistant-0.1.0.zip.sha256
```

在 OpenIDEA 的 **设置 → 插件 → 齿轮菜单 → 从插件包文件安装**中直接选择 `dev.mybatis.assistant-0.1.0.zip`，无需解压。如果 `.oiplugin` 在文件选择器中无法选中，使用这个 ZIP 兼容包；两者是同一份 ZIP 容器，字节内容及 SHA256 相同，仅文件扩展名不同。

也可以解压安装包，再通过 **从磁盘安装插件** 选择包含 `plugin.toml` 的目录。两个菜单分别选择包文件和目录，不能混用。单独的 `plugin.wasm` 和 GitHub 的 Source code 压缩包不用于安装。

这是未签名的本地开发包；安装时宿主会显示权限与签名状态。源码更改后重新构建并重新安装 / 重载。

构建脚本验证清单引用、图标、组件结构、必要导出、接口签名与归档完整性；安装了官方 `openidea-plugin` CLI 时，还会自动运行官方 `check`。内置验证不替代完整宿主实例化、Java LSP 与 GUI 集成验证。

### GitHub Actions 打包

仓库：[HarryJLS/mybatisplus-openidea](https://github.com/HarryJLS/mybatisplus-openidea)。

推送到 `main`、打开 Pull Request 或在 Actions 中手动运行 **Build OpenIDEA plugin**，会执行格式检查、Clippy、43 项测试、Wasm release 构建和插件包校验。Rust 工具链固定为 1.95；流水线使用 OpenIDEA `v0.1.59` 官方 Linux 检查工具，下载时校验固定 SHA256，对插件目录和安装包执行官方 `check`。

在[流水线页面](https://github.com/HarryJLS/mybatisplus-openidea/actions/workflows/build-plugin.yml)打开成功的运行，下载 **mybatis-assistant-openidea** artifact。解压外层 artifact 后可获得 `.zip` / `.oiplugin` 安装包、对应的 `.sha256` 文件和 `plugin.wasm`；产物保存 90 天。安装时选择内层 `dev.mybatis.assistant-0.1.0.zip` 文件。

该流程生成未签名的开发安装包，不自动发布 GitHub Release。官方包检查验证宿主接口兼容性，GUI、Java LSP 和实际数据库仍需单独验证。

### 示例验证

打开 `examples/demo` 为项目：

1. 在 `UserMapper.java` 的接口、`findById` 和 `deleteById` 上使用行号槽图标 / 跳转到声明，检查 XML 目标。
2. 在 XML namespace 的 `UserMapper` 和两个语句 id 上检查反向导航；在 `columns`、`user` 引用处检查片段和 resultMap 导航。
3. 选择 `mybatis.log` 的两行，执行“ MyBatis：日志转 SQL ”，结果应含 `id = 7` 和 `name = 'O''Reilly'`，源文件不变。
4. 打开 `schema.sql`，执行“ MyBatis：解析 CREATE TABLE DDL ”，检查 `users`、主键 `id` 和 `name`。
5. 打开 MyBatis Assistant 工具窗口粘贴相同输入，检查转换、清空及错误反馈。

## 项目结构

```text
crates/mybatis-core/       平台无关的 Java/XML 模型、UTF-16 位置转换、DDL/日志引擎
crates/openidea-plugin/    文档索引、命令与 Rust 工具视图
crates/plugin-check/       构建时 Wasm/WIT 检查工具
vendor/openidea-plugin/    固定的官方 SDK 源码与 WIT
resources/icons/          自绘鱼形图标
examples/demo/            导航和文本工具示例
scripts/build.py          构建、校验、打包
plugin.toml               插件声明
```

原 IDEA 插件保持独立。DDL/日志算法来自原插件的 Rust 引擎，已移除 JNI；其他导航与适配代码为本项目实现。来源及许可证见 `NOTICE` 与 `vendor/openidea-plugin/UPSTREAM.md`。

## 版本记录

### 0.1.0 — Rust 首版

- **源码首版日期：2026-12-09；更新日期：2026-12-10；提交日期：2026-12-10。** 首次 Git 导入为当前源码快照，不伪造此前的独立提交。
- 已实现：Mapper/XML 导航和图标、SQL 片段/resultMap 关联、直接继承别名、日志转 SQL、DDL 结构解析、Rust 工具窗口与 Wasm 插件打包。
- 2026-12-10：增加固定 Rust 工具链及 GitHub Actions 自动/手动打包，上传安装包、Wasm 和 SHA256；流水线额外执行固定版本官方 OpenIDEA `check`。本次先保留已有本地测试记录，流水线的实际结果以对应 Actions 运行记录为准。
- 2026-12-10：发布 `v0.1.0` Release，安装包直接来自成功的 [Actions 48344251223](https://github.com/HarryJLS/mybatisplus-openidea/actions/runs/48344251223)，标签指向已验证源码 `6aa98b2d56ad5f20f90583de8752b8972da6ae1c`。Linux 上的 43 项测试、Wasm 构建及官方插件目录/归档检查均通过；Release 附安装包、SHA256 和 Wasm 组件，发布后补充 README 下载入口。
- 2026-12-10：针对用户在包文件选择器中无法选中 `.oiplugin` 的情况，补发字节一致的 `.zip` 兼容安装包；构建脚本与流水线同时生成、校验、上传两种后缀及对应 SHA256，并明确包文件和目录的安装入口。插件功能和版本保持 0.1.0；本次提交日期：2026-12-10。
- 兼容限制：OpenIDEA 插件 API 1.22；Java 顶层接口和 MyBatis 3 XML 的基础支持，完整类型分析、参数补全和动态 SQL 预览未实现。
- 验证范围：31 项核心测试、10 项 SDK MockHost / 导航测试及 2 项组件校验回归测试通过；Rust 格式与 Clippy 检查、WASI release 构建、组件/WIT 接口及归档校验通过。完整 OpenIDEA GUI、Java LSP、真实数据库和跨操作系统安装尚未验证；本机未安装官方 `openidea-plugin` CLI，未运行其完整宿主检查。
