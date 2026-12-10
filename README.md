# MyBatis Assistant for OpenIDEA

用 Rust 实现的 OpenIDEA 插件，当前开发版本 **0.1.4**（未提交）；最新发布版本为 **0.1.0**。独立于原 IDEA 插件；插件逻辑、工具面板和文本引擎均为 Rust，编译为 `wasm32-wasip2` 组件，无 Java/JNI 或 JavaScript 运行依赖。

最新正式下载：[v0.1.0 Release](https://github.com/HarryJLS/mybatisplus-openidea/releases/tag/v0.1.0) · [ZIP 安装包（推荐）](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.zip) · [ZIP SHA256](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.zip.sha256) · [.oiplugin 格式](https://github.com/HarryJLS/mybatisplus-openidea/releases/download/v0.1.0/dev.mybatis.assistant-0.1.0.oiplugin)。

## 当前功能

- Java 顶层 Mapper 接口 ↔ XML namespace，接口方法 ↔ `select/insert/update/delete` 双向导航和鱼形行号槽图标。
- iBATIS 2 `<sqlMap namespace="...">` ↔ 直接继承 `SqlMapClientDaoSupport` 的 DAO 实现方法；静态 `namespace.id` 调用与 `<select/insert/update/delete/statement/procedure>` 双向导航，行号槽图标显示在实际调用行。
- Mapper XML 使用红色鱼形文件图标，Java Mapper / iBATIS DAO 实现使用蓝色鱼形文件图标；常见命名同步到项目树和编辑器标签，内容索引按实际 XML 根元素与 DAO 调用动态切换项目树图标。插件和工具窗口图标也使用蓝色鱼形图标。
- Spring 事件发布点 ↔ 监听方法：`publishEvent(new XxxEvent(...))` 与 `@EventListener` / `@TransactionalEventListener` 的首个事件参数双向导航，并在发布点和监听方法显示事件图标。
- `<include refid>` ↔ SQL 片段；`resultMap` / resultMap `extends` ↔ 定义。支持静态跨 namespace 引用及逗号分隔的 resultMap 引用。
- 向宿主发布定义、引用、继承别名，供查找用法与重命名使用。namespace 的类名锚点保留包名前缀；重命名 Java 标识符依赖宿主 Java 语言服务并由宿主预览。
- MyBatis 日志转 SQL：选择日志片段或读取当前文件，在只读 SQL 标签页预览，支持中文、字符串转义、NULL、多组日志以及参数数量/线程歧义检查。
- CREATE TABLE DDL 解析：在只读 JSON 标签页显示表名、字段、SQL 类型、主键等结构，为后续 CRUD 生成提供数据模型。
- Rust 工具窗口：输入日志 / DDL，切换工具、读取当前选区 / 文件、转换和清空。转换失败会清除旧结果。

SQL 工具仅还原和展示文本，不执行 SQL。DDL 解析不是数据库连接或 SQL 语法完整校验。

## 兼容范围与限制

- 固定 OpenIDEA `v0.1.59` 的官方 Rust SDK，commit `a3e38ce19db4029b4548306f6d311660d5ba2e4c`；WIT API `1.22.0`，清单声明 `engines.openidea = "^1.22"`。这里的 API 版本与应用 `0.1.59` 版本不同。
- 文档索引需要可信项目及 `project.read`。工具读取选区 / 文件需要 `editor.read`。插件无需网络、进程、数据库或文件写入权限。
- Java 使用有界词法解析。Mapper 接口支持顶层接口、方法、显式导入及同包的直接父接口；iBATIS 支持直接继承 `SqlMapClientDaoSupport` 的顶层类，并扫描方法体中的静态 statement id。**尚未支持**完整 Java 类型推断、嵌套接口、Unicode 转义标识符、通配符导入的继承解析、Kotlin 和 Spring 扫描。
- iBATIS statement id 仅支持字符串字面量 `namespace.id`，要求配置启用 statement namespace；变量、拼接/转义字符串、父类间接继承 `SqlMapClientDaoSupport` 和 `useStatementNamespaces=false` 暂不建立关联。
- MyBatis / iBATIS XML 采用离线解析，允许常见 DOCTYPE 声明，但没有外部实体解析器。完整有效文档才发布索引；不完整文档会暂时移除对应关联，补全后由宿主重新索引。
- 动态 `${...}` refid 和实体编码的片段引用暂不发布静态关联。SQL 参数补全、映射诊断、CRUD/方法名 SQL 生成、动态 SQL/OGNL 求值及数据库执行尚未实现。
- Spring 事件仅关联静态 `publishEvent(new EventType(...))` 写法；事件对象变量、工厂方法、运行时多态和 `@EventListener(classes = ...)` 暂不建立关联。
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
dist/dev.mybatis.assistant-0.1.4.oiplugin
dist/dev.mybatis.assistant-0.1.4.oiplugin.sha256
dist/dev.mybatis.assistant-0.1.4.zip
dist/dev.mybatis.assistant-0.1.4.zip.sha256
```

在 OpenIDEA 的 **设置 → 插件 → 齿轮菜单 → 从插件包文件安装**中直接选择 `dev.mybatis.assistant-0.1.4.zip`，无需解压。如果 `.oiplugin` 在文件选择器中无法选中，使用这个 ZIP 兼容包；两者是同一份 ZIP 容器，字节内容及 SHA256 相同，仅文件扩展名不同。

也可以解压安装包，再通过 **从磁盘安装插件** 选择包含 `plugin.toml` 的目录。两个菜单分别选择包文件和目录，不能混用。单独的 `plugin.wasm` 和 GitHub 的 Source code 压缩包不用于安装。

这是未签名的本地开发包；安装时宿主会显示权限与签名状态。源码更改后重新构建并重新安装 / 重载。

构建脚本验证清单引用、图标、组件结构、必要导出、接口签名与归档完整性；安装了官方 `openidea-plugin` CLI 时，还会自动运行官方 `check`。内置验证不替代完整宿主实例化、Java LSP 与 GUI 集成验证。

### GitHub Actions 打包

仓库：[HarryJLS/mybatisplus-openidea](https://github.com/HarryJLS/mybatisplus-openidea)。

推送到 `main`、打开 Pull Request 或在 Actions 中手动运行 **Build OpenIDEA plugin**，会执行格式检查、Clippy、50 项测试、Wasm release 构建和插件包校验。Rust 工具链固定为 1.95；流水线使用 OpenIDEA `v0.1.59` 官方 Linux 检查工具，下载时校验固定 SHA256，对插件目录和安装包执行官方 `check`。

在[流水线页面](https://github.com/HarryJLS/mybatisplus-openidea/actions/workflows/build-plugin.yml)打开成功的运行，下载 **mybatis-assistant-openidea** artifact。解压外层 artifact 后可获得 `.zip` / `.oiplugin` 安装包、对应的 `.sha256` 文件和 `plugin.wasm`；产物保存 90 天。安装时选择内层 `dev.mybatis.assistant-0.1.4.zip` 文件。

该流程生成未签名的开发安装包，不自动发布 GitHub Release。官方包检查验证宿主接口兼容性，GUI、Java LSP 和实际数据库仍需单独验证。

### 示例验证

打开 `examples/demo` 为项目：

1. 在 `UserMapper.java` 的接口、`findById` 和 `deleteById` 上使用行号槽图标 / 跳转到声明，检查 XML 目标。
2. 在 XML namespace 的 `UserMapper` 和两个语句 id 上检查反向导航；在 `columns`、`user` 引用处检查片段和 resultMap 导航。
3. 选择 `mybatis.log` 的两行，执行“ MyBatis：日志转 SQL ”，结果应含 `id = 7` 和 `name = 'O''Reilly'`，源文件不变。
4. 打开 `schema.sql`，执行“ MyBatis：解析 CREATE TABLE DDL ”，检查 `users`、主键 `id` 和 `name`。
5. 打开 MyBatis Assistant 工具窗口粘贴相同输入，检查转换、清空及错误反馈。

iBATIS 2 工程可按以下方式验证：

1. 打开直接继承 `SqlMapClientDaoSupport` 的 DAO 实现类，在调用 `getSqlMapClientTemplate().insert("Namespace.id", ...)` 等语句所在行检查行号槽图标，跳转应定位到对应 `<sqlMap>` 语句 id。
2. 在 `<sqlMap namespace="Namespace">` 下的 `<select/insert/update/delete>` id 上反向导航，检查是否能回到 DAO 调用方法；字符串内的 id 也应可单独跳转。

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

### 0.1.4 — Spring 事件导航

- **更新日期：2026-12-10；提交状态：未提交。** 新增 Spring `ApplicationEventPublisher.publishEvent(new XxxEvent(...))` 与 `@EventListener` / `@TransactionalEventListener` 方法的双向行号槽导航，发布点和监听方法使用事件铃铛图标。
- 支持显式 import、同包事件类型、注解参数和 `final` 参数；监听方法参数上的事件类型也可点击跳回发布点。事件发布对象需为直接 `new` 表达式，动态变量、工厂和多态暂不推断。
- 验证范围：35 项核心测试、13 项 SDK MockHost / 导航测试及 2 项组件校验回归测试通过；离线扫描 `za-castle-archer-ops-ms`，实际匹配 5 个发布点和 4 个监听方法，其中 `RatingCompletedEvent`、`MerchantRatingNotifyEvent` 均准确关联。

### 0.1.3 — Mapper 文件与插件图标

- **更新日期：2026-12-10；提交状态：未提交。** 新增 OpenIDEA `fileIcons`：Mapper XML 使用红鱼，Java Mapper / iBATIS DAO 实现使用蓝鱼；项目树按文档索引动态切换，常见 Mapper / sqlmap 文件名同步到编辑器标签。
- 行号槽拆分为目标类型图标：Java 侧跳转到 XML 时使用红鱼，XML 侧跳转到 Java 时使用蓝鱼；插件列表和工具窗口图标同步切换为蓝色鱼形图标。

### 0.1.2 — iBATIS 图标位置修正

- **更新日期：2026-12-10；提交状态：未提交。** 修正 iBATIS 行号槽图标锚点：图标从 DAO 方法声明行移动到实际 `SqlMapClientTemplate` / `SqlMapExecutor` 调用语句中的 `namespace.id` 字符串行。
- 方法声明仍保留反向导航定义，因此从 XML statement id 返回时仍能定位到对应 DAO 方法；Java 调用字符串仍可单独跳转到 XML 定义。

### 0.1.1 — iBATIS 2 导航

- **更新日期：2026-12-10；提交状态：未提交。** 新增 iBATIS 2 `<sqlMap>` 解析，以及直接继承 `SqlMapClientDaoSupport` 的 DAO 实现中静态 `namespace.id` 调用与语句定义的双向导航、行号槽图标和字符串 id 跳转。
- 支持 `<select>`、`<insert>`、`<update>`、`<delete>`、`<statement>`、`<procedure>`、SQL 片段和 resultMap 的基础 XML 关联；动态 statement id、变量间接引用及 `useStatementNamespaces=false` 不在本次范围内。
- 验证范围：34 项核心测试、11 项 SDK MockHost / 导航测试及 2 项组件校验回归测试通过；离线扫描 `za-castle-archer-ms` 的 620 个 Java 文件与 51 个 sqlMap，解析 543 个 iBATIS 调用和 510 个 statement 定义，目标 `CrmContactPerson.insert` 的 DAO 调用与 XML 定义均成功匹配。完整 OpenIDEA GUI / Java LSP 交互仍需重新安装插件后人工验证。

### 0.1.0 — Rust 首版

- **源码首版日期：2026-12-09；更新日期：2026-12-10；提交日期：2026-12-10。** 首次 Git 导入为当前源码快照，不伪造此前的独立提交。
- 已实现：Mapper/XML 导航和图标、SQL 片段/resultMap 关联、直接继承别名、日志转 SQL、DDL 结构解析、Rust 工具窗口与 Wasm 插件打包。
- 2026-12-10：增加固定 Rust 工具链及 GitHub Actions 自动/手动打包，上传安装包、Wasm 和 SHA256；流水线额外执行固定版本官方 OpenIDEA `check`。本次先保留已有本地测试记录，流水线的实际结果以对应 Actions 运行记录为准。
- 2026-12-10：发布 `v0.1.0` Release，安装包直接来自成功的 [Actions 48344251223](https://github.com/HarryJLS/mybatisplus-openidea/actions/runs/48344251223)，标签指向已验证源码 `6aa98b2d56ad5f20f90583de8752b8972da6ae1c`。Linux 上的 43 项测试、Wasm 构建及官方插件目录/归档检查均通过；Release 附安装包、SHA256 和 Wasm 组件，发布后补充 README 下载入口。
- 2026-12-10：针对用户在包文件选择器中无法选中 `.oiplugin` 的情况，补发字节一致的 `.zip` 兼容安装包；构建脚本与流水线同时生成、校验、上传两种后缀及对应 SHA256，并明确包文件和目录的安装入口。插件功能和版本保持 0.1.0；本次提交日期：2026-12-10。
- 兼容限制：OpenIDEA 插件 API 1.22；Java 顶层接口和 MyBatis 3 XML 的基础支持，完整类型分析、参数补全和动态 SQL 预览未实现。
- 验证范围：31 项核心测试、10 项 SDK MockHost / 导航测试及 2 项组件校验回归测试通过；Rust 格式与 Clippy 检查、WASI release 构建、组件/WIT 接口及归档校验通过。完整 OpenIDEA GUI、Java LSP、真实数据库和跨操作系统安装尚未验证；本机未安装官方 `openidea-plugin` CLI，未运行其完整宿主检查。
