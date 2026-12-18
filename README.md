# pdf

- 契约：[`contract/openapi.yaml`](contract/openapi.yaml)（文字抽取的结果用 gearkit 的文档结构片段 `contract/docstruct.yaml`）；清单：[`gear.yaml`](gear.yaml)。改了契约后跑 `go generate ./gen/...`，再 `go mod tidy`。
- PDF 的读写、解密与对象模型用 [pdfcpu](https://github.com/pdfcpu/pdfcpu) v0.16.4（Apache-2.0）；文字与图片位置的内容流解释器、字体映射、结构读取、消毒与清除隐藏信息是自己写的，建在它的对象模型上。每次读写都传 Gear 自己的配置（`ops.Config`：不碰配置目录、宽松校验、限额），写出时保留文档原有的信息字典（pdfcpu 默认每次写都改 Producer 与日期），没有信息字典时写一个空的，所以输出里没有写出的时间。字形名到 Unicode 用 Adobe Glyph List（`ops/glyphlist.txt`，BSD-3-Clause，按名字排好序、嵌进程序、二分查找，启动时不建表）。
- 各语言的实现都要通过的用例：`tests/cases/<操作>.json`，由 `tests/make`（Go 程序，`go run ./tests/make tests`）生成，测试重新生成并逐字节核对：每个 PDF 都在生成器里一个对象一个对象写出来（`tests/make/pdfw.go`，含 RC4 128 的加密），期望值照写进去的内容与契约的规则手算（Helvetica 的宽度取 Adobe 的 AFM），不来自任何 PDF 库，所以每个用例的 `source` 是 `reference`。每个用例是一批里的一项：`params` 是整批共用的参数，`gear_test.go` 的 `batch` 写明哪几个字段组成请求里的一项，`note` 说明这个用例测什么；`batch` 的字段为空时，用例的 `request` 是整个请求。框的数值带 `tolerance`（相对 1e-5：坐标按 0.001 pt 舍入，落在舍入边界上的值算法次序不同时可能舍向另一边）。
- 写出文件的操作（页面操作、加密、解密、盖章、消毒、清除隐藏信息、注释、表单、文字层、修复、优化、PDF/A 转换、大字版），用例里每个输出的文件写成它装的东西：每页显示的宽、高、旋转与文字（`extractText` 的各行用换行接起来），有图片的页加上图片的框，再加上不空的书签、链接、附件、表单域、链接以外的注释、元数据与加密信息（`internal/describe`，用本 Gear 的读取操作读回；`gear_test.go` 与 `bench/compare` 共用）；加密的输出用参数里的口令打开。图片抽取给的 PNG 按解出的像素比（`png_rgba`），因为 PNG 的字节随编码器变；渲染给的 PNG 写成尺寸与墨迹框（均值低于 128 的像素的外框，`gear_test.go` 的 `inkBox`），任何渲染器在整点上画的矩形都落在同样的像素上。
- 和别的实现的差分核对：PDFium（[go-pdfium](https://github.com/klippa-app/go-pdfium) v1.21.6 内嵌的 WASM 构建，在 wazero 里跑）读文字用例的输入（文字去掉空白后逐页比）、结构用例的页数与显示的页面大小、直接画在页上的图片的框，打开每个写出的文件比页数、大小与文字，用自己的修复读修复用例的坏文件，按渲染用例的像素尺寸渲染、比墨迹框（`bench/compare/pdfium_test.go`，CI 里随 `bench/` 的测试跑）。它答得不同的：没有任何映射的字形 PDFium 猜一个字符（契约给 U+FFFD 并计为未映射）；没有 trailer 的坏文件 PDFium 打不开（修复按类型为 Catalog 的对象找回）；go-pdfium 按 dpi 渲染时把 792 点在 150 dpi 算成 1651 像素（浮点向上取整），尺寸按契约的 floor(点 × dpi / 72) 由用例守住。表格对照 pdfplumber 0.11.11 的输出（`tests/sources/pdfplumber-tables.json`，由同目录的脚本生成）。PDF/A 的检查与转换对照 veraPDF 1.30.4：用例的输入与 convertPdfA 写出的文件失败的规则（`tests/sources/verapdf-pdfa.json`，由 `go run ./tests/sources/verapdf <veraPDF>` 生成，`ops/pdfa_test.go` 比）。线性化的输出交给 qpdf 12.4.3 的 `--check` 与 `--check-linearization`（`tests/sources/qpdf-linearization.json`，由 `go run ./tests/sources/qpdf <qpdf>` 生成，按输出的 SHA-256 存，输出变了测试要求重跑）。文字、结构、表单、注释与表单生成另由 seehuhn go-pdf 的适配器（`bench/adapt/seehuhn`）跑同一批用例。
- 安全输入：页数、文件大小、每个流解码后的大小与渲染的像素有限额（`file_bytes`、`decoded_bytes`、`pages`、`pixels`，由 gear.yaml 的 `config` 的 `limits` 改）；内容流的运算次数、表单 XObject 的嵌套与循环、CMap 的条目数都有上限；读不了的文件报成文件的问题，不是请求的错误。
- 加密的文件：改动它的操作（页面操作、加密、解密、盖章、消毒、清除隐藏信息）要所有者口令，或者文件的权限允许改动（table 22 的第 4 位，修订 3 起的第 11 位），否则问题是 `permissions`；提取内容的操作（文字、图片）在文件禁止提取（第 5 位）又没有给所有者口令时，问题是 `extraction_denied`，请求带 `ignore_permissions: true` 时照样提取，由调用方对合规负责；别的读取操作只要能打开。
- Go：`github.com/ZhijieGears/pdf`；`pdf.New(数据目录, 配置)` 实现生成的 `gen.Handler`，launchpad 在进程内直接调，远程调用用 `gen.Client`，签名相同。操作的错误响应引用契约里的 `#/components/responses/Problem`，`Gear.NewError` 用 `gearkit.ProblemFor` 填它。
- 单独运行：`gear-pdf serve --socket PATH` 或 `--port N`，配置用 `--config FILE`；`/healthz`、`/manifest` 与 `Gear-Timeout` 头来自 [gearkit](https://github.com/ZhijieGears/gearkit)。
- 加载单位都是原始文件（launchpad `docs/platform/gears.md` 3.3），由 `data/recipes.go` 从钉住 sha256 的来源构建：`adobe-cmaps`（Adobe cmap-resources 20231115 的表 118 预定义 CMap 与四个字符集合的 CID 到 Unicode，`data/cmaps.go` 的定宽格式，`ops/cmaps.go` 就地二分查找）、`noto-sans-sc`（Noto Sans SC 2.004 可变字体在字重 400 的静态实例，中文印记、表单值、自由文字与大字版）、`liberation`（Liberation 2.1.5，PDF/A 转换时嵌入以替代标准 14 字体，与 chart 的同一个文件）、`hayro`（hayro 0.10.0 由 `data/hayro` 编成 WASM，在 wazero 里渲染）。没装时用到它的请求返回 `data_missing`，别的请求照常。Gear 持有数据集：gearkit v0.6.0 在数据集不可达时解除原始文件的映射。pdfcpu 与 wazero 在初始化时的分配逐个写在 `init-allocations.txt`。
- `hayro` 经 gearkit 的 WebAssembly 池编译与运行（实例数取 `GOMAXPROCS`，render 与 compareLayout 共用）：编译约 1.4 s（`candidates.yaml` 的 `load`），部署设了 `GEAR_WASM_CACHE`（一个只属于服务账号的目录）时编出的机器码存在那里，重启后直接读、不再编译；请求的期限（`Gear-Timeout`）到了时立即返回超时，hayro 里正在跑的渲染在后台跑完、那个实例随后丢掉，下一次用新的（gearkit 的 README，WebAssembly 一节）。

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
| `readAnnotations` | `/annotations` | 每页的注释：类型、框、内容、作者、颜色、回复、文字标记的四边形、链接 |
| `annotate` | `/annotate` | 加便笺、文字标记、方框、圆、自由文字与链接（带外观流），按类型删除 |
| `fillForm` | `/form/fill` | 填表单域并生成外观，可扁平化 |
| `addFields` | `/form/fields` | 加文本、复选、单选、组合框、列表与签名域 |
| `addTextLayer` | `/text-layer` | 把 OCR 的词写成不可见文字层 |
| `repair` | `/repair` | 重建交叉引用、修流长度与截断，报出修了什么 |
| `optimize` | `/optimize` | 图片降采样、合并重复、删除未用对象，可线性化（加密的文件不线性化） |
| `extractTables` | `/tables` | 有划线的表格，合并单元格，docstruct 表格 |
| `render` | `/render` | 页面渲染成 PNG |
| `compareLayout` | `/compare` | 两版按页渲染比对，给差异区域 |
| `checkPdfA` | `/pdfa/check` | PDF/A-1、2、3 的 B 级可判定要求（veraPDF 的规则编号） |
| `convertPdfA` | `/pdfa/convert` | 转成 PDF/A（B 级）、可选加标签，给出剩下的失败 |
| `largePrint` | `/large-print` | 文字按段落以大字号重排的版本 |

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

全部部分都选了自己写的 Go 实现（页面渲染是自己写的胶水加 hayro 的 WASM）。第三轮的结论：

- seehuhn go-pdf（纯 Go、进程内）在文本与坐标提取、结构读取、注释读取与写入、PDF 表单生成上用例全过，与自己写的一起计时（`bench/adapt/seehuhn`，原始输出 `bench/results/2026-12-09-08804c4`，性能电源模式，别的程序约占 1.5 核）。文本与坐标提取它墙钟快约 8%（两轮波动 2% 以内），但 CPU 时间多约 2.5%、分配多 37%、常驻内存 3.95 MB 对 0.58 MB，几微秒换不来多一个量级的常驻内存，信号也仍由自己写的算，留自己写的；结构读取自己写的快约 35%，注释快约 12 倍，表单生成快约 20 倍（seehuhn 生成外观时常驻 26 MB）。这些部分在 pdfcpu、seehuhn go-pdf 出新版本或用例大改时复测。表单填写与扁平化它过 6/8：扁平化只有它的打印准备（printprep），整份重写时丢掉书签与元数据、不画没有打印标志的控件（补了用例），所以选自己写的。
- folio 与 pdfcpu 在表单、注释、表单生成与 PDF/A 输出上都没有通过适配（folio 只在自己生成的文档上加域与 PDF/A，填写不重画外观；pdfcpu 没有扁平化、注释读取不给作者与回复、中文字体要装进它的配置目录），理由逐个写在 `candidates.yaml`。
- 页面渲染：hayro 与 PDFium 原生粗测（`bench/render-native`，原始输出 `bench/results/2026-12-09-render-native`），129 页上像素平均差的中位数 0.15/255，hayro 的用时是 PDFium 的 0.79 倍（72 dpi）与 0.64 倍（150 dpi），PDFium 不领先，交付形态仍是 hayro 的 WASM，不写 PDFium 的 WASM 构建。hayro 或 PDFium 出新版本、或渲染的用例增加时复测。
- 压缩与优化补上了线性化（照 qpdf 自己写，qpdf 核对），PDF/A 合规检查以 veraPDF 为参照、按它的结果修了检查与转换；这几部分与表单填写都只有自己写的通过适配，适配已定，不测。

自己的实现跟随的上游：ISO 32000-1:2008 与 ISO 32000-2:2020，Adobe Glyph List 2.0 与它的规范，CMap 规范（Adobe Technical Note #5014）与 Adobe cmap-resources，ISO 19005 各部分与 veraPDF 的规则集，OpenType 规范（字体子集）；每季度看一次 pdfcpu 的新版本（修了读写的缺陷或安全问题就升）、AGL 有没有改动，并用 PDFium 的新版本（go-pdfium 升级时）重新跑差分核对；线性化跟随 qpdf（Apache-2.0）的做法，qpdf 与 veraPDF 出新版本时重跑 `tests/sources/qpdf` 与 `tests/sources/verapdf`。

还没有做到的（流式表格、乱码的统计判断、PDF/A 的更多规则与转换等）记在本仓库的 issue 里。

用 devkit 的 `gearbench` 量（用法与 `bench/` 的约定见 devkit 的 README），原始输出在 `bench/results/`。加载的读数在 `candidates.yaml` 的 `load`：hayro 单独加载约 1.36 s、5.5 MB（编译 WASM 模块），别的单位都在 0.2 ms 以内；全部一起约 1.39 s。

## 版本

Go 1.27.4。

## 许可证

Apache-2.0。
