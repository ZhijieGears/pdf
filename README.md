# pdf

- 契约：[`contract/openapi.yaml`](contract/openapi.yaml)（文字抽取的结果用 gearkit 的文档结构片段 `contract/docstruct.yaml`）；清单：[`gear.yaml`](gear.yaml)。改了契约后跑 `go generate ./gen/...`，再 `go mod tidy`。
- PDF 的读写、解密与对象模型用 [pdfcpu](https://github.com/pdfcpu/pdfcpu) v0.16.4（Apache-2.0）；文字与图片位置的内容流解释器、字体映射、结构读取、消毒与清除隐藏信息是自己写的，建在它的对象模型上。每次读写都传 Gear 自己的配置（`ops.Config`：不碰配置目录、宽松校验、限额），写出时保留文档原有的信息字典（pdfcpu 默认每次写都改 Producer 与日期），没有信息字典时写一个空的，所以输出里没有写出的时间。字形名到 Unicode 用 Adobe Glyph List（`ops/glyphlist.txt`，BSD-3-Clause，按名字排好序、嵌进程序、二分查找，启动时不建表）。
- 各语言的实现都要通过的用例：`tests/cases/<操作>.json`，由 `tests/make`（Go 程序，`go run ./tests/make tests`）生成，测试重新生成并逐字节核对：每个 PDF 都在生成器里一个对象一个对象写出来（`tests/make/pdfw.go`，含 RC4 128 的加密），期望值照写进去的内容与契约的规则手算（Helvetica 的宽度取 Adobe 的 AFM），不来自任何 PDF 库，所以每个用例的 `source` 是 `reference`。每个用例是一批里的一项：`params` 是整批共用的参数，`gear_test.go` 的 `batch` 写明哪几个字段组成请求里的一项，`note` 说明这个用例测什么；`batch` 的字段为空时，用例的 `request` 是整个请求。框的数值带 `tolerance`（相对 1e-5：坐标按 0.001 pt 舍入，落在舍入边界上的值算法次序不同时可能舍向另一边）。
- 写出文件的操作（页面操作、加密、解密、盖章、消毒、清除隐藏信息），用例里每个输出的文件写成它装的东西：每页显示的宽、高、旋转与文字（`extractText` 的各行用换行接起来），有图片的页加上图片的框，再加上不空的书签、链接、附件、表单域、元数据与加密信息（`gear_test.go` 的 `describe`，用本 Gear 的读取操作读回）；加密的输出用参数里的口令打开。图片抽取给的 PNG 按解出的像素比（`png_rgba`），因为 PNG 的字节随编码器变。
- 和别的实现的差分核对：PDFium（[go-pdfium](https://github.com/klippa-app/go-pdfium) v1.21.6 内嵌的 WASM 构建，在 wazero 里跑）读文字用例的输入（文字去掉空白后逐页比）、结构用例的页数与显示的页面大小、直接画在页上的图片的框，并打开每个写出的文件比页数、大小与文字（`bench/compare/pdfium_test.go`，CI 里随 `bench/` 的测试跑）。它答得不同的只有两例：没有任何映射的字形，PDFium 猜一个字符，契约给 U+FFFD 并计为未映射。
- 安全输入：页数、文件大小与每个流解码后的大小有限额（`file_bytes`、`decoded_bytes`、`pages`，由 gear.yaml 的 `config` 的 `limits` 改）；内容流的运算次数、表单 XObject 的嵌套与循环、CMap 的条目数都有上限；读不了的文件报成文件的问题，不是请求的错误。
- 加密的文件：改动它的操作（页面操作、加密、解密、盖章、消毒、清除隐藏信息）要所有者口令，或者文件的权限允许改动（table 22 的第 4 位，修订 3 起的第 11 位），否则问题是 `permissions`；提取内容的操作（文字、图片）在文件禁止提取（第 5 位）又没有给所有者口令时，问题是 `extraction_denied`，请求带 `ignore_permissions: true` 时照样提取，由调用方对合规负责；别的读取操作只要能打开。
- Go：`github.com/ZhijieGears/pdf`；`pdf.New(数据目录, 配置)` 实现生成的 `gen.Handler`，launchpad 在进程内直接调，远程调用用 `gen.Client`，签名相同。操作的错误响应引用契约里的 `#/components/responses/Problem`，`Gear.NewError` 用 `gearkit.ProblemFor` 填它。
- 单独运行：`gear-pdf serve --socket PATH` 或 `--port N`，配置用 `--config FILE`；`/healthz`、`/manifest` 与 `Gear-Timeout` 头来自 [gearkit](https://github.com/ZhijieGears/gearkit)。
- 没有加载单位：每个操作只用请求里的文件。pdfcpu 与它的依赖在初始化时分配约 400 KiB（核心字体的度量、SASLprep 表等），逐个写在 `init-allocations.txt`。

## 操作

| 操作 | 路径 | 做什么 |
| --- | --- | --- |
| `readStructure` | `/structure` | 页面框、旋转与页码标签，元数据，书签，链接，附件（可带内容），表单域，加密方式与权限位 |
| `extractText` | `/text` | 文字与坐标（文档结构、行、可选的词），每个字体怎样映射到 Unicode，每页的文本层信号（`text`、`none`、`invisible`、`garbled`） |
| `extractImages` | `/images` | 画在页上的图片与它们的框，JPEG 与 JPEG 2000 原样，别的成 PNG 或 TIFF |
| `editPages` | `/pages` | 按页的清单写出一个或几个文档：合并、拆分、旋转、裁剪、插空白页、删页、重排 |
| `stamp` | `/stamp` | 文字与图片的印记，页眉页脚的页码，骑缝章 |
| `encrypt` | `/encrypt` | AES-256 或 AES-128 加密，带用户口令、所有者口令与权限 |
| `decrypt` | `/decrypt` | 解除加密 |
| `sanitize` | `/sanitize` | 去掉脚本、外部动作与内嵌文件，按类计数 |
| `removeHidden` | `/remove-hidden` | 去掉元数据、隐藏图层、不可见文字（要求时）、批注与缩略图，按类计数 |

功能目录分给这个 Gear 的功能：

- 文本与坐标提取：字体映射、乱码检测、每页“文本层可不可信”的信号
- 结构读取：书签、链接、附件、元数据、表单域
- 页面操作：合并、拆分、旋转、裁剪、插页、删页、重排
- 可见水印、页眉页脚、骑缝章位置加盖
- 压缩与优化：图片降采样、字体去重、线性化
- 表单填写与扁平化
- 注释读取与写入
- 有文字层的表格提取（按坐标重建）
- 内嵌图片提取
- 页面渲染成图片：预览、缩略
- 写入不可见文字层（扫描件转可检索 PDF 的最后一步）
- 加密、解密，权限位读取
- 损坏文件修复
- PDF/A 合规检查
- 两版 PDF 的版式比对：渲染后按区域比
- PDF 表单生成
- PDF/A 输出、带标签的无障碍 PDF、大字版
- PDF 消毒：剥离脚本、外链、内嵌文件
- PDF 清除隐藏信息：元数据、隐藏文字与图层

每个功能做到了哪一步、依据哪些标准与法规、五类候选找到了什么、比过哪些、选了哪个：[`candidates.yaml`](candidates.yaml)（写法见 devkit 的 README）。

## 候选与选择

这一轮的八个部分都选了 Go 的实现：页面操作、盖章与加密解密直接用 pdfcpu，文字抽取、结构读取、图片抽取、消毒与清除隐藏信息是建在 pdfcpu 对象模型上的自己的实现。每个部分通过适配的候选只有一个（别的候选要另起 Python、Node、JVM 服务，或经 WASM、cgo 带进来，或许可不能用，或缺契约要的结果），所以没有计时（适配已定，不测）；PDFium 是差分参照。每个候选没选的理由与五类找到的候选见 [`candidates.yaml`](candidates.yaml)。

自己的实现跟随的上游：ISO 32000-1:2008 与 ISO 32000-2:2020，Adobe Glyph List 2.0 与它的规范，CMap 规范（Adobe Technical Note #5014）；每季度看一次 pdfcpu 的新版本（修了读写的缺陷或安全问题就升）、AGL 有没有改动，并用 PDFium 的新版本（go-pdfium 升级时）重新跑差分核对。

还没有做的功能记在本仓库的 issue 里。

用 devkit 的 `gearbench` 量（用法与 `bench/` 的约定见 devkit 的 README），原始输出在 `bench/results/`。这一轮没有要计时的部分，只量加载（`gearbench -load`）。

## 版本

Go 1.27.4。

## 许可证

Apache-2.0。
