# GUI 自动化接口（本机 IPC）

> 代码路径：`kk_novel_ai/docs/automation.md`
> 作用：让脚本 / Agent 在 GUI 运行时读取界面状态、切换页面、点击按钮、填写输入框。
> 传输：本机回环 TCP + NDJSON，复用 [`ipc/mod.rs`](../src-tauri/src/ipc/mod.rs)；服务端只在 GUI 启动时监听，退出即删 `ipc.json`。

## 1. 安全边界

- 只监听 `127.0.0.1:随机端口`，每次启动生成随机 `token`，写入 `%APPDATA%/kk_novel_ai/ipc.json`。
- 请求必须带 `ipc.json` 里的 `token`，否则返回“IPC token 无效”。
- 能拿到 token 的同用户进程本来就能调用 CLI / 读写应用数据；自动化接口不额外扩大攻击面，但**可以代你点击、触发模型调用**，脚本请自行确认目标。
- 需要临时关闭时，启动 GUI 前设置环境变量 `KK_NOVEL_AUTOMATION=0`（或 `off`）。

## 2. 协议

一条连接一条或多条 NDJSON；每个请求必须带 `id` 与 `token`。

```json
{"id":"1","token":"<ipc.json token>","cmd":"ui","op":"status"}
{"id":"2","token":"<token>","cmd":"ui","op":"snapshot"}
{"id":"3","token":"<token>","cmd":"ui","op":"navigate","args":{"nav":"plan"}}
{"id":"4","token":"<token>","cmd":"ui","op":"click","args":{"text":"设定"}}
{"id":"5","token":"<token>","cmd":"ui","op":"set","args":{"selector":"input[placeholder*=书名]","value":"新书名"}}
{"id":"6","token":"<token>","cmd":"ui","op":"press","args":{"key":"Enter"}}
```

响应：

```json
{"id":"1","ok":true,"result":{"nav":"editor","heading":"写作", ...}}
```

失败：`{"id":"1","ok":false,"error":"..."}`

## 3. 支持的操作

| `op` | `args` | 返回 |
|---|---|---|
| `status` | — | 当前页面 `nav`、标题、项目、章节、侧栏/标签页文案、是否有弹窗 |
| `snapshot` | — | `status` + 主区域文本 `bodyText` + 最多 320 个可见交互节点（文本、`rect`、CSS `selector`、disabled） |
| `navigate` | `{"nav":"plan"}` | 切换一级页面（`project/plan/editor/loreHub/more/...`，完整模式下的旧页面也有效） |
| `click` | `{"text":"设定"}` 或 `{"selector":"..."}` | 按可见文本精确/包含匹配点击，或按 CSS 选择器点击 |
| `set` | `{"selector":"...","value":"..."}` / `{"text":"...","value":"..."}` | 写 `input/textarea/select/contenteditable` 并派发 `input`/`change` |
| `press` | `{"key":"Enter"}` | 向目标或当前焦点派发 `keydown`/`keyup` |
| `text` | `{"selector":"..."}` | 读取元素文本（最多 8000 字） |
| `html` | `{"selector":"..."}` | 读取元素 `outerHTML`（最多 20000 字，排查白屏用） |
| `wait` | `{"ms":500}` | 等待（上限 5000ms） |
| `perf` | — | 最近 40 条前端性能标记（页面切换、索引加载、TOC 重建） |

说明：

- `status` / `snapshot` 额外返回 `errors`（最近 10 条前端错误），白屏时先看这里。
- `click` 用 `innerText / value / aria-label / title` 匹配，先全等再包含；同名按钮建议用 `snapshot` 里的 `selector`。
- `snapshot.nodes[].rect` 是视口坐标，可用于截图定位。
- 自动化命令 12 秒无响应会超时；前端未加载完时先 `wait` 再试。

## 4. 命令行用法

仓库自带轻量客户端 [`scripts/gui_automation.py`](../scripts/gui_automation.py)：

```powershell
python scripts/gui_automation.py status
python scripts/gui_automation.py snapshot
python scripts/gui_automation.py navigate nav=plan
python scripts/gui_automation.py click text=设定
python scripts/gui_automation.py click text=总谱
python scripts/gui_automation.py click text=按合同写本章
python scripts/gui_automation.py set selector=input value=新书名
```

也支持直接传 JSON（注意 PowerShell 要给双引号转义）：

```powershell
python scripts/gui_automation.py navigate '{\"nav\":\"plan\"}'
```

PowerShell 引号较麻烦时，也可以直接用 .NET `TcpClient` 发送一行 NDJSON；token 在 `%APPDATA%/kk_novel_ai/ipc.json`。

## 5. 已知限制

- 只做 DOM 级操作，不是系统级键鼠；不能操作文件选择框、系统菜单等原生窗口（`pick_file` 会弹原生对话框，无法通过本接口完成）。
- `press` 只派发 `keydown` / `keyup` 事件，**不会触发浏览器默认行为**（如 Enter 提交、Tab 切换焦点）；需要提交请优先用 `click` 点按钮。
- 没有像素截图；需要图像时用 `snapshot` 的文本与 `rect`，或另配桌面截图工具。
- 仅桌面端启动 IPC；移动端不可用。
- 前端页面若在 KeepAlive 中未挂载，`snapshot` 只看到当前页面。
